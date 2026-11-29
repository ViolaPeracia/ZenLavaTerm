//! 24-bit True Color representation, linear interpolation, and multi-stop palettes.

use crate::ParseColorError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 24-bit RGB Color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Creates a new RGB color.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses an RGB color from a hex string (e.g. `"#ff3b00"` or `"ff3b00"`).
    pub fn from_hex(hex: &str) -> Result<Self, ParseColorError> {
        let clean_hex = hex.trim().trim_start_matches('#');
        if clean_hex.len() != 6 || !clean_hex.is_ascii() {
            return Err(ParseColorError(hex.to_string()));
        }

        let r = u8::from_str_radix(&clean_hex[0..2], 16)
            .map_err(|_| ParseColorError(hex.to_string()))?;
        let g = u8::from_str_radix(&clean_hex[2..4], 16)
            .map_err(|_| ParseColorError(hex.to_string()))?;
        let b = u8::from_str_radix(&clean_hex[4..6], 16)
            .map_err(|_| ParseColorError(hex.to_string()))?;

        Ok(Self::new(r, g, b))
    }

    /// Linearly interpolates between color `a` and `b` by factor `t` in $[0.0, 1.0]$.
    #[inline]
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t_clamped = t.clamp(0.0, 1.0);
        let r = (a.r as f32 + (b.r as f32 - a.r as f32) * t_clamped).round() as u8;
        let g = (a.g as f32 + (b.g as f32 - a.g as f32) * t_clamped).round() as u8;
        let b_val = (a.b as f32 + (b.b as f32 - a.b as f32) * t_clamped).round() as u8;
        Self::new(r, g, b_val)
    }

    /// Formats the color as a hex string `#rrggbb`.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Rgb::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// Palette holding gradient anchor colors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorPalette {
    /// Heat source bottom color (hot).
    pub bottom: Rgb,
    /// Convective middle color.
    pub middle: Rgb,
    /// Cooled top chamber color (cold).
    pub top: Rgb,
    /// Fluid chamber background color.
    pub background: Rgb,
}

impl Default for ColorPalette {
    fn default() -> Self {
        Self {
            bottom: Rgb::new(0xFF, 0x3B, 0x00),     // #ff3b00
            middle: Rgb::new(0xFF, 0x7A, 0x00),     // #ff7a00
            top: Rgb::new(0x7B, 0x2C, 0xFF),        // #7b2cff
            background: Rgb::new(0x0D, 0x0D, 0x15), // #0d0d15
        }
    }
}

impl ColorPalette {
    /// Linearly interpolates all 4 gradient anchors toward `target` by factor `t` in `[0.0, 1.0]`.
    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        Self {
            bottom: Rgb::lerp(self.bottom, target.bottom, t),
            middle: Rgb::lerp(self.middle, target.middle, t),
            top: Rgb::lerp(self.top, target.top, t),
            background: Rgb::lerp(self.background, target.background, t),
        }
    }

    /// Interpolates the 3-stop thermal ramp (`top -> middle -> bottom`).
    #[inline]
    fn sample_thermal_color(&self, temp: f32) -> Rgb {
        let t = temp.clamp(0.0, 1.0);
        if t < 0.5 {
            Rgb::lerp(self.top, self.middle, t * 2.0)
        } else {
            Rgb::lerp(self.middle, self.bottom, (t - 0.5) * 2.0)
        }
    }

    /// Samples lava color with optional ambient furnace background glow, soft outer halo,
    /// and additive `glow_boost` (from active typing ripple crests or audio beat pulses).
    ///
    /// When `ambient_glow` is `false` (required for 1-bit Braille dot thresholding) or `gradient`
    /// is `false` (fast stepped mode), pixels below `threshold` return `self.background` exactly.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn sample_lava_surface(
        &self,
        temp: f32,
        field_intensity: f32,
        threshold: f32,
        sim_y: f32,
        gradient: bool,
        ambient_glow: bool,
        glow_boost: f32,
    ) -> Rgb {
        if !gradient || !ambient_glow {
            return self.sample_lava_stepped(temp, field_intensity, threshold, gradient);
        }

        let boost = glow_boost.clamp(0.0, 1.0);

        // Subtle furnace light cast upward from the heated lamp base.
        let mut bg = if sim_y < 0.36 {
            let h = ((0.36 - sim_y) / 0.36).clamp(0.0, 1.0);
            Rgb::lerp(
                self.background,
                self.bottom,
                (h * h * 0.18 + boost * 0.10 * h).min(0.45),
            )
        } else {
            self.background
        };

        if boost > 0.01 {
            bg = Rgb::lerp(bg, self.middle, (boost * 0.42).min(0.55));
        }

        let halo_start = threshold * 0.55;
        if field_intensity < halo_start {
            return bg;
        }

        let base_color = self.sample_thermal_color(temp);

        if field_intensity < threshold {
            let denom = (threshold - halo_start).max(1e-4);
            let halo = ((field_intensity - halo_start) / denom).clamp(0.0, 1.0);
            return Rgb::lerp(
                bg,
                base_color,
                (halo * halo * 0.42 + boost * 0.22).min(0.82),
            );
        }

        // Physically-inspired volumetric wax shading:
        // - Bottom bulb softly under-lights lower droplets toward `self.bottom`.
        // - Outer rim deepens slightly for curved 3D volume (no inverted white outline).
        // - Deep core glows with theme-faithful subsurface scattering / incandescence.
        let bulb = (1.0 - sim_y).clamp(0.0, 1.0);
        let bulb_sq = bulb * bulb;
        let lit_base = Rgb::lerp(base_color, self.bottom, bulb_sq * 0.24);

        let depth = ((field_intensity - threshold) / (threshold * 1.4)).clamp(0.0, 1.0);
        let shaded = if depth < 0.28 {
            let rim_t = (1.0 - depth / 0.28) * 0.22;
            Rgb::lerp(lit_base, self.background, rim_t)
        } else {
            lit_base
        };

        let core_norm = ((depth - 0.15) / 0.85).clamp(0.0, 1.0);
        if core_norm <= 0.0 {
            return shaded;
        }
        let core_strength =
            (core_norm * core_norm * (0.46 + bulb_sq * 0.24 + boost * 0.24)).clamp(0.0, 0.82);
        let hot_tint = Rgb::lerp(lit_base, self.bottom, 0.30);
        let hot_core = Rgb::lerp(hot_tint, Rgb::new(255, 255, 255), 0.40);
        Rgb::lerp(shaded, hot_core, core_strength)
    }

    /// Samples the gradient based on normalized temperature, field intensity, and gradient smoothing flag.
    pub fn sample_lava_stepped(
        &self,
        temp: f32,
        field_intensity: f32,
        threshold: f32,
        gradient: bool,
    ) -> Rgb {
        if field_intensity < threshold {
            return self.background;
        }

        if !gradient {
            let t = temp.clamp(0.0, 1.0);
            return if t < 0.33 {
                self.top
            } else if t < 0.66 {
                self.middle
            } else {
                self.bottom
            };
        }

        let base_color = self.sample_thermal_color(temp);
        let depth = ((field_intensity - threshold) / (threshold * 1.4)).clamp(0.0, 1.0);
        let shaded = if depth < 0.28 {
            let rim_t = (1.0 - depth / 0.28) * 0.22;
            Rgb::lerp(base_color, self.background, rim_t)
        } else {
            base_color
        };

        let core_norm = ((depth - 0.15) / 0.85).clamp(0.0, 1.0);
        if core_norm <= 0.0 {
            return shaded;
        }
        let core_strength = (core_norm * core_norm * 0.42).clamp(0.0, 0.65);
        let hot_tint = Rgb::lerp(base_color, self.bottom, 0.28);
        let hot_core = Rgb::lerp(hot_tint, Rgb::new(255, 255, 255), 0.36);
        Rgb::lerp(shaded, hot_core, core_strength)
    }

    /// Samples the gradient based on normalized temperature and field intensity using smooth linear interpolation.
    pub fn sample_lava(&self, temp: f32, field_intensity: f32, threshold: f32) -> Rgb {
        self.sample_lava_stepped(temp, field_intensity, threshold, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_parsing() {
        let col = Rgb::from_hex("#ff3b00").expect("Valid hex");
        assert_eq!(col, Rgb::new(0xFF, 0x3B, 0x00));

        let col_no_hash = Rgb::from_hex("7b2cff").expect("Valid hex without hash");
        assert_eq!(col_no_hash, Rgb::new(0x7B, 0x2C, 0xFF));

        assert!(Rgb::from_hex("invalid").is_err());
        assert!(Rgb::from_hex("#123").is_err());
    }

    #[test]
    fn test_from_hex_rejects_multibyte_utf8_without_panic() {
        assert!(Rgb::from_hex("#ééé").is_err());
        assert!(Rgb::from_hex("#🔥🔥").is_err());
    }

    #[test]
    fn test_color_lerp() {
        let black = Rgb::new(0, 0, 0);
        let white = Rgb::new(200, 200, 200);

        let mid = Rgb::lerp(black, white, 0.5);
        assert_eq!(mid, Rgb::new(100, 100, 100));

        assert_eq!(Rgb::lerp(black, white, 0.0), black);
        assert_eq!(Rgb::lerp(black, white, 1.0), white);
    }

    #[test]
    fn test_sample_lava_stepped_gradient_flag() {
        let palette = ColorPalette::default();
        let background = palette.sample_lava_stepped(0.5, 0.5, 1.0, false);
        assert_eq!(background, palette.background);

        // Gradient true interpolates smoothly
        let color_grad = palette.sample_lava_stepped(0.25, 2.0, 1.0, true);
        // Gradient false quantizes to discrete stops
        let color_flat = palette.sample_lava_stepped(0.25, 2.0, 1.0, false);
        assert_eq!(color_flat, palette.top);
        assert_ne!(color_grad, palette.top);
    }

    #[test]
    fn test_sample_lava_surface_glow_and_braille_isolation() {
        let palette = ColorPalette::default();

        // Ambient glow disabled (Braille/flat): pixels below threshold stay exact background
        let no_glow_halo = palette.sample_lava_surface(0.8, 0.85, 1.0, 0.05, true, false, 0.5);
        assert_eq!(no_glow_halo, palette.background);

        // Ambient glow enabled: halo band blends smoothly above background
        let halo_color = palette.sample_lava_surface(0.8, 0.85, 1.0, 0.5, true, true, 0.0);
        assert_ne!(halo_color, palette.background);

        // Furnace glow warms the bottom background while upper empty background stays pure
        let bottom_bg = palette.sample_lava_surface(0.5, 0.0, 1.0, 0.02, true, true, 0.0);
        let top_bg = palette.sample_lava_surface(0.5, 0.0, 1.0, 0.90, true, true, 0.0);
        assert!(bottom_bg.r > palette.background.r);
        assert_eq!(top_bg, palette.background);

        // Volumetric shading: deep core must be brighter than outer rim (no inverted white outline)
        let rim = palette.sample_lava_surface(0.7, 1.02, 1.0, 0.4, true, true, 0.0);
        let core = palette.sample_lava_surface(0.7, 2.6, 1.0, 0.4, true, true, 0.0);
        let luma = |c: Rgb| c.r as u32 + c.g as u32 + c.b as u32;
        assert!(
            luma(core) > luma(rim),
            "Inner lava core ({core:?}) must glow brighter than outer rim ({rim:?})"
        );

        // Glow-off mode must also avoid an inverted bright white outline around blobs
        let no_glow_rim = palette.sample_lava_surface(0.7, 1.02, 1.0, 0.4, true, false, 0.0);
        let no_glow_core = palette.sample_lava_surface(0.7, 2.6, 1.0, 0.4, true, false, 0.0);
        assert!(
            luma(no_glow_core) > luma(no_glow_rim),
            "Glow-off core ({no_glow_core:?}) must be brighter than outer rim ({no_glow_rim:?})"
        );
    }

    #[test]
    fn test_palette_lerp_endpoints_and_midpoint() {
        let a = ColorPalette {
            bottom: Rgb::new(0, 0, 0),
            middle: Rgb::new(100, 0, 0),
            top: Rgb::new(0, 100, 0),
            background: Rgb::new(0, 0, 100),
        };
        let b = ColorPalette {
            bottom: Rgb::new(200, 100, 50),
            middle: Rgb::new(200, 100, 0),
            top: Rgb::new(0, 200, 100),
            background: Rgb::new(100, 0, 200),
        };
        assert_eq!(a.lerp(&b, 0.0), a);
        assert_eq!(a.lerp(&b, -1.0), a);
        assert_eq!(a.lerp(&b, 1.0), b);
        assert_eq!(a.lerp(&b, 2.5), b);
        let mid = a.lerp(&b, 0.5);
        assert_eq!(mid.bottom, Rgb::new(100, 50, 25));
        assert_eq!(mid.middle, Rgb::new(150, 50, 0));
        assert_eq!(mid.top, Rgb::new(0, 150, 50));
        assert_eq!(mid.background, Rgb::new(50, 0, 150));
    }

    #[test]
    fn test_palette_rejects_unknown_fields() {
        let toml_str = r##"
            bottom = "#ff0000"
            color1 = "#00ff00"
        "##;
        assert!(toml::from_str::<ColorPalette>(toml_str).is_err());
    }
}
