//! The CRT screen effect: settings for the `crt` block inside `screen-filter`.

use std::str::FromStr;

use miette::miette;

use crate::appearance::Color;
use crate::utils::MergeWith;
use crate::FloatOrInt;

/// Which CRT look is drawn.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CrtMode {
    #[default]
    Off,
    /// Scanlines, aperture mask, glow, colour split and vignette on a flat screen.
    Flat,
    /// Flat plus barrel curvature, like the glass of a tube.
    Curved,
}

impl CrtMode {
    /// The next mode for `toggle-crt`: flat, then curved, then off.
    pub fn next(self) -> Self {
        match self {
            CrtMode::Off => CrtMode::Flat,
            CrtMode::Flat => CrtMode::Curved,
            CrtMode::Curved => CrtMode::Off,
        }
    }
}

impl FromStr for CrtMode {
    type Err = miette::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "off" => Ok(Self::Off),
            "flat" => Ok(Self::Flat),
            "curved" => Ok(Self::Curved),
            _ => Err(miette!(
                r#"invalid CRT mode, can be "off", "flat" or "curved""#
            )),
        }
    }
}

/// CRT settings. Sizes are in physical (screen) pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Crt {
    /// The mode at startup.
    pub mode: CrtMode,
    /// Barrel curvature, used by the curved mode only.
    pub curve: f64,
    /// Scanline depth, 0 = off.
    pub scanlines: f64,
    /// Distance between scanlines.
    pub scanline_spacing: f64,
    /// RGB aperture-grille stripes, 0 = off.
    pub mask: f64,
    /// Colour split at the screen edges; the centre stays clean.
    pub chroma: f64,
    /// Phosphor glow around bright things, 0 = off.
    pub glow: f64,
    /// Glow radius.
    pub glow_radius: f64,
    /// Corner darkening, 0 = off.
    pub vignette: f64,
    /// Colour cast multiplied over the screen (alpha is ignored).
    pub tint: Color,
    /// GLSL source replacing the built-in look: a path to a file, or the source itself.
    pub custom_shader: Option<String>,
}

impl Default for Crt {
    fn default() -> Self {
        // The owner's tuned values from the Hyprland Black ICE CRT shader.
        Self {
            mode: CrtMode::Off,
            curve: 0.035,
            scanlines: 0.16,
            scanline_spacing: 3.,
            mask: 0.07,
            chroma: 1.6,
            glow: 0.22,
            glow_radius: 3.,
            vignette: 0.3,
            // #f7ffff, a faint ice cast.
            tint: Color::new_unpremul(247. / 255., 1., 1., 1.),
            custom_shader: None,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct CrtPart {
    #[knuffel(child, unwrap(argument, str))]
    pub mode: Option<CrtMode>,
    #[knuffel(child, unwrap(argument))]
    pub curve: Option<FloatOrInt<0, 1>>,
    #[knuffel(child, unwrap(argument))]
    pub scanlines: Option<FloatOrInt<0, 1>>,
    #[knuffel(child, unwrap(argument))]
    pub scanline_spacing: Option<FloatOrInt<1, 16>>,
    #[knuffel(child, unwrap(argument))]
    pub mask: Option<FloatOrInt<0, 1>>,
    #[knuffel(child, unwrap(argument))]
    pub chroma: Option<FloatOrInt<0, 16>>,
    #[knuffel(child, unwrap(argument))]
    pub glow: Option<FloatOrInt<0, 2>>,
    #[knuffel(child, unwrap(argument))]
    pub glow_radius: Option<FloatOrInt<0, 32>>,
    #[knuffel(child, unwrap(argument))]
    pub vignette: Option<FloatOrInt<0, 1>>,
    #[knuffel(child)]
    pub tint: Option<Color>,
    #[knuffel(child, unwrap(argument))]
    pub custom_shader: Option<String>,
}

impl MergeWith<CrtPart> for Crt {
    fn merge_with(&mut self, part: &CrtPart) {
        if let Some(mode) = part.mode {
            self.mode = mode;
        }
        merge!(
            (self, part),
            curve,
            scanlines,
            scanline_spacing,
            mask,
            chroma,
            glow,
            glow_radius,
            vignette,
        );
        merge_clone!((self, part), tint);
        if part.custom_shader.is_some() {
            self.custom_shader.clone_from(&part.custom_shader);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_order() {
        assert_eq!(CrtMode::Off.next(), CrtMode::Flat);
        assert_eq!(CrtMode::Flat.next(), CrtMode::Curved);
        assert_eq!(CrtMode::Curved.next(), CrtMode::Off);
    }

    #[test]
    fn mode_from_str() {
        assert_eq!("flat".parse::<CrtMode>().unwrap(), CrtMode::Flat);
        assert_eq!("curved".parse::<CrtMode>().unwrap(), CrtMode::Curved);
        assert_eq!("off".parse::<CrtMode>().unwrap(), CrtMode::Off);
        assert!("bent".parse::<CrtMode>().is_err());
    }
}
