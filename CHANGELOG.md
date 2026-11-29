# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.1.0] - 2026-11-29 — Kitty & Sixel High-Res Renderers, Live Controls & Screensaver

### Added
- **Kitty Graphics Protocol renderer (`-r kitty`)**: Zero-dependency 24-bit RGB APC renderer (`src/render/kitty.rs`) with built-in Base64 chunking (`4096` B), in-place image replacement (`i=1, p=1`), `z=-1` background placement so the top-left fading HUD renders cleanly on top, and automatic image cleanup via `TerminalGuard` and renderer switches.
- **DEC Sixel renderer (`-r sixel`)**: Zero-dependency DCS Sixel renderer (`src/render/sixel.rs`) using fast 5-bit RGB popularity quantization (`≤ 255` color registers) and Sixel RLE compression for Windows Terminal, Foot, Konsole, WezTerm, iTerm2, and XTerm.
- **Shared bounded graphics dimensions**: Consolidated `framebuffer_dimensions()` in `src/render/mod.rs` supersampling `kitty` and `sixel` at `3x6` pixels per cell (capped at `360x240`, 6-row aligned for Sixel) so CPU rasterization stays responsive while terminals upscale smoothly.
- **Live runtime visual hotkeys & smooth theme cross-fade**:
  - `Ctrl+t`: Cycles through all 12 built-in theme presets with a `0.45s` ease-out cubic `ColorPalette::lerp` cross-fade and synchronized fullscreen `OSC 11` background updates.
  - `Ctrl+o`: Cycles output renderers live (`halfblock` → `block` → `braille` → `kitty` → `sixel`) while cleaning up Kitty image state and preserving `braille` 1-bit glow isolation.
  - `Ctrl+g`: Toggles soft ambient glow live during a session.
- **Screensaver mode (`--screensaver`)**: Fullscreen ambient mode with a `350ms` startup grace window that exits cleanly on any keypress, mouse click/scroll, or mouse movement (`≥ 3` cells) — designed for `tmux lock-command` and idle terminal hooks.
- **Animated README demo (`assets/demo.gif`)**: Added a live animated demonstration of volumetric lava shading, expanding ripple waves, and `Ctrl+t` theme cross-fading to `README.md`.
- **Renderer benchmarks**: Added `kitty_240x144` and `sixel_240x144` Criterion benchmarks in `benches/field_and_render.rs`.

### Changed
- **Setup wizard & snapshot support**: Extended `src/config/schema.rs`, `src/config/wizard.rs`, and `src/widget/snapshot.rs` to validate, select, and snapshot `kitty` and `sixel` renderers alongside `halfblock`, `block`, and `braille`.
- **Proportional HUD background sampling**: Updated `sample_under_cell` in `src/main.rs` to sample proportionally across arbitrary framebuffer scales so HUD alpha blending stays accurate on supersampled `kitty` and `sixel` viewports.
- **Community doc cleanup**: Removed unused template `CODE_OF_CONDUCT.md` and stale `SECURITY.md`.

### Fixed
- **Full-viewport Sixel scaling**: Queried real terminal pixel dimensions (`CSI 14 t` on Windows Terminal, `terminal::window_size()` on Unix, `10x20` px/cell fallback) and upscaled directly inside `SixelRenderer`'s source-domain RLE encoder (with 6px bottom headroom) so Sixel fills the entire window smoothly without increasing rasterization cost.
- **Clean HUD clearing on graphics renderers (`kitty`, `sixel`)**: Cleared HUD rows `1..=3` inside Synchronized Output whenever the HUD is active or disappearing so shorter theme/status messages never leave trailing border artifacts on top of graphics layers.
- **Eye-friendly glow-off shading**: Replaced the legacy inverted bright-white outline in `ColorPalette::sample_lava_stepped` with theme-faithful curved volumetric shading (deep rim, warm core) while keeping sub-threshold pixels strictly `palette.background` for 1-bit `braille`.
- **Braille HUD fade artifacts**: Blended HUD background cells toward `palette.background` on `braille` so fading out no longer leaves solid colored block bars over Braille dots.
- **Inline mouse interaction mapping**: Synced `inline_top_row` from cursor position and translated `--inline` mouse events relative to the inline viewport while ignoring clicks outside it.

## [2.0.0] - 2026-11-28 — Volumetric Visual Overhaul, Interactive Setup, Real-World Audio & Audit Hardening

### Breaking Changes
- **Keyboard shortcuts moved to `Ctrl+<key>` (freeing all letter keys and `Space` for typing ripples)**: Quit is now `Esc`, `Ctrl+q`, or `Ctrl+c` (plain `q` now creates a ripple); Pause/Resume is `Ctrl+p` (plain `p` and `Space` now create ripples); Reset is `Ctrl+r` (plain `r` now creates a ripple).
- **Strict TOML schema validation (`#[serde(deny_unknown_fields)]`)**: Unknown keys or typos in `config.toml` now return a parse error naming the config file path instead of being silently ignored (legacy `#[serde(alias = ...)]` keys remain supported).
- **Fail-fast explicit audio requests**: Passing `--audio-loopback` on non-Windows or a nonexistent `--audio-device` now exits with an actionable error instead of silently substituting synthetic beats.
- **Rust library crate API updates**: Updated `rasterize_simulation` (now takes `&RasterizeOptions`), `SpectrumAnalyzer::analyze(&mut self, pcm)`, `create_audio_provider(config, allow_fallback)`, and `Simulation::apply_audio_signals(dt, audio)`. See the binary-first SemVer policy in `src/lib.rs`.
- **Default simulation density**: Default `[simulation].blobs` increased from `12` to `18` paired with compact-support metaball falloff and area-preserving aspect-ratio scaling.

### Added
- **Volumetric wax shading, compact-support metaballs, convective swirl & isotropic aspect ratio**: Replaced the inverted outer white rim with physically-inspired 3D volumetric shading (deep curved rim, theme-faithful glowing core, and bottom bulb under-lighting) across all 12 presets; added a compact-support metaball kernel (`d < 2.2 * r`) so 10–32 blobs stay distinct without far-field clumping; added 2D convective swirl and soft blob separation; added area-preserving `(sqrt(aspect), 1/sqrt(aspect))` scaling plus optional `molten_pool` (`false` by default) and `glow` (`true` by default, auto-disabled on 1-bit `braille` and stepped modes). Fullscreen mode disables line-wrap (`\x1b[?7l`) and syncs native terminal padding via `OSC 11/111` for edge-to-edge rendering on Windows Terminal / PowerShell.
- **Flicker-free fading top-left HUD & transparent audio UX**: Added `AudioSourceKind` (`SystemAudio`, `InputDevice`, `Synthetic`), a rounded-border top-left status HUD (`Ctrl+i` / `Tab`) wrapped in Synchronized Output (`\x1b[?2026h…l`) that smoothly alpha-fades back into the live lava in both fullscreen and `--inline` modes, an automatic `[audio: synthetic fallback]` warning badge whenever audio degrades to synthetic beats, and `--no-audio-fallback` strict mode.
- **Interactive first-run & `--config` setup wizard**: Added a keyboard-driven TUI setup menu (`src/config/wizard.rs`) triggered on first bare `lavaterm` run or anytime via `lavaterm --config` / `--setup` (with live theme color swatches, `save_config()`, and `--no-setup` opt-out).
- **Visible expanding typing ripples, `Ctrl+` shortcuts & responsive speed control**: Added bounded expanding `RippleWave` surface rings with QWERTY spatial mapping so every letter and `Space` produces unmistakable ripples; moved letter commands to `Ctrl+p` (pause), `Ctrl+r` (reset), `Ctrl+q`/`Ctrl+c`/`Esc` (quit), `Ctrl+i`/`Tab` (HUD); wired `+`/`-` and arrow keys to real `speed_scale` (`0.25x..4.0x`) with safe physics substepping and instant HUD feedback.
- **Real-world audio responsiveness (Adaptive AGC, Parseval RMS, `I32`/`F64`)**: Upgraded live capture to a 2048-sample zero-allocation FFT with Parseval band RMS energy and noise-gated Adaptive Auto-Gain Control (AGC) so quiet and loud music both stay lively; added `I32`/`F64` PCM ingestion; fixed transient Seqlock contention to hold the last live frame instead of injecting synthetic beats; added smooth idle decay and `audio_beat_envelope` glow/radius breathing.
- **MSRV & packaging verification**: Declared `rust-version = "1.86"` in `Cargo.toml` with a dedicated `msrv-check` CI job; added real Windows MSI silent install/launch/uninstall checks in `package.yml`, `--require-packages` enforcement in `scripts/smoke_test.py`, and `ldd` dynamic library auditing in `scripts/package_linux.sh`.
- **Animated SVG README banner**: Replaced `assets/lavaterm-banner.svg` with a lightweight animated gooey metaball lamp banner.
- `scripts/smoke_test_windows.ps1`: Zero-dependency PowerShell automated smoke test suite for Windows (25 cases covering metadata, headless, snapshots, audio enumeration, CLI validation, and theme/config error checks).
- `Simulation::nudge_buoyancy(delta)`, `Simulation::base_params()`, `Simulation::set_base_params()`, `Simulation::apply_compact_scales()`, and `Simulation::reset()`.

### Changed
- **Strict TOML schema validation**: Added `#[serde(deny_unknown_fields)]` across all configuration structs (preserving legacy `#[serde(alias = ...)]` keys) and included the config file path in TOML parse errors.
- **Ergonomic audio CLI flags**: `--audio-loopback` and `--audio-device` now automatically enable audio-reactive mode (and reject conflicts with `--system`), while failing fast on unsupported non-Windows loopback or nonexistent explicit device names instead of silently falling back to synthetic beats.
- **Hardened release pipeline**: Propagated `VERSION` overrides through `scripts/package_linux.sh` and `scripts/package_windows.ps1`; pinned official `AppImage/appimagetool` `v1.9.1` with SHA-256 verification (removing the deprecated `AppImageKit`/`continuous` fallback); removed `continue-on-error: true` from SLSA build provenance attestations in `release.yml`; documented explicit tag pushing (`git push origin vX.Y.Z`) in `docs/releasing.md`.
- **Binary-first library SemVer policy**: Documented library SemVer scope in `src/lib.rs` and `CursorMode::Stream` LF-only output contract in the renderer modules.
- **Documentation consolidation**: Consolidated `docs/` into 5 guides (`docs/README.md`, `docs/configuration.md`, `docs/troubleshooting.md`, `docs/architecture.md`, `docs/releasing.md`) and removed inaccurate telemetry/keybinding descriptions (`GetProcessIoCounters`, nonexistent theme/renderer cycling).

### Fixed
- **FPS-independent audio reaction**: Converted bass EMA smoothing (`1 - exp(-dt / tau)`), shimmer, and treble jitter (`sqrt(dt)`) in `Simulation::apply_audio_signals` to frame-rate-independent `dt` formulas.
- **`[widget]` TOML isolated from normal mode**: Scoped `[widget]` `compact`, `inline`, `width`, and `height` settings strictly to widget/inline/snapshot modes in `resolve_policy()` so configuring widget defaults never hijacks normal interactive sessions or breaks terminal resize.
- **Dynamic compact scaling on terminal resize**: Recomputed compact profiles idempotently on `Event::Resize` without compounding physics/radius scales or reinitializing the simulation.
- **Inline renderer height tracking**: Tracked `last_rendered_rows` across `HalfBlockRenderer`, `BlockRenderer`, and `BrailleRenderer`, emitted `\x1b[K` per row and `\x1b[J` on viewport shrink, and printed a clean trailing newline on inline exit.
- **Linux runtime ALSA packaging dependencies**: Added `Depends: libc6, libasound2t64 | libasound2` to `.deb` control metadata and `depends=('gcc-libs' 'alsa-lib')` / `makedepends=('cargo' 'git' 'pkgconf')` across Arch/AUR `PKGBUILD` and `.SRCINFO` files; fixed `Apache-2.0` license and tarball directory (`ZenLavaTerm-$pkgver`) in `packaging/arch/` and `packaging/aur/`.
- **Audio-reactive boom/shimmer & WASAPI pause handling**: Added edge-detonated bass shockwaves with inward rebound and soft-music radius/temperature shimmer in `Simulation::apply_audio_signals`; decayed idle WASAPI loopback ring buffers to silence after 120ms without new samples; ignored non-fatal `cpal::ErrorKind::Xrun` / `DeviceChanged` / `RealtimeDenied` callbacks so pausing playback does not trigger synthetic fallback beats.
- **CLI argument validation & conflict enforcement**: Applied CLI overrides (`--blobs`, `--renderer`, `--fps`, `--width`/`--height`, `--shockwave-force`, `--stir-force`) into `Config` and ran `Config::validate()` before simulation startup; rejected explicit `--system` + `--audio` combinations with a clear conflict error; enforced upper bounds on `widget.width`/`widget.height` (`1..=1000`) and `target_fps` (`1..=240`) in `Config::validate()` and `resolve_policy()`.
- **Terminal cleanup safety & inline rendering**: Added an RAII `TerminalGuard` in `run_event_loop` to restore mouse capture, alternate screen, cursor visibility, and raw mode on any early error return; initialized system and audio providers before entering raw mode; wired `CursorMode::Inline` / `CursorMode::Absolute` into renderers based on `InteractiveMode`.
- **Consistent simulation seed on reset**: Unified startup and `Action::Reset` to use `DEFAULT_SEED` (`1337`).
- **Cargo manifest warnings**: Removed redundant `package.homepage` and moved `signal-hook` to `[target.'cfg(unix)'.dependencies]`.
- **`--system` mode lost all blob size variety** (#84): `Simulation::apply_signals` overwrote `blob.radius` with an `i % 3` formula, collapsing every metaball onto 3 repeating sizes within ~100ms of startup. Radius modulation is now applied per-blob on top of each blob's own generated radius (`base_radii`), so 12 blobs keep 12 distinct sizes.
- **Reactive modes ignored `[simulation]` configuration** (#84): `apply_signals` and `apply_audio_signals` hardcoded `noise = 0.15 * …` and `buoyancy = 0.50 + …`, discarding values the user set in `config.toml` and that `Config::validate()` had already accepted. Modulation is now expressed as a multiplier on the configured base, so `noise = 0.0` stays `0.0` and a high configured `buoyancy` is respected.
- **Keyboard speed control was dead in reactive modes** (#84): `Action::SpeedUp` / `SlowDown` wrote `sim.params.buoyancy` directly, but the next signal poll overwrote it, so the keys appeared broken. User input is now accumulated as `user_buoyancy_offset` and reapplied on top of the reactive value, making the signal application idempotent.
- **`Action::Reset` restored modulated physics** (#84): reset rebuilt the simulation from the reactive-modulated `params` instead of the user's configuration. It now uses the new `Simulation::base_params()`.
- **`Simulation::new` silently rewrote valid `[simulation].buoyancy` values** (#84): construction clamped `params.buoyancy` into the historical `apply_pressure` range of `0.1..=3.0`, so a configured `buoyancy = 0.0` (to disable buoyancy) became `0.1` and `buoyancy = 5.0` became `3.0` — both of which `Config::validate` accepts. The clamp was applied to the total rather than to the user offset alone, and construction now performs no clamp at all.
- **Keyboard speed control banked invisible credit** (#84): the user buoyancy offset kept accumulating after the effective value had saturated, so ~5 `SlowDown` presses after a long `SpeedUp` hold produced no visible change. The offset is now bounded by the headroom that can still affect the result relative to the current reactive value.
- **`CompactScaler::adapt_simulation` lost compact physics on the next signal poll** (#84): it assigned `sim.params` directly, leaving the new `base_params` baseline untouched, so the next `apply_signals` / `apply_audio_signals` / `nudge_buoyancy` rebuilt `params` from the *un-compacted* baseline and silently discarded the compact buoyancy and noise scaling. It now installs the adapted physics through the new `Simulation::set_base_params`.
- **`Simulation::apply_radius_scale` compounded on repeated calls** (#84): it multiplied `blob.radius` in place, so applying the same scale twice scaled by its square. It now recomputes from the generated base radii, making it idempotent. The bug was latent — no runtime path called it twice on the same simulation — but `Action::Reset` came close.
- **`cargo clippy -D warnings` failure on newer toolchains** (#84): fixed `clippy::redundant_closure` in `src/audio/native.rs` (`catch_unwind(|| …)` → `catch_unwind(…)`), unblocking the `AGENTS.md` §5 CI gate.
- **Audio mode retained a stale radius multiplier** (#84): `apply_audio_signals` did not reset `radius_multiplier`, so a radius scale set by system signals would persist if audio signals were ever applied to the same simulation. It now resets to `1.0`. Not reachable today, since `--system` and `--audio` are mutually exclusive.

## [1.0.1] - 2026-09-03 — Codebase Hygiene, Dependency Optimization & Patch Release

### Refactored & Optimized
- **Test Fixture Isolation**: Relocated `MockAudioStreamFeeder` (~230 LOC) out of production binary `src/audio/provider.rs` into shared integration test fixtures `tests/common/mod.rs`.
- **Direct Dependency Elimination**: Removed `thiserror` as a direct crate dependency by manually implementing standard `std::fmt::Display`, `std::error::Error`, and `From<std::io::Error>` on `LavaError`.
- **Native Serde Migration**: Replaced manual AST re-writing engine `src/config/migrate.rs` (-144 LOC) with native Serde field aliases (`#[serde(alias = "...")]`) across config structs.
- **PaletteConfig Consolidation**: Merged duplicated `PaletteConfig` struct into `pub type PaletteConfig = ColorPalette;` with `#[serde(default)]`, ensuring robust partial table deserialization.
- **Dead Code Pruning**: Removed unused `resample_linear`, `push_resampled`, and dormant `widget::multiplexer` module.
- **Dependency Upgrades**: Upgraded dependencies to latest releases (`crossterm 0.29`, `signal-hook 0.4`, `criterion 0.8`, `cpal 0.18`) via PR #71 and #72.
- **SemVer Stability**: Fully preserved public API exports under `lavaterm::theme` and `Simulation::field` for 100% backward compatibility.

## [1.0.0] - 2026-08-21 — Phase 12: Audio Architecture, High Performance & V1.0 Release Candidate

### Added
- Decoupled cross-platform native audio streaming architecture (`LiveAudioProvider` in `src/audio/capture.rs`) powered by `cpal`, implementing real cross-platform hardware audio capture (WASAPI on Windows, ALSA on Linux, CoreAudio on macOS).
- Runtime audio stream fallback and live resumption: `stream_alive: Arc<AtomicBool>` shared across native CPAL error callbacks and `LiveAudioProvider::poll_signals()`, gracefully falling back to `SyntheticAudioGenerator(bpm)` upon hardware disconnection and automatically resuming live processing upon stream recovery.
- Hardware audio frame stream simulator (`MockAudioStreamFeeder` in `src/audio/provider.rs`) for continuous real-time audio testing across f32, i16, and u16 formats, hardware disconnect/reconnect transitions, buffer overrun/underrun resilience, and wrap-around snapshot coherence.
- SPSC `PcmRingBuffer` in `src/audio/ring_buffer.rs` featuring lock-free reader paths, serialized atomic CAS producer guard (`producer_guard`), and 64-bit sequence lock (`version: AtomicU64`) strictly guaranteeing tear-free snapshot consistency under wrap-around without unverified fallbacks, paired with graceful synthetic delegation in `LiveAudioProvider` upon contention.
- Unified cross-platform audio provider factory (`create_audio_provider`, `create_live_audio_provider`, and `list_audio_devices` in `src/audio/mod.rs`) with guaranteed lifetime retention of active stream backends and graceful synthetic fallback.
- CLI audio flags: `--audio-device <DEVICE>` for selecting specific capture devices and `--list-audio-devices` for enumerating available endpoints.
- TOML configuration `[audio]` schema extension with `device: Option<String>`.
- Multi-channel PCM audio ingestion, stereo-to-mono downmixing, 16-bit integer PCM normalization, and linear sample-rate resampling (`48kHz` <-> `44.1kHz`) in `PcmRingBuffer`.
- Public API freeze and backward-compatible TOML configuration migration engine (`src/config/migrate.rs`) automatically upgrading legacy schemas (`num_blobs`, `renderer_type`, `target_fps`, `smooth_gradient`, `tempo`, `compact_mode`).
- Community package manager manifests and recipes: Homebrew Formula (`packaging/homebrew/lavaterm.rb`) and Arch Linux AUR (`packaging/aur/PKGBUILD` and `.SRCINFO`).
- Fail-closed package manager manifest release synchronization tooling (`scripts/update_package_manifests.sh`).
- Comprehensive micro-benchmark suite (`benches/field_and_render.rs`) with Criterion profiling across scalar field math, multi-resolution rasterization, renderers, Radix-2 FFT window sizes (512, 1024, 2048), linear resampling, lock-free ring buffer under multi-threaded wrap-around contention, and simulation pipeline.


### Optimized & Hardened
- Optimized scalar field potential evaluation and weighted temperature calculations in `src/core/field.rs` with loop invariant hoisting and vectorization-friendly math.
- Optimized framebuffer rasterization in `src/render/mod.rs` with precomputed inverse dimensions and direct contiguous slice indexing, eliminating per-pixel bounds check overhead.
- Optimized `HalfBlockRenderer`, `BlockRenderer`, and `BrailleRenderer` with direct slice indexing and pre-allocated formatting buffers.
- Recorded targeted 50.7% benchmark speedups on stepped gradient rasterization loops (achieving 15,954 FPS vs 7,865 FPS smooth gradient), maintaining 4,096 FPS full-frame audio composite throughput (consuming <1.5% CPU at 60 FPS) and validating SPSC Seqlock ring buffer throughput under multi-threaded contention, documented in [`docs/benchmarks/benchmark_baseline.md`](docs/benchmarks/benchmark_baseline.md).
- Expanded automated test suite to 144 tests (121 unit tests + 23 integration tests) covering 100% of functional paths.

## [0.11.0] - 2026-08-19 — Phase 11: Cross-Platform Expansion


### Added
- Native Windows system metrics provider (`WindowsSystemProvider` in `src/reactive/windows.rs`) using zero-dependency Win32 APIs: `GetSystemTimes` for CPU tick deltas, `GlobalMemoryStatusEx` for RAM utilization, `GetSystemPowerStatus` for battery and AC line status, and `GetProcessIoCounters` for I/O activity.
- Native macOS system metrics provider (`MacOSSystemProvider` in `src/reactive/macos.rs`) using Mach kernel subsystem APIs: `host_statistics64` with `HOST_CPU_LOAD_INFO` for CPU load and `HOST_VM_INFO64` for memory pages.
- Dynamic cross-platform system provider factory (`default_system_provider()`) instantiating the platform-appropriate provider on Linux, Windows, macOS, or `MockSystemProvider` on other platforms with guaranteed graceful degradation.
- Native Windows console control signal handler (`setup_signal_handler` with `SetConsoleCtrlHandler`) catching `CTRL_C_EVENT` and `CTRL_CLOSE_EVENT` to cleanly disable raw mode, restore alternate screen, and show the cursor before exit.
- Cross-platform configuration path discovery (`src/config/mod.rs`) supporting standard XDG (`$XDG_CONFIG_HOME`), Windows `%APPDATA%\lavaterm\config.toml`, Windows `%USERPROFILE%`, macOS `$HOME/Library/Application Support/lavaterm/config.toml`, and Unix `~/.config/lavaterm/config.toml`.
- Cross-platform desktop theme cache discovery in Pywal and Wallust supporting `LOCALAPPDATA`, `APPDATA`, `USERPROFILE`, `XDG_CACHE_HOME`, and `HOME`.
- Comprehensive cross-platform unit and integration test suite (120 tests total) covering system provider contracts, audio provider contracts, headless execution across platforms, lifecycle transitions, and configuration discovery across all OS path layouts.

### Fixed & Hardened
- Unified Mach kernel `host_statistics64` FFI declarations at module level in `src/reactive/macos.rs` for reliable compilation across Darwin targets.
- Hardened Windows console control handler with `OnceLock` global flag management and safe warning fallbacks.
- Allowed dead code attributes where appropriate for cross-target compilation without warnings under `-D warnings`.
- Enabled graceful fallback for SLSA build provenance attestations in private repository workflows.

### Packaging & CI/CD
- Implemented three-tier CI/CD architecture: PR CI (`ci.yml`), Release Candidate Packaging (`package.yml`), and Strict SemVer Production Release (`release.yml`).
- Streamlined minimal official desktop release matrix: Linux AppImage (`x86_64`), Linux DEB (`x86_64`), Windows MSI (`x86_64` via WiX), and macOS Universal DMG (`arm64` + `x86_64`).
- Added atomic GitHub Release publishing with consolidated `SHA256SUMS.txt` manifest, builder checksum verification, and SLSA build provenance attestations.
- Added native Windows MSI installer packaging script (`scripts/package_windows.ps1`) and WiX Toolset configuration (`wix/main.wxs`).
- Added Linux AppImage and DEB packaging script (`scripts/package_linux.sh`) and desktop integration assets.
- Added macOS Universal DMG packaging script (`scripts/package_macos.sh`) with `lipo` fat binary bundling.

### Documentation
- Updated `README.md`, `docs/roadmap.md`, `docs/architecture.md`, `docs/reactive.md`, `docs/configuration.md`, `docs/packaging.md`, `docs/maintain.md`, and `docs/github_issues.md` to reflect Phase 11 cross-platform capabilities.

## [0.11.0-alpha] - 2026-08-17 — Phase 10: Interactive Physics & Input Mode

### Added
- Interaction domain model (`Interaction` enum in `src/core/interaction.rs`) supporting radial shockwaves, directional drag stirring, acoustic wave ripples, scroll pressure, and localized thermal pulses.
- Bounded interaction physics in `Simulation::apply_interaction()` preventing velocity explosion and thermal instability.
- Terminal-to-simulation coordinate mapper (`src/input/coords.rs`) converting character grid cells to normalized $[0.0, 1.0]$ simulation coordinates with accurate vertical inversion.
- Stateful `MouseTracker` (`src/input/mouse.rs`) converting mouse clicks to shockwaves, dragging to fluid stirring velocity vectors, right clicks to thermal pulses, and scroll events to buoyancy pressure changes.
- Keyboard typing acoustic wave ripples (`map_key_event_with_ripple` in `src/input/keyboard.rs`).
- Fail-safe terminal mouse capture lifecycle (`EnableMouseCapture`/`DisableMouseCapture`) with panic hook and signal handler cleanup.
- CLI switches: `--no-mouse`, `--no-ripple`, `--shockwave-force <FORCE>`, `--stir-force <FORCE>`.
- TOML configuration `[interaction]` schema supporting `mouse`, `keyboard_ripple`, `shockwave_force`, and `stir_force`.
- Comprehensive unit and integration test suite covering coordinate mapping, drag tracking, shockwave propagation, and full interactive pipeline.

### Fixed & Hardened (Phase 10 Review Findings)
- Enforced strict finite floating-point validation (`is_finite()`) across all configuration fields, rejecting `NaN`, `+Infinity`, and `-Infinity`.
- Aligned `shockwave_force` and `stir_force` validation with documentation to strictly enforce bounded `[0.1, 10.0]` range.
- Made panic hook dynamically aware of actual execution mode (`is_fullscreen`), preventing improper `LeaveAlternateScreen` invocations during inline execution.
- Filtered `KeyModifiers::CONTROL` (except `Ctrl+C`) and `KeyModifiers::ALT` in keyboard mapping to prevent terminal control shortcuts from becoming spurious ripple events.
- Isolated mouse drag tracking exclusively to left-button interactions, preventing right-click events from perturbing drag vectors.
- Normalized mouse drag stirring velocity by elapsed sampling time $\Delta t$ (`dx / dt`, `dy / dt`), eliminating terminal mouse-event rate dependency.
- Added stress and regression test suites covering rapid shockwave bursts, continuous drag sequences, compact scaling resets, modifier keys, and floating-point boundary conditions.

## [0.10.0] - 2026-08-16 — Phase 9: Multiplexer & Widget Mode (tmux / zellij)

### Added
- Multiplexer environment adapter (`src/widget/multiplexer.rs`) detecting active `tmux` (`TMUX`) and `zellij` (`ZELLIJ`) contexts with testable dependency injection abstractions.
- Adaptive compact geometry scaler (`src/widget/compact.rs`) with deterministic `CompactProfile` calculation adapting blob counts (2–8) and particle radii for micro/compact split-panes (`< 40` cols or `< 15` rows).
- Single-shot ANSI True Color frame serializer (`render_snapshot` in `src/widget/snapshot.rs`) for embedding into `tmux` status bars (`status-right`), `zellij` plugins, polybar, and external scripts.
- In-place interactive inline rendering mode (`--inline`) operating cleanly without alternate-screen allocation.
- Centralized widget policy resolver (`src/widget/policy.rs`) enforcing precedence (`CLI > TOML > Defaults`) and rejecting conflicting execution flags.
- CLI switches: `--fps <FPS>`, `--compact`, `--widget`, `--inline`, `--snapshot`, `--width <COLS>`, `--height <ROWS>`.
- TOML configuration `[widget]` schema supporting `compact`, `fps`, `inline`, `width`, `height`, and `adapt_blobs`.
- Comprehensive unit and integration test coverage across micro-geometries (`20x1`, `20x2`, `20x3`), compact scaling, and policy validation.

### Fixed & Hardened (v0.10.0 Stabilization)
- Fixed Arch Linux release packaging CI and local build scripts with native `PKGBUILD` and `makepkg` source tarball packaging.
- Applied `radius_scale` in `CompactScaler` and `Simulation`, scaling individual blob radii alongside physics parameters in compact mode.
- Removed `panic = "abort"` in release profile to ensure proper panic hooks and terminal state restoration.
- Added safe Unix signal handling for `SIGINT` and `SIGTERM`, ensuring raw mode is disabled and cursor restored on external termination.
- Validated target frame rate in `resolve_policy`, rejecting `fps == 0` with typed `LavaError::Config`.
- Fixed inline mode terminal resize logic to preserve configured/target height rather than hardcoding 10 rows.
- Converted `compute_fft` in `src/audio/fft.rs` from panicking `assert!` statements to returning typed `LavaError::Audio` validation errors.
- Enforced configuration validation on default config fallback paths in `load_config(None)`.
- Scoped internal Linux `/proc` and `/sys` parsers to `pub(crate)`.
- Added `$XDG_CONFIG_HOME` discovery support in `default_config_path()`.
- Added `thermal_transfer_rate` to `SimulationConfig` and wired into runtime physics initialization.
- Implemented `gradient: bool` support in `rasterize_simulation_options` and removed obsolete `double_buffering` field.
- Hardened CI and Release GitHub Actions workflows with pinned commit SHAs, restricted permissions, and `cargo-audit` step.
- Updated `SECURITY.md` supported version table to `0.10.x`.

## [0.9.0] - 2026-08-16 — Phase 8: Theme Engine & Desktop Ricing

### Added
- Modular `theme` engine decoupled from terminal rendering and simulation physics (`src/theme/`).
- 12 curated high-aesthetic built-in presets: `lava` (default), `ocean`, `cyberpunk`, `synthwave`, `nord`, `forest`, `monochrome`, `matrix`, `sunset`, `dracula`, `catppuccin`, and `tokyo-night`.
- Dynamic Linux desktop color extraction from Pywal (`~/.cache/wal/colors.json` and flat `colors`).
- Dynamic Linux desktop color extraction from Wallust (`~/.cache/wallust/colors.json`, `nix-colors.json`).
- Auto-detection engine (`--theme auto`) querying active desktop schemes with robust fallback.
- Custom user theme file parser supporting arbitrary JSON and TOML formats.
- CLI argument `-t`, `--theme <NAME|AUTO|PATH>` and TOML `[theme]` configuration section.
- Comprehensive unit and integration test suite covering theme resolution, JSON/TOML parsing, and preset rasterization.

## [0.8.0] - 2026-08-16 — Phase 7: Audio-Reactive Mode

### Added
- Zero-dependency Cooley-Tukey Radix-2 Fast Fourier Transform (FFT) with Hann windowing (`SpectrumAnalyzer`).
- Frequency energy spectrum band extractor partitioning into `bass` (20-250 Hz), `mid` (250-4000 Hz), and `treble` (4000-20000 Hz).
- Decoupled `AudioSignals` domain structure and `AudioProvider` trait.
- Thread-safe circular `PcmRingBuffer` and `LiveAudioProvider` decoupling audio capture from 60 FPS rendering.
- `SyntheticAudioGenerator` procedural beat generator for headless testing and demos.
- Dynamic physical fluid modulation in `Simulation`: bass kick upward convective surges, midrange fluid turbulence, treble kinetic jitter.
- CLI flag `--audio` and TOML configuration section `[audio]`.
- Integration and unit test suites verifying FFT frequency isolation and audio-reactive simulation.

## [0.6.0] - 2026-08-16 — Phase 6: System-Reactive Ambient Observability

### Added
- Decoupled `SystemSignals` domain model normalizing CPU, Memory, Battery, and I/O metrics in `[0.0, 1.0]`.
- Trait-based `SystemProvider` abstraction and deterministic `MockSystemProvider`.
- Native zero-dependency Linux metrics collector (`LinuxSystemProvider`) reading `/proc/stat`, `/proc/meminfo`, `/proc/diskstats`, and `/sys/class/power_supply` with graceful fallback handling.
- Dynamic physical fluid modulation in `Simulation`: CPU turbulence, RAM blob scaling, and Battery buoyancy.
- CLI switch `--system` and TOML configuration section `[reactive]` with customizable polling interval.
- Headless and interactive event loops integrated with background metric poller.
- Comprehensive unit and integration test coverage for signal gathering and fluid reaction.

## [0.4.0] - 2026-08-16 — Phase 4: Multi-Renderer Architecture & Performance Benchmarks

### Added
- Braille dot matrix (`U+2800`..`U+28FF`) 2x4 sub-pixel terminal renderer (`BrailleRenderer`).
- Multi-renderer CLI selection switch: `lavaterm --renderer [halfblock|block|braille]`.
- Dynamic aspect-ratio and virtual canvas resizing for sub-cell rendering grids.
- Criterion micro-benchmark suite (`benches/field_and_render.rs`) for field evaluation and ANSI renderer serialization.
- Automated multi-platform GitHub Release workflow (`.github/workflows/release.yml`) for Linux, macOS, and Windows with SHA256 checksums.
- End-to-end integration tests covering all 3 terminal renderers.

## [0.1.0] - 2026-08-16 — Phase 0 & Phase 1-3: Core Simulation & Terminal MVP

### Added
- Initial project bootstrap, repository foundation, and community health guidelines.
- Decoupled unidirectional architecture: `core`, `render`, `config`, and `input`.
- 2D Metaball continuous scalar field evaluation and convective fluid physics.
- In-memory `VirtualFramebuffer` abstraction with 24-bit True Color palette interpolation.
- Unicode Half-Block (`▀`) and Full-Block (`█`) terminal renderers.
- TOML configuration parser with default fallback and validation.
- Interactive terminal event loop with crossterm, raw mode, alternate screen, and panic recovery hooks.
- Cross-platform GitHub Actions CI workflow for Linux, macOS, and Windows.
