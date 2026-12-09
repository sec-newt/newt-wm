use niri_config::{CrtMode, ScreenFilter};

use crate::render_helpers::RenderTarget;
use crate::zoom::MIN_ZOOM;

/// Runtime state of the whole-screen color filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenFilterState {
    pub invert: bool,
    pub dim: bool,
    pub crt: CrtMode,
}

impl ScreenFilterState {
    /// Initial state from the config; dim is always off at start.
    pub fn from_config(cfg: &ScreenFilter) -> Self {
        Self {
            invert: cfg.invert,
            dim: false,
            crt: cfg.crt.mode,
        }
    }

    pub fn is_active(&self) -> bool {
        self.invert || self.dim || self.crt != CrtMode::Off
    }

    pub fn brightness(&self, cfg: &ScreenFilter) -> f32 {
        if self.dim {
            cfg.dim_brightness as f32
        } else {
            1.0
        }
    }

    /// Keeps the runtime invert and CRT states across a reload unless the config changed
    /// `invert` or `crt { mode }`.
    pub fn on_config_reload(&mut self, old: &ScreenFilter, new: &ScreenFilter) {
        if old.invert != new.invert {
            self.invert = new.invert;
        }
        if old.crt.mode != new.crt.mode {
            self.crt = new.crt.mode;
        }
    }
}

/// Runtime overrides of the visual aids, toggled by actions and kept across config reloads.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct VisualsOverride {
    /// Flips dim-inactive from its config state.
    pub dim_inactive_toggled: bool,
    /// Flips focus-flash from its config state.
    pub focus_flash_toggled: bool,
}

/// Whether an output render goes through the post-processing offscreen (zoom and/or filter).
///
/// Only on-screen renders are post-processed, so captures and screencasts stay unzoomed and
/// unfiltered. A NaN zoom level counts as 1.
pub fn needs_postprocess(target: RenderTarget, zoom: f64, filter: &ScreenFilterState) -> bool {
    // A NaN level compares false, so it doesn't count as zoomed.
    target == RenderTarget::Output && (zoom > MIN_ZOOM || filter.is_active())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postprocess_only_for_display_and_only_when_needed() {
        let off = ScreenFilterState {
            invert: false,
            dim: false,
            crt: CrtMode::Off,
        };
        let inv = ScreenFilterState {
            invert: true,
            dim: false,
            crt: CrtMode::Off,
        };
        let crt = ScreenFilterState {
            invert: false,
            dim: false,
            crt: CrtMode::Flat,
        };
        assert!(!needs_postprocess(RenderTarget::Output, 1.0, &off));
        assert!(needs_postprocess(RenderTarget::Output, 1.0, &inv));
        assert!(needs_postprocess(RenderTarget::Output, 3.0, &off));
        assert!(needs_postprocess(RenderTarget::Output, 3.0, &inv));
        assert!(!needs_postprocess(RenderTarget::Output, f64::NAN, &off));
        assert!(needs_postprocess(RenderTarget::Output, 1.0, &crt));
        for t in [RenderTarget::Screencast, RenderTarget::ScreenCapture] {
            assert!(!needs_postprocess(t, 3.0, &inv));
            // Captures never get the CRT either.
            assert!(!needs_postprocess(t, 1.0, &crt));
        }
    }

    #[test]
    fn crt_mode_survives_reload_unless_config_changes_it() {
        let cfg = ScreenFilter::default();
        let mut state = ScreenFilterState::from_config(&cfg);
        assert_eq!(state.crt, CrtMode::Off);
        assert!(!state.is_active());

        // Toggled on at runtime: an unrelated reload keeps it.
        state.crt = CrtMode::Curved;
        assert!(state.is_active());
        let mut new = cfg.clone();
        new.dim_brightness = 0.5;
        state.on_config_reload(&cfg, &new);
        assert_eq!(state.crt, CrtMode::Curved);

        // A reload that changes `crt { mode }` applies it.
        let mut flat = new.clone();
        flat.crt.mode = CrtMode::Flat;
        state.on_config_reload(&new, &flat);
        assert_eq!(state.crt, CrtMode::Flat);

        // Starting with a mode in the config starts in that mode.
        assert_eq!(ScreenFilterState::from_config(&flat).crt, CrtMode::Flat);
    }
}
