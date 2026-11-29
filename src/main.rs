//! LavaTerm — CLI Entry point & Terminal Event Loop.

use clap::Parser;
use crossterm::{
    cursor,
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use lavaterm::{
    audio::{create_audio_provider, list_audio_devices, AudioSourceKind},
    config::{default_config_path, load_config, run_setup_wizard, AudioConfig, WizardOutcome},
    core::{Interaction, PhysicsParams, Simulation},
    input::{map_key_event_with_ripple, ripple_origin_for_char, Action, MouseTracker},
    reactive::default_system_provider,
    render::{
        framebuffer_dimensions, rasterize_simulation, BlockRenderer, BrailleRenderer, ColorPalette,
        CursorMode, HalfBlockRenderer, KittyRenderer, RasterizeOptions, Renderer, Rgb,
        SixelRenderer, VirtualFramebuffer,
    },
    theme::{list_presets, load_custom_theme_file, resolve_theme},
    widget::{
        render_snapshot_with_options, resolve_policy, should_compact, CompactScaler, ExecutionMode,
        PolicyInput,
    },
    LavaError, Result,
};

use std::{
    io::{stdin, stdout, BufWriter, IsTerminal, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    sync::Arc,
    time::{Duration, Instant},
};

const INTERACTIVE_CONFIG_SENTINEL: &str = "__LAVATERM_INTERACTIVE_CONFIG__";

/// LavaTerm: Terminal-native ambient lava lamp visualizer.
#[derive(Parser, Debug)]
#[command(name = "lavaterm", author, version, about, long_about = None)]
struct Cli {
    /// Open interactive default-config setup menu (without path) or load a custom TOML file (with path)
    #[arg(
        short,
        long,
        value_name = "PATH",
        num_args = 0..=1,
        default_missing_value = INTERACTIVE_CONFIG_SENTINEL
    )]
    config: Option<PathBuf>,

    /// Open interactive keyboard setup menu to edit and save default settings
    #[arg(long)]
    setup: bool,

    /// Skip the automatic first-run setup wizard
    #[arg(long)]
    no_setup: bool,

    /// Renderer backend: halfblock | block | braille | kitty | sixel
    #[arg(short, long, value_name = "TYPE")]
    renderer: Option<String>,

    /// Target frames per second
    #[arg(long, value_name = "FPS")]
    fps: Option<u32>,

    /// Number of metaball blobs
    #[arg(long, value_name = "COUNT")]
    blobs: Option<usize>,

    /// Theme preset, auto-detect, or theme file path (e.g. ocean, cyberpunk, synthwave, auto, pywal, wallust)
    #[arg(short, long, value_name = "THEME")]
    theme: Option<String>,

    /// Force compact geometry & profile scaling
    #[arg(long)]
    compact: bool,

    /// Run as low-overhead ambient widget (default 15 FPS, compact physics)
    #[arg(long)]
    widget: bool,

    /// Run inline in terminal without entering alternate screen
    #[arg(long)]
    inline: bool,

    /// Render a single ANSI frame to stdout and exit
    #[arg(long)]
    snapshot: bool,

    /// Explicit viewport width (columns)
    #[arg(long, value_name = "COLS")]
    width: Option<u16>,

    /// Explicit viewport height (rows)
    #[arg(long, value_name = "ROWS")]
    height: Option<u16>,

    /// Enable ambient system-reactive visualizer mode (CPU/RAM/Battery)
    #[arg(long)]
    system: bool,

    /// Enable audio-reactive visualizer mode (FFT bass/mid/treble)
    #[arg(long)]
    audio: bool,

    /// Target audio input or capture device name (implicitly enables --audio)
    #[arg(long, value_name = "DEVICE")]
    audio_device: Option<String>,

    /// Capture system audio (loopback) instead of microphone on Windows WASAPI (implicitly enables --audio)
    #[arg(long)]
    audio_loopback: bool,

    /// Exit with an error instead of falling back to synthetic audio when live capture is unavailable
    #[arg(long)]
    no_audio_fallback: bool,

    /// List available audio capture devices and exit
    #[arg(long)]
    list_audio_devices: bool,

    /// Disable mouse click shockwaves, dragging, and scroll pressure
    #[arg(long)]
    no_mouse: bool,

    /// Disable keyboard ripples on character keypresses
    #[arg(long)]
    no_ripple: bool,

    /// Multiplier for mouse click shockwave force (default: 1.0)
    #[arg(long, value_name = "FORCE")]
    shockwave_force: Option<f32>,

    /// Multiplier for mouse drag stirring force (default: 1.0)
    #[arg(long, value_name = "FORCE")]
    stir_force: Option<f32>,

    /// Run as a fullscreen screensaver that exits cleanly on any keypress or mouse activity
    #[arg(long)]
    screensaver: bool,

    /// Run headless simulation without taking over TTY (useful for testing/CI)
    #[arg(long)]
    headless: bool,

    /// Number of frames to step when in headless mode
    #[arg(long, default_value_t = 60)]
    frames: usize,
}

const DEFAULT_SEED: u64 = 1337;

struct TerminalGuard {
    raw_mode: bool,
    alternate_screen: bool,
    mouse_enabled: bool,
    cursor_hidden: bool,
    line_wrap_disabled: bool,
    osc_bg_set: bool,
    kitty_active: bool,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut out = stdout();
        if self.kitty_active {
            let _ = out.write_all(KittyRenderer::clear_sequence());
        }
        if self.line_wrap_disabled {
            let _ = out.write_all(b"\x1b[?7h");
        }
        if self.osc_bg_set {
            let _ = out.write_all(b"\x1b]111\x07");
        }
        if self.mouse_enabled {
            let _ = execute!(out, DisableMouseCapture);
        }
        if self.alternate_screen && self.cursor_hidden {
            let _ = execute!(out, LeaveAlternateScreen, cursor::Show);
        } else if self.alternate_screen {
            let _ = execute!(out, LeaveAlternateScreen);
        } else if self.cursor_hidden {
            let _ = execute!(out, cursor::Show);
        }
        let _ = out.flush();
        if self.raw_mode {
            let _ = terminal::disable_raw_mode();
        }
    }
}

fn restore_terminal(alternate_screen: bool, mouse_enabled: bool) {
    let mut out = stdout();
    let _ = out.write_all(b"\x1b[?7h\x1b]111\x07");
    let _ = out.flush();
    let _ = terminal::disable_raw_mode();
    if mouse_enabled {
        let _ = execute!(stdout(), DisableMouseCapture);
    }
    if alternate_screen {
        let _ = execute!(stdout(), LeaveAlternateScreen, cursor::Show);
    } else {
        let _ = execute!(stdout(), cursor::Show);
    }
}

fn setup_panic_hook(alternate_screen: bool, mouse_enabled: bool) {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        restore_terminal(alternate_screen, mouse_enabled);
        original_hook(panic_info);
    }));
}

#[cfg(unix)]
fn setup_signal_handler(term_flag: Arc<AtomicBool>) {
    let _ = signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&term_flag));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&term_flag));
}

#[cfg(windows)]
fn setup_signal_handler(term_flag: Arc<AtomicBool>) {
    use std::sync::OnceLock;
    static GLOBAL_TERM_FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    let _ = GLOBAL_TERM_FLAG.get_or_init(|| term_flag);

    unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> i32 {
        if let Some(flag) = GLOBAL_TERM_FLAG.get() {
            flag.store(true, Ordering::SeqCst);
        }
        1
    }

    extern "system" {
        fn SetConsoleCtrlHandler(
            HandlerRoutine: Option<unsafe extern "system" fn(u32) -> i32>,
            Add: i32,
        ) -> i32;
    }

    unsafe {
        let ret = SetConsoleCtrlHandler(Some(ctrl_handler), 1);
        if ret == 0 {
            eprintln!("Warning: Failed to register Windows console control handler");
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn setup_signal_handler(_term_flag: Arc<AtomicBool>) {}

struct RuntimeOptions {
    renderer_type: String,
    theme_label: String,
    fps: u32,
    raster_opts: RasterizeOptions,
    glow_requested: bool,
    base_blob_count: usize,
    force_compact: bool,
    adapt_blobs: bool,
    system_reactive: bool,
    audio_reactive: bool,
    allow_audio_fallback: bool,
    audio_config: AudioConfig,
    poll_interval_ms: u64,
    mouse_enabled: bool,
    keyboard_ripple: bool,
    shockwave_force: f32,
    stir_force: f32,
    screensaver: bool,
    initial_hud_note: Option<String>,
}

const RENDERER_CYCLE: [&str; 5] = ["halfblock", "block", "braille", "kitty", "sixel"];

fn next_renderer_name(current: &str) -> &'static str {
    let idx = RENDERER_CYCLE
        .iter()
        .position(|&r| r == current)
        .unwrap_or(0);
    RENDERER_CYCLE[(idx + 1) % RENDERER_CYCLE.len()]
}

fn next_theme_name(current: &str) -> &'static str {
    let presets = list_presets();
    let cur = current.to_ascii_lowercase();
    let idx = presets
        .iter()
        .position(|&p| p == cur)
        .map(|i| (i + 1) % presets.len())
        .unwrap_or(0);
    presets[idx]
}

enum ActiveRenderer {
    HalfBlock(HalfBlockRenderer),
    Block(BlockRenderer),
    Braille(BrailleRenderer),
    Kitty(KittyRenderer),
    Sixel(SixelRenderer),
}

impl ActiveRenderer {
    fn new(
        kind: &str,
        cursor_mode: CursorMode,
        cols: u16,
        rows: u16,
        sixel_pixels: Option<(usize, usize)>,
    ) -> Self {
        match kind {
            "block" => Self::Block(BlockRenderer::with_cursor_mode(cursor_mode)),
            "braille" => Self::Braille(BrailleRenderer::with_cursor_mode(cursor_mode)),
            "kitty" => Self::Kitty(KittyRenderer::with_cursor_mode(cursor_mode, cols, rows)),
            "sixel" => {
                let mut sixel = SixelRenderer::with_cursor_mode(cursor_mode);
                sixel.set_target_pixels(sixel_pixels);
                Self::Sixel(sixel)
            }
            _ => Self::HalfBlock(HalfBlockRenderer::with_cursor_mode(cursor_mode)),
        }
    }

    fn set_viewport(&mut self, cols: u16, rows: u16, sixel_pixels: Option<(usize, usize)>) {
        match self {
            Self::Kitty(r) => r.set_viewport(cols, rows),
            Self::Sixel(r) => r.set_target_pixels(sixel_pixels),
            _ => {}
        }
    }

    fn is_kitty(&self) -> bool {
        matches!(self, Self::Kitty(_))
    }

    fn is_graphics(&self) -> bool {
        matches!(self, Self::Kitty(_) | Self::Sixel(_))
    }

    fn render(&mut self, fb: &VirtualFramebuffer, writer: &mut dyn Write) -> std::io::Result<()> {
        match self {
            Self::HalfBlock(r) => r.render(fb, writer),
            Self::Block(r) => r.render(fb, writer),
            Self::Braille(r) => r.render(fb, writer),
            Self::Kitty(r) => r.render(fb, writer),
            Self::Sixel(r) => r.render(fb, writer),
        }
    }
}

/// Parses an XTWINOPS `CSI 14 t` response (`\x1b[4;<height>;<width>t`) into `(width_px, height_px)`.
#[cfg(any(windows, test))]
fn parse_csi_14t_response(buf: &[u8]) -> Option<(usize, usize)> {
    let text = std::str::from_utf8(buf).ok()?;
    let start = text.find("\x1b[4;")?;
    let rest = &text[start + 4..];
    let end = rest.find('t')?;
    let mut parts = rest[..end].split(';');
    let h: usize = parts.next()?.parse().ok()?;
    let w: usize = parts.next()?.parse().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

/// Queries the terminal's physical pixel viewport `(width_px, height_px)` for full-viewport Sixel
/// scaling, falling back cleanly to a standard `10x20` px/cell estimate if unsupported.
fn resolve_sixel_target_pixels(cols: u16, rows: u16, is_fullscreen: bool) -> (usize, usize) {
    let fallback = (
        (cols as usize).saturating_mul(10).max(60),
        (rows as usize).saturating_mul(20).max(24),
    );
    if !is_fullscreen {
        return fallback;
    }
    if let Some((w, h)) = query_terminal_pixel_size() {
        // Keep one Sixel band (6px) of bottom headroom so terminals in Sixel scrolling mode
        // never scroll the alternate screen on the final band (bottom blends via OSC 11).
        let safe_h = if h > 24 { h - 6 } else { h };
        return (w, safe_h);
    }
    fallback
}

#[cfg(unix)]
fn query_terminal_pixel_size() -> Option<(usize, usize)> {
    let ws = terminal::window_size().ok()?;
    if ws.width > 0 && ws.height > 0 {
        Some((ws.width as usize, ws.height as usize))
    } else {
        None
    }
}

#[cfg(windows)]
fn query_terminal_pixel_size() -> Option<(usize, usize)> {
    const STD_INPUT_HANDLE: u32 = 0xFFFF_FFF6; // (DWORD)-10
    const ENABLE_LINE_INPUT: u32 = 0x0002;
    const ENABLE_ECHO_INPUT: u32 = 0x0004;
    const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;
    const WAIT_OBJECT_0: u32 = 0;

    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
        fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut std::ffi::c_void,
        ) -> i32;
    }

    unsafe {
        let h_in = GetStdHandle(STD_INPUT_HANDLE);
        if h_in == 0 || h_in == -1 {
            return None;
        }
        let mut orig_mode: u32 = 0;
        if GetConsoleMode(h_in, &mut orig_mode) == 0 {
            return None;
        }
        let vt_mode =
            (orig_mode & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT)) | ENABLE_VIRTUAL_TERMINAL_INPUT;
        let _ = SetConsoleMode(h_in, vt_mode);

        let mut out = stdout();
        let _ = out.write_all(b"\x1b[14t");
        let _ = out.flush();

        let mut resp = Vec::with_capacity(32);
        let deadline = Instant::now() + Duration::from_millis(60);
        while Instant::now() < deadline && resp.len() < 32 {
            let rem_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(50) as u32;
            if WaitForSingleObject(h_in, rem_ms.max(1)) != WAIT_OBJECT_0 {
                break;
            }
            let mut chunk = [0u8; 32];
            let mut read: u32 = 0;
            if ReadFile(
                h_in,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            ) == 0
                || read == 0
            {
                break;
            }
            resp.extend_from_slice(&chunk[..read as usize]);
            if resp.contains(&b't') {
                break;
            }
        }

        let _ = SetConsoleMode(h_in, orig_mode);
        parse_csi_14t_response(&resp)
    }
}

#[cfg(not(any(unix, windows)))]
fn query_terminal_pixel_size() -> Option<(usize, usize)> {
    None
}

struct PaletteTransition {
    from: ColorPalette,
    to: ColorPalette,
    started_at: Instant,
}

impl PaletteTransition {
    const DURATION_SECS: f32 = 0.45;

    fn start(from: ColorPalette, to: ColorPalette, now: Instant) -> Self {
        Self {
            from,
            to,
            started_at: now,
        }
    }

    /// Returns `(interpolated_palette, finished)`.
    fn sample(&self, now: Instant) -> (ColorPalette, bool) {
        let raw_t = (now.duration_since(self.started_at).as_secs_f32() / Self::DURATION_SECS)
            .clamp(0.0, 1.0);
        // Smooth ease-out cubic curve
        let eased = 1.0 - (1.0 - raw_t).powi(3);
        (self.from.lerp(&self.to, eased), raw_t >= 1.0)
    }
}

struct ScreensaverGuard {
    started_at: Instant,
    origin_mouse: Option<(u16, u16)>,
}

impl ScreensaverGuard {
    const GRACE: Duration = Duration::from_millis(350);
    const MOVE_THRESHOLD_CELLS: u16 = 3;

    fn new(now: Instant) -> Self {
        Self {
            started_at: now,
            origin_mouse: None,
        }
    }

    fn should_exit_on_key(&self, key_kind: KeyEventKind, now: Instant) -> bool {
        key_kind != KeyEventKind::Release && now.duration_since(self.started_at) >= Self::GRACE
    }

    fn should_exit_on_mouse(
        &mut self,
        kind: MouseEventKind,
        col: u16,
        row: u16,
        now: Instant,
    ) -> bool {
        if now.duration_since(self.started_at) < Self::GRACE {
            return false;
        }
        match kind {
            MouseEventKind::Down(_)
            | MouseEventKind::Drag(_)
            | MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown => true,
            MouseEventKind::Moved => match self.origin_mouse {
                None => {
                    self.origin_mouse = Some((col, row));
                    false
                }
                Some((ox, oy)) => {
                    col.abs_diff(ox).saturating_add(row.abs_diff(oy)) >= Self::MOVE_THRESHOLD_CELLS
                }
            },
            _ => false,
        }
    }
}

struct HudState {
    shown_at: Option<Instant>,
    note: Option<String>,
}

impl HudState {
    const HOLD_SECS: f32 = 2.4;
    const FADE_SECS: f32 = 1.2;

    fn new(initial_note: Option<String>) -> Self {
        if let Some(note) = initial_note {
            Self {
                shown_at: Some(Instant::now()),
                note: Some(note),
            }
        } else {
            Self {
                shown_at: None,
                note: None,
            }
        }
    }

    fn trigger(&mut self, note: impl Into<String>) {
        self.shown_at = Some(Instant::now());
        self.note = Some(note.into());
    }

    fn current_alpha(&mut self, now: Instant) -> f32 {
        let Some(shown_at) = self.shown_at else {
            return 0.0;
        };
        let elapsed = now.duration_since(shown_at).as_secs_f32();
        if elapsed < Self::HOLD_SECS {
            1.0
        } else if elapsed < Self::HOLD_SECS + Self::FADE_SECS {
            let t = (elapsed - Self::HOLD_SECS) / Self::FADE_SECS;
            let rem = (1.0 - t).clamp(0.0, 1.0);
            rem * rem
        } else {
            self.shown_at = None;
            self.note = None;
            0.0
        }
    }
}

fn sample_under_cell(
    fb: &VirtualFramebuffer,
    cell_col: usize,
    cell_row: usize,
    cols: u16,
    rows: u16,
    fallback: Rgb,
) -> Rgb {
    let px = (cell_col * fb.width) / (cols as usize).max(1);
    let py = (cell_row * fb.height) / (rows as usize).max(1);
    fb.get_pixel(px, py).unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
fn render_status_overlay(
    out: &mut impl Write,
    fb: &VirtualFramebuffer,
    palette: &ColorPalette,
    cols: u16,
    rows: u16,
    is_fullscreen: bool,
    hud_alpha: f32,
    hud_note: Option<&str>,
    paused: bool,
    speed_scale: f32,
    opts: &RuntimeOptions,
    audio_source: Option<AudioSourceKind>,
) -> std::io::Result<()> {
    if rows < 3 || cols < 28 {
        return Ok(());
    }
    let max_cols = cols as usize;

    if hud_alpha > 0.01 && rows >= 3 {
        let mode_str = if let Some(src) = audio_source {
            format!("audio: {}", src.label())
        } else if opts.system_reactive {
            "system".to_string()
        } else {
            "ambient".to_string()
        };
        let state_tag = if paused { "PAUSED · " } else { "" };
        let header_line = format!(
            " LavaTerm · {} · {} · {}fps ",
            opts.theme_label, opts.renderer_type, opts.fps
        );
        let body_line = if let Some(note) = hud_note {
            format!(" {state_tag}{mode_str} · {speed_scale:.2}x · {note} ")
        } else {
            format!(" {state_tag}{mode_str} · {speed_scale:.2}x · Ctrl+p/r/i/q · +/- ")
        };

        let max_inner = max_cols.saturating_sub(4);
        let inner_w = header_line
            .chars()
            .count()
            .max(body_line.chars().count())
            .min(max_inner);

        if inner_w >= 12 {
            let start_col: usize = 2; // 1-based terminal column (top-left with 1-col margin)
            let top_label: String = header_line.chars().take(inner_w).collect();
            let top_fill = "─".repeat(inner_w.saturating_sub(top_label.chars().count()));
            let row0_chars: Vec<char> = format!("╭{top_label}{top_fill}╮").chars().collect();

            let body_trunc: String = body_line.chars().take(inner_w).collect();
            let body_pad = " ".repeat(inner_w.saturating_sub(body_trunc.chars().count()));
            let row1_chars: Vec<char> = format!("│{body_trunc}{body_pad}│").chars().collect();

            let row2_chars: Vec<char> = format!("╰{}╯", "─".repeat(inner_w)).chars().collect();

            let card_bg_target = Rgb::new(14, 14, 24);
            let border_target = palette.middle;
            let text_target = Rgb::new(235, 238, 252);
            let header_target = Rgb::new(255, 224, 175);

            if !is_fullscreen {
                // Save cursor at bottom row of inline frame, then move up to top row of inline frame
                out.write_all(b"\x1b7")?;
                if rows > 1 {
                    write!(out, "\x1b[{}A", rows - 1)?;
                }
            }

            for (r_idx, chars) in [row0_chars, row1_chars, row2_chars].iter().enumerate() {
                if is_fullscreen {
                    let term_row = r_idx + 1;
                    write!(out, "\x1b[{};{}H", term_row, start_col)?;
                } else {
                    if r_idx > 0 {
                        out.write_all(b"\r\n")?;
                    } else {
                        out.write_all(b"\r")?;
                    }
                    if start_col > 1 {
                        write!(out, "\x1b[{}C", start_col - 1)?;
                    }
                }
                for (c_off, &ch) in chars.iter().enumerate() {
                    let cell_col = (start_col - 1) + c_off;
                    // On 1-bit braille, character cell backgrounds are always `palette.background`
                    // (only the foreground dots are colored), so blending toward foreground lava
                    // pixels would paint solid blocky rectangles over the Braille dots while fading.
                    let under = if opts.renderer_type == "braille" {
                        palette.background
                    } else {
                        sample_under_cell(fb, cell_col, r_idx, cols, rows, palette.background)
                    };
                    let is_border = matches!(ch, '╭' | '╮' | '╰' | '╯' | '─' | '│');
                    let fg_target = if is_border {
                        border_target
                    } else if r_idx == 0 {
                        header_target
                    } else {
                        text_target
                    };
                    let bg_col = Rgb::lerp(under, card_bg_target, hud_alpha * 0.88);
                    let fg_col = Rgb::lerp(under, fg_target, hud_alpha);
                    write!(
                        out,
                        "\x1b[48;2;{};{};{}m\x1b[38;2;{};{};{}m{ch}",
                        bg_col.r, bg_col.g, bg_col.b, fg_col.r, fg_col.g, fg_col.b
                    )?;
                }
                write!(out, "\x1b[0m")?;
            }

            if !is_fullscreen {
                // Restore cursor back to the exact bottom row so inline rewind remains accurate
                out.write_all(b"\x1b8")?;
            }
        }
    }

    if audio_source == Some(AudioSourceKind::Synthetic) {
        let badge = " [audio: synthetic fallback] ";
        if max_cols >= badge.len() {
            let start_col = max_cols - badge.len() + 1;
            if is_fullscreen {
                write!(
                    out,
                    "\x1b[{};{}H\x1b[48;2;42;24;16m\x1b[38;2;255;180;90m{badge}\x1b[0m",
                    rows, start_col
                )?;
            } else {
                write!(
                    out,
                    "\x1b7\r\x1b[{}C\x1b[48;2;42;24;16m\x1b[38;2;255;180;90m{badge}\x1b[0m\x1b8",
                    start_col.saturating_sub(1)
                )?;
            }
        }
    }

    Ok(())
}

fn apply_viewport_compact_profile(
    sim: &mut Simulation,
    cols: u16,
    rows: u16,
    opts: &RuntimeOptions,
) {
    if opts.adapt_blobs && should_compact(cols, rows, opts.force_compact) {
        let profile = CompactScaler::calculate_profile(cols, rows, opts.base_blob_count);
        CompactScaler::adapt_simulation(&profile, sim);
    } else {
        sim.apply_compact_scales(opts.base_blob_count, 1.0, 1.0, 1.0);
    }
}

fn run_headless(
    sim: &mut Simulation,
    palette: &ColorPalette,
    frames: usize,
    opts: &RuntimeOptions,
) -> Result<()> {
    let mut sys_provider = if opts.system_reactive {
        Some(default_system_provider())
    } else {
        None
    };
    let mut audio_provider = if opts.audio_reactive {
        Some(create_audio_provider(
            &opts.audio_config,
            opts.allow_audio_fallback,
        )?)
    } else {
        None
    };

    if let Some(ref ap) = audio_provider {
        println!(
            "Starting LavaTerm headless simulation ({} frames, system={}, audio=true [{}])...",
            frames,
            opts.system_reactive,
            ap.source_kind().label()
        );
    } else {
        println!(
            "Starting LavaTerm headless simulation ({} frames, system={}, audio={})...",
            frames, opts.system_reactive, opts.audio_reactive
        );
    }

    let mut fb = VirtualFramebuffer::new(80, 48, palette.background);
    let dt = 1.0 / 30.0;

    for frame in 0..frames {
        if let Some(ref mut ap) = audio_provider {
            if !opts.allow_audio_fallback && ap.source_kind() == AudioSourceKind::Synthetic {
                return Err(LavaError::Audio(
                    "Audio capture disconnected and --no-audio-fallback is set".to_string(),
                ));
            }
            let audio_sig = ap.poll_signals();
            sim.step_audio(dt, &audio_sig);
        } else if let Some(ref mut sp) = sys_provider {
            let signals = sp.poll_signals();
            sim.step_reactive(dt, &signals);
        } else {
            sim.step(dt);
        }
        rasterize_simulation(sim, &mut fb, palette, &opts.raster_opts);
        if frame % 20 == 0 || frame == frames - 1 {
            println!(
                "  [Frame {:03}/{:03}] Sim Time: {:.2}s | Blobs: {} | Active pixels in canvas: {}",
                frame + 1,
                frames,
                sim.elapsed_time,
                sim.blobs.len(),
                fb.as_slice()
                    .iter()
                    .filter(|c| **c != palette.background)
                    .count()
            );
        }
    }
    println!("Headless simulation completed successfully.");
    Ok(())
}

fn translate_inline_mouse(
    mut event: MouseEvent,
    inline_top_row: u16,
    rows: u16,
) -> Option<MouseEvent> {
    if event.row >= inline_top_row && event.row < inline_top_row.saturating_add(rows) {
        event.row -= inline_top_row;
        Some(event)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InteractiveMode {
    Fullscreen,
    Inline { target_height: u16 },
}

fn run_event_loop(
    mut sim: Simulation,
    mut palette: ColorPalette,
    mut opts: RuntimeOptions,
    fixed_dim: Option<(u16, u16)>,
    mode: InteractiveMode,
) -> Result<()> {
    let is_fullscreen = matches!(mode, InteractiveMode::Fullscreen);
    let enable_mouse = opts.mouse_enabled || opts.screensaver;
    setup_panic_hook(is_fullscreen, enable_mouse);

    let shutdown_flag = Arc::new(AtomicBool::new(false));
    setup_signal_handler(Arc::clone(&shutdown_flag));

    // Initialize providers before entering raw mode so any initialization errors
    // or stderr fallback warnings never corrupt raw terminal output.
    let mut sys_provider = if opts.system_reactive {
        Some(default_system_provider())
    } else {
        None
    };
    let mut audio_provider = if opts.audio_reactive {
        Some(create_audio_provider(
            &opts.audio_config,
            opts.allow_audio_fallback,
        )?)
    } else {
        None
    };
    let mut last_metric_poll = Instant::now();
    let poll_duration = Duration::from_millis(opts.poll_interval_ms.max(100));
    let mut current_sys_signals = sys_provider.as_mut().map(|p| p.poll_signals());

    let mut guard = TerminalGuard {
        raw_mode: false,
        alternate_screen: false,
        mouse_enabled: false,
        cursor_hidden: false,
        line_wrap_disabled: false,
        osc_bg_set: false,
        kitty_active: false,
    };

    terminal::enable_raw_mode()?;
    guard.raw_mode = true;

    let mut out = BufWriter::with_capacity(256 * 1024, stdout());
    let mut last_osc_bg = palette.background;

    if is_fullscreen {
        execute!(out, EnterAlternateScreen, cursor::Hide)?;
        guard.alternate_screen = true;
        guard.cursor_hidden = true;
        // Disable auto-wrap so bottom-right cell never scrolls ConPTY/PowerShell,
        // and sync native terminal background (OSC 11) so window padding blends seamlessly.
        let _ = out.write_all(b"\x1b[?7l");
        guard.line_wrap_disabled = true;
        let _ = write!(
            out,
            "\x1b]11;#{:02x}{:02x}{:02x}\x07",
            palette.background.r, palette.background.g, palette.background.b
        );
        guard.osc_bg_set = true;
    } else {
        execute!(out, cursor::Hide)?;
        guard.cursor_hidden = true;
    }

    if enable_mouse && execute!(out, EnableMouseCapture).is_ok() {
        guard.mouse_enabled = true;
    }

    let (term_cols, term_rows) = terminal::size().unwrap_or((80, 24));
    let (mut cols, mut rows) = match (fixed_dim, mode) {
        (Some((w, h)), _) => (w, h),
        (None, InteractiveMode::Fullscreen) => (term_cols, term_rows),
        (None, InteractiveMode::Inline { target_height }) => {
            (term_cols, target_height.min(term_rows))
        }
    };

    let mut sixel_pixels = if opts.renderer_type == "sixel" {
        Some(resolve_sixel_target_pixels(cols, rows, is_fullscreen))
    } else {
        None
    };
    let effective_aspect = if let Some((pw, ph)) = sixel_pixels {
        (pw as f32 / ph.max(1) as f32).clamp(0.35, 3.5)
    } else {
        RasterizeOptions::physical_aspect_ratio(cols, rows)
    };

    opts.raster_opts = opts.raster_opts.with_aspect_ratio(effective_aspect);
    apply_viewport_compact_profile(&mut sim, cols, rows, &opts);

    let (v_width, v_height) = framebuffer_dimensions(cols, rows, &opts.renderer_type);
    let mut fb = VirtualFramebuffer::new(v_width, v_height, palette.background);

    let cursor_mode = if matches!(mode, InteractiveMode::Inline { .. }) {
        CursorMode::Inline
    } else {
        CursorMode::Absolute
    };

    let mut renderer =
        ActiveRenderer::new(&opts.renderer_type, cursor_mode, cols, rows, sixel_pixels);
    guard.kitty_active = renderer.is_kitty();

    let mut mouse_tracker = MouseTracker::new();
    let target_frame_duration = Duration::from_secs_f32(1.0 / opts.fps as f32);
    let mut last_instant = Instant::now();
    let mut paused = false;
    let mut hud = HudState::new(opts.initial_hud_note.take());
    let mut hud_was_visible = false;
    let mut needs_screen_clear = false;
    let mut inline_top_row = if is_fullscreen {
        0
    } else {
        cursor::position()
            .map(|(_, r)| r)
            .unwrap_or(0)
            .min(term_rows.saturating_sub(rows))
    };
    let mut inline_anchor_synced = is_fullscreen;
    let mut palette_transition: Option<PaletteTransition> = None;
    let mut screensaver_guard = opts
        .screensaver
        .then(|| ScreensaverGuard::new(Instant::now()));

    let loop_result = (|| -> Result<()> {
        loop {
            if shutdown_flag.load(Ordering::Relaxed) {
                return Ok(());
            }

            let now = Instant::now();
            let delta = now.duration_since(last_instant);
            last_instant = now;

            while event::poll(Duration::from_millis(0))? {
                match event::read()? {
                    Event::Key(key) => {
                        if let Some(ref ss) = screensaver_guard {
                            let is_hard_quit = matches!(key.code, KeyCode::Esc)
                                || (key.modifiers.contains(KeyModifiers::CONTROL)
                                    && matches!(
                                        key.code,
                                        KeyCode::Char('c')
                                            | KeyCode::Char('C')
                                            | KeyCode::Char('q')
                                            | KeyCode::Char('Q')
                                    ));
                            if is_hard_quit || ss.should_exit_on_key(key.kind, now) {
                                return Ok(());
                            }
                            continue;
                        }
                        match map_key_event_with_ripple(key, opts.keyboard_ripple) {
                            Action::Quit => return Ok(()),
                            Action::TogglePause => {
                                paused = !paused;
                                hud.trigger(if paused {
                                    "Paused (Ctrl+p resume)"
                                } else {
                                    "Resumed"
                                });
                            }
                            Action::ToggleHud => {
                                hud.trigger(
                                    "Ctrl+t theme · Ctrl+o renderer · Ctrl+g glow · Ctrl+p/r · +/- · Esc",
                                );
                            }
                            Action::SpeedUp => {
                                sim.nudge_speed(0.25);
                                hud.trigger(format!("Speed {:.2}x", sim.speed_scale()));
                            }
                            Action::SlowDown => {
                                sim.nudge_speed(-0.25);
                                hud.trigger(format!("Speed {:.2}x", sim.speed_scale()));
                            }
                            Action::Reset => {
                                sim.reset(DEFAULT_SEED);
                                mouse_tracker.reset();
                                hud.trigger("Reset");
                            }
                            Action::CycleTheme => {
                                let next_name = next_theme_name(&opts.theme_label);
                                if let Ok(target_palette) = resolve_theme(next_name) {
                                    palette_transition = Some(PaletteTransition::start(
                                        palette.clone(),
                                        target_palette,
                                        now,
                                    ));
                                    opts.theme_label = next_name.to_string();
                                    hud.trigger(format!("Theme: {next_name}"));
                                }
                            }
                            Action::CycleRenderer => {
                                if renderer.is_kitty() {
                                    let _ = out.write_all(KittyRenderer::clear_sequence());
                                }
                                let next_name = next_renderer_name(&opts.renderer_type);
                                opts.renderer_type = next_name.to_string();
                                sixel_pixels = if next_name == "sixel" {
                                    Some(resolve_sixel_target_pixels(cols, rows, is_fullscreen))
                                } else {
                                    None
                                };
                                renderer = ActiveRenderer::new(
                                    next_name,
                                    cursor_mode,
                                    cols,
                                    rows,
                                    sixel_pixels,
                                );
                                guard.kitty_active = renderer.is_kitty();
                                needs_screen_clear = is_fullscreen;
                                let (new_w, new_h) = framebuffer_dimensions(cols, rows, next_name);
                                fb.resize(new_w, new_h, palette.background);
                                let aspect = if let Some((pw, ph)) = sixel_pixels {
                                    (pw as f32 / ph.max(1) as f32).clamp(0.35, 3.5)
                                } else {
                                    RasterizeOptions::physical_aspect_ratio(cols, rows)
                                };
                                opts.raster_opts = RasterizeOptions::for_renderer(
                                    next_name,
                                    opts.raster_opts.threshold,
                                    opts.raster_opts.gradient,
                                    opts.glow_requested,
                                    opts.raster_opts.molten_pool,
                                )
                                .with_aspect_ratio(aspect);
                                hud.trigger(format!("Renderer: {next_name}"));
                            }
                            Action::ToggleGlow => {
                                opts.glow_requested = !opts.glow_requested;
                                opts.raster_opts = RasterizeOptions::for_renderer(
                                    &opts.renderer_type,
                                    opts.raster_opts.threshold,
                                    opts.raster_opts.gradient,
                                    opts.glow_requested,
                                    opts.raster_opts.molten_pool,
                                )
                                .with_aspect_ratio(RasterizeOptions::physical_aspect_ratio(
                                    cols, rows,
                                ));
                                if opts.renderer_type == "braille" && opts.glow_requested {
                                    hud.trigger("Glow queued (off on 1-bit braille)");
                                } else {
                                    hud.trigger(if opts.glow_requested {
                                        "Glow: on"
                                    } else {
                                        "Glow: off"
                                    });
                                }
                            }
                            Action::Ripple(intensity) => {
                                if let KeyCode::Char(ch) = key.code {
                                    let (x, y) = ripple_origin_for_char(ch);
                                    sim.apply_interaction(&Interaction::RippleAt {
                                        x,
                                        y,
                                        intensity,
                                    });
                                } else {
                                    sim.apply_interaction(&Interaction::Ripple { intensity });
                                }
                            }
                            Action::None => {}
                        }
                    }
                    Event::Mouse(mouse_event) if enable_mouse => {
                        if let Some(ref mut ss) = screensaver_guard {
                            if ss.should_exit_on_mouse(
                                mouse_event.kind,
                                mouse_event.column,
                                mouse_event.row,
                                now,
                            ) {
                                return Ok(());
                            }
                            continue;
                        }
                        let mapped_mouse = if is_fullscreen {
                            Some(mouse_event)
                        } else {
                            translate_inline_mouse(mouse_event, inline_top_row, rows)
                        };
                        if let Some(ev) = mapped_mouse {
                            if let Some(interaction) = mouse_tracker.handle_event(
                                ev,
                                cols,
                                rows,
                                opts.shockwave_force,
                                opts.stir_force,
                            ) {
                                sim.apply_interaction(&interaction);
                            }
                        }
                    }
                    Event::Resize(new_cols, new_rows) if fixed_dim.is_none() => {
                        cols = new_cols;
                        rows = match mode {
                            InteractiveMode::Fullscreen => new_rows,
                            InteractiveMode::Inline { target_height } => {
                                target_height.min(new_rows)
                            }
                        };
                        sixel_pixels = if opts.renderer_type == "sixel" {
                            Some(resolve_sixel_target_pixels(cols, rows, is_fullscreen))
                        } else {
                            None
                        };
                        renderer.set_viewport(cols, rows, sixel_pixels);
                        if is_fullscreen && renderer.is_graphics() {
                            needs_screen_clear = true;
                        }
                        let (new_w, new_h) =
                            framebuffer_dimensions(cols, rows, &opts.renderer_type);
                        fb.resize(new_w, new_h, palette.background);
                        let aspect = if let Some((pw, ph)) = sixel_pixels {
                            (pw as f32 / ph.max(1) as f32).clamp(0.35, 3.5)
                        } else {
                            RasterizeOptions::physical_aspect_ratio(cols, rows)
                        };
                        opts.raster_opts = opts.raster_opts.with_aspect_ratio(aspect);
                        apply_viewport_compact_profile(&mut sim, cols, rows, &opts);
                        if !is_fullscreen {
                            inline_top_row = inline_top_row.min(new_rows.saturating_sub(rows));
                            inline_anchor_synced = false;
                        }
                        mouse_tracker.reset();
                    }
                    _ => {}
                }
            }

            if let Some(ref transition) = palette_transition {
                let (blended, done) = transition.sample(now);
                palette = blended;
                if is_fullscreen && palette.background != last_osc_bg {
                    let _ = write!(
                        out,
                        "\x1b]11;#{:02x}{:02x}{:02x}\x07",
                        palette.background.r, palette.background.g, palette.background.b
                    );
                    last_osc_bg = palette.background;
                }
                if done {
                    palette_transition = None;
                }
            }

            if let Some(ref mut sp) = sys_provider {
                if last_metric_poll.elapsed() >= poll_duration {
                    current_sys_signals = Some(sp.poll_signals());
                    last_metric_poll = Instant::now();
                }
            }

            let active_audio_source = audio_provider.as_ref().map(|ap| ap.source_kind());
            if !opts.allow_audio_fallback && active_audio_source == Some(AudioSourceKind::Synthetic)
            {
                return Err(LavaError::Audio(
                    "Audio capture disconnected and --no-audio-fallback is set".to_string(),
                ));
            }

            if !paused {
                if let Some(ref mut ap) = audio_provider {
                    let audio_sig = ap.poll_signals();
                    sim.step_audio(delta.as_secs_f32(), &audio_sig);
                } else if let Some(ref signals) = current_sys_signals {
                    sim.step_reactive(delta.as_secs_f32(), signals);
                } else {
                    sim.step(delta.as_secs_f32());
                }
            }

            rasterize_simulation(&sim, &mut fb, &palette, &opts.raster_opts);

            let hud_alpha = hud.current_alpha(now);

            // Wrap lava frame + HUD overlay in Synchronized Output (DEC 2026) so the terminal
            // presents both in a single atomic swap with zero HUD strobe/flicker.
            out.write_all(b"\x1b[?2026h")?;
            if needs_screen_clear {
                out.write_all(b"\x1b[0m\x1b[2J")?;
                needs_screen_clear = false;
            } else if (hud_alpha > 0.01 || hud_was_visible) && renderer.is_graphics() {
                // Graphics renderers do not overwrite character cells outside/above their image
                // layer, so clear rows 1..=3 whenever the HUD is active or disappearing to prevent
                // stale trailing borders when messages shrink or fade out.
                if is_fullscreen {
                    out.write_all(b"\x1b[0m\x1b[1;1H\x1b[K\x1b[2;1H\x1b[K\x1b[3;1H\x1b[K")?;
                } else if rows >= 3 {
                    out.write_all(b"\x1b7")?;
                    if rows > 1 {
                        write!(out, "\x1b[{}A", rows - 1)?;
                    }
                    out.write_all(b"\r\x1b[0m\x1b[K\r\n\x1b[K\r\n\x1b[K\x1b8")?;
                }
            }
            renderer
                .render(&fb, &mut out)
                .map_err(|e| LavaError::Render(e.to_string()))?;

            render_status_overlay(
                &mut out,
                &fb,
                &palette,
                cols,
                rows,
                is_fullscreen,
                hud_alpha,
                hud.note.as_deref(),
                paused,
                sim.speed_scale(),
                &opts,
                active_audio_source,
            )?;
            hud_was_visible = hud_alpha > 0.01;

            out.write_all(b"\x1b[?2026l")?;
            out.flush()?;

            if !inline_anchor_synced {
                if let Ok((_, cur_row)) = cursor::position() {
                    inline_top_row = cur_row.saturating_sub(rows.saturating_sub(1));
                }
                inline_anchor_synced = true;
            }

            let elapsed = now.elapsed();
            if elapsed < target_frame_duration {
                std::thread::sleep(target_frame_duration - elapsed);
            }
        }
    })();

    // Ensure shell prompt starts cleanly below inline output upon exit.
    if !is_fullscreen {
        let _ = out.write_all(b"\r\n");
    }
    let _ = out.flush();
    drop(out);
    drop(guard);

    loop_result
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();

    let cli_audio_requested = cli.audio || cli.audio_loopback || cli.audio_device.is_some();
    if cli.system && cli_audio_requested {
        eprintln!(
            "Configuration/Policy error: Conflict: --system cannot be combined with audio flags (--audio, --audio-loopback, --audio-device)"
        );
        return std::process::ExitCode::FAILURE;
    }
    if cli.screensaver && (cli.snapshot || cli.headless || cli.inline) {
        eprintln!(
            "Configuration/Policy error: Conflict: --screensaver cannot be combined with --snapshot, --headless, or --inline"
        );
        return std::process::ExitCode::FAILURE;
    }

    if cli.list_audio_devices {
        let devices = list_audio_devices();
        println!("Available Audio Capture Devices ({} found):", devices.len());
        for (i, dev) in devices.iter().enumerate() {
            let default_tag = if dev.is_default { " (default)" } else { "" };
            let direction_tag = format!("[{}]", dev.direction);
            println!(
                "  {}. {} {} {}",
                i + 1,
                direction_tag,
                dev.name,
                default_tag
            );
        }
        return std::process::ExitCode::SUCCESS;
    }

    let interactive_config_requested =
        cli.setup || cli.config.as_deref() == Some(Path::new(INTERACTIVE_CONFIG_SENTINEL));
    let custom_config_path = if interactive_config_requested {
        None
    } else {
        cli.config.as_deref()
    };

    let mut config = match load_config(custom_config_path) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Error loading configuration: {err}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let has_runtime_overrides = cli.renderer.is_some()
        || cli.fps.is_some()
        || cli.blobs.is_some()
        || cli.theme.is_some()
        || cli.compact
        || cli.widget
        || cli.inline
        || cli.snapshot
        || cli.headless
        || cli.width.is_some()
        || cli.height.is_some()
        || cli.system
        || cli.screensaver
        || cli_audio_requested;

    let should_open_wizard = interactive_config_requested
        || (!cli.no_setup
            && custom_config_path.is_none()
            && !has_runtime_overrides
            && default_config_path().is_none()
            && stdin().is_terminal()
            && stdout().is_terminal());

    let mut initial_hud_note: Option<String> = None;
    if should_open_wizard {
        if !stdin().is_terminal() || !stdout().is_terminal() {
            eprintln!(
                "Interactive setup requires a TTY. Pass --config <PATH> to load a TOML file."
            );
            return std::process::ExitCode::FAILURE;
        }
        match run_setup_wizard(&config) {
            Ok(WizardOutcome::SavedAndLaunch {
                config: new_cfg,
                path,
            }) => {
                config = new_cfg;
                initial_hud_note = Some(format!(
                    "Saved {} · run 'lavaterm --config' to edit",
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("config.toml")
                ));
            }
            Ok(WizardOutcome::LaunchOnce(new_cfg)) => {
                config = new_cfg;
                initial_hud_note = Some("Run 'lavaterm --config' anytime to save defaults".into());
            }
            Ok(WizardOutcome::Cancelled) => {
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Setup wizard error: {err}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    let policy_input = PolicyInput {
        cli_fps: cli.fps,
        cli_compact: cli.compact,
        cli_widget: cli.widget,
        cli_inline: cli.inline,
        cli_snapshot: cli.snapshot,
        cli_headless: cli.headless,
        cli_width: cli.width,
        cli_height: cli.height,

        toml_render_fps: config.render.fps,
        toml_widget_fps: config.widget.fps,
        toml_widget_compact: config.widget.compact,
        toml_widget_inline: config.widget.inline,
        toml_widget_width: config.widget.width,
        toml_widget_height: config.widget.height,
        toml_widget_adapt_blobs: config.widget.adapt_blobs,
    };

    let policy = match resolve_policy(&policy_input) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Configuration/Policy error: {err}");
            return std::process::ExitCode::FAILURE;
        }
    };

    if let Some(blobs) = cli.blobs {
        config.simulation.blobs = blobs;
    }
    if let Some(renderer) = cli.renderer {
        config.render.renderer = renderer;
    }
    if let Some(shockwave_force) = cli.shockwave_force {
        config.interaction.shockwave_force = shockwave_force;
    }
    if let Some(stir_force) = cli.stir_force {
        config.interaction.stir_force = stir_force;
    }
    config.render.fps = policy.target_fps;
    if let Some((w, h)) = policy.explicit_dimensions {
        config.widget.width = Some(w);
        config.widget.height = Some(h);
    }

    if let Err(err) = config.validate() {
        eprintln!("Configuration/Policy error: {err}");
        return std::process::ExitCode::FAILURE;
    }

    let base_blob_count = config.simulation.blobs;
    let renderer_type = config.render.renderer.clone();
    let audio_reactive = cli_audio_requested || (!cli.system && config.audio.enabled);
    let system_reactive = !audio_reactive && (cli.system || config.reactive.enabled);
    let mut audio_config = config.audio.clone();
    audio_config.enabled = audio_reactive;
    if cli.audio_loopback {
        audio_config.loopback = true;
    }
    if let Some(ref dev) = cli.audio_device {
        audio_config.device = Some(dev.clone());
    }
    let poll_interval_ms = config.reactive.poll_interval_ms;
    let threshold = config.simulation.threshold;

    let mouse_enabled = if cli.no_mouse {
        false
    } else {
        config.interaction.mouse
    };
    let keyboard_ripple = if cli.no_ripple {
        false
    } else {
        config.interaction.keyboard_ripple
    };
    let shockwave_force = config.interaction.shockwave_force;
    let stir_force = config.interaction.stir_force;

    let base_physics = PhysicsParams {
        gravity: config.simulation.gravity,
        buoyancy: config.simulation.buoyancy,
        viscosity: config.simulation.viscosity,
        noise: config.simulation.noise,
        thermal_transfer_rate: config.simulation.thermal_transfer_rate,
    };

    let (palette, theme_label) = if let Some(ref theme_spec) = cli.theme {
        match resolve_theme(theme_spec) {
            Ok(p) => (p, theme_spec.clone()),
            Err(e) => {
                eprintln!("Error resolving theme '{theme_spec}': {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    } else if let Some(ref path) = config.theme.path {
        match load_custom_theme_file(path) {
            Ok(p) => (p, "custom".to_string()),
            Err(e) => {
                eprintln!("Error loading theme file '{}': {e}", path.display());
                return std::process::ExitCode::FAILURE;
            }
        }
    } else if let Some(ref theme_name) = config.theme.name {
        match resolve_theme(theme_name) {
            Ok(p) => (p, theme_name.clone()),
            Err(e) => {
                eprintln!("Error resolving theme '{theme_name}': {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    } else {
        (config.palette, "lava".to_string())
    };

    let (initial_cols, initial_rows) = match policy.explicit_dimensions {
        Some((w, h)) => (w, h),
        None => terminal::size().unwrap_or((80, 24)),
    };

    let raster_opts = RasterizeOptions::for_renderer(
        &renderer_type,
        threshold,
        config.render.gradient,
        config.render.glow,
        config.render.molten_pool,
    );

    let opts = RuntimeOptions {
        renderer_type: renderer_type.clone(),
        theme_label,
        fps: policy.target_fps,
        raster_opts,
        glow_requested: config.render.glow,
        base_blob_count,
        force_compact: policy.force_compact,
        adapt_blobs: policy.adapt_blobs,
        system_reactive,
        audio_reactive,
        allow_audio_fallback: !cli.no_audio_fallback,
        audio_config,
        poll_interval_ms,
        mouse_enabled,
        keyboard_ripple,
        shockwave_force,
        stir_force,
        screensaver: cli.screensaver,
        initial_hud_note,
    };

    let mut sim = Simulation::new(base_physics, base_blob_count, DEFAULT_SEED);
    apply_viewport_compact_profile(&mut sim, initial_cols, initial_rows, &opts);

    let result = match policy.mode {
        ExecutionMode::Snapshot => {
            match render_snapshot_with_options(
                &mut sim,
                &palette,
                initial_cols,
                initial_rows,
                &renderer_type,
                5,
                &opts.raster_opts,
            ) {
                Ok(snapshot_str) => {
                    print!("{snapshot_str}");
                    let _ = stdout().flush();
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        ExecutionMode::Headless => run_headless(&mut sim, &palette, cli.frames, &opts),
        ExecutionMode::Inline => {
            let target_height = policy
                .explicit_dimensions
                .map(|(_, h)| h)
                .or(config.widget.height)
                .unwrap_or(10);
            run_event_loop(
                sim,
                palette,
                opts,
                policy.explicit_dimensions,
                InteractiveMode::Inline { target_height },
            )
        }
        ExecutionMode::Interactive | ExecutionMode::Widget => run_event_loop(
            sim,
            palette,
            opts,
            policy.explicit_dimensions,
            InteractiveMode::Fullscreen,
        ),
    };

    if let Err(e) = result {
        eprintln!("LavaTerm error: {e}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inline_hud_renders_with_relative_cursor_save_restore() {
        let palette = ColorPalette::default();
        let fb = VirtualFramebuffer::new(60, 12, palette.background);
        let opts = RuntimeOptions {
            renderer_type: "halfblock".to_string(),
            theme_label: "lava".to_string(),
            fps: 30,
            raster_opts: RasterizeOptions::default(),
            glow_requested: true,
            base_blob_count: 12,
            force_compact: false,
            adapt_blobs: true,
            system_reactive: false,
            audio_reactive: false,
            allow_audio_fallback: true,
            audio_config: AudioConfig::default(),
            poll_interval_ms: 500,
            mouse_enabled: true,
            keyboard_ripple: true,
            shockwave_force: 1.0,
            stir_force: 1.0,
            screensaver: false,
            initial_hud_note: None,
        };
        let mut buf = Vec::new();
        render_status_overlay(
            &mut buf,
            &fb,
            &palette,
            60,
            6,
            false,
            1.0,
            Some("Speed 1.25x"),
            false,
            1.25,
            &opts,
            Some(AudioSourceKind::Synthetic),
        )
        .expect("inline overlay renders");
        let rendered = String::from_utf8_lossy(&buf);
        assert!(
            rendered.contains("\x1b7") && rendered.contains("\x1b8"),
            "Inline HUD must save and restore cursor relatively instead of jumping to screen top"
        );
        assert!(
            !rendered.contains("\x1b[1;2H"),
            "Inline HUD must not use absolute fullscreen cursor coordinates"
        );
        assert!(
            rendered.contains('╭') && rendered.contains('╰'),
            "Inline HUD must render rounded border card"
        );
        assert!(rendered.contains("synthetic fallback"));
    }

    #[test]
    fn test_live_renderer_and_theme_cycles() {
        assert_eq!(next_renderer_name("halfblock"), "block");
        assert_eq!(next_renderer_name("block"), "braille");
        assert_eq!(next_renderer_name("braille"), "kitty");
        assert_eq!(next_renderer_name("kitty"), "sixel");
        assert_eq!(next_renderer_name("sixel"), "halfblock");

        assert_eq!(next_theme_name("lava"), "ocean");
        assert_eq!(next_theme_name("unknown_custom"), "lava");
    }

    #[test]
    fn test_palette_transition_completes_smoothly() {
        let t0 = Instant::now();
        let a = resolve_theme("lava").expect("lava");
        let b = resolve_theme("ocean").expect("ocean");
        let tr = PaletteTransition::start(a.clone(), b.clone(), t0);

        let (start_pal, done0) = tr.sample(t0);
        assert_eq!(start_pal, a);
        assert!(!done0);

        let (mid_pal, done_mid) = tr.sample(t0 + Duration::from_millis(200));
        assert_ne!(mid_pal, a);
        assert_ne!(mid_pal, b);
        assert!(!done_mid);

        let (end_pal, done_end) = tr.sample(t0 + Duration::from_millis(500));
        assert_eq!(end_pal, b);
        assert!(done_end);
    }

    #[test]
    fn test_screensaver_guard_grace_and_triggers() {
        let t0 = Instant::now();
        let mut guard = ScreensaverGuard::new(t0);

        // During 350ms grace window, input does not exit
        let early = t0 + Duration::from_millis(100);
        assert!(!guard.should_exit_on_key(KeyEventKind::Press, early));
        assert!(!guard.should_exit_on_mouse(MouseEventKind::Moved, 10, 10, early));

        // After grace window, key release is ignored but key press exits
        let after = t0 + Duration::from_millis(400);
        assert!(!guard.should_exit_on_key(KeyEventKind::Release, after));
        assert!(guard.should_exit_on_key(KeyEventKind::Press, after));

        // First post-grace mouse move records origin; small jitter ignored; >=3 cells exits
        assert!(!guard.should_exit_on_mouse(MouseEventKind::Moved, 20, 10, after));
        assert!(!guard.should_exit_on_mouse(MouseEventKind::Moved, 21, 11, after));
        assert!(guard.should_exit_on_mouse(MouseEventKind::Moved, 23, 10, after));
        assert!(guard.should_exit_on_mouse(
            MouseEventKind::Down(crossterm::event::MouseButton::Left),
            20,
            10,
            after
        ));
    }

    #[test]
    fn test_parse_csi_14t_response() {
        assert_eq!(
            parse_csi_14t_response(b"\x1b[4;720;1280t"),
            Some((1280, 720))
        );
        assert_eq!(
            parse_csi_14t_response(b"junk\x1b[4;1080;1920tmore"),
            Some((1920, 1080))
        );
        assert_eq!(parse_csi_14t_response(b"\x1b[4;0;1280t"), None);
        assert_eq!(parse_csi_14t_response(b"invalid"), None);
    }

    #[test]
    fn test_translate_inline_mouse_maps_relative_row_and_rejects_outside() {
        let mk = |row| MouseEvent {
            kind: MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: 10,
            row,
            modifiers: KeyModifiers::NONE,
        };
        // Inline region occupies rows 20..32 (height 12)
        assert!(translate_inline_mouse(mk(19), 20, 12).is_none());
        assert_eq!(translate_inline_mouse(mk(20), 20, 12).unwrap().row, 0);
        assert_eq!(translate_inline_mouse(mk(26), 20, 12).unwrap().row, 6);
        assert_eq!(translate_inline_mouse(mk(31), 20, 12).unwrap().row, 11);
        assert!(translate_inline_mouse(mk(32), 20, 12).is_none());
    }
}
