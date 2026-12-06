use niri_config::ScreenFilter;

use crate::render_helpers::RenderTarget;
use crate::zoom::MIN_ZOOM;

/// Runtime state of the whole-screen color filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenFilterState {
    pub invert: bool,
    pub dim: bool,
}

impl ScreenFilterState {
    /// Initial state from the config; dim is always off at start.
    pub fn from_config(cfg: &ScreenFilter) -> Self {
        Self {
            invert: cfg.invert,
            dim: false,
        }
    }

    pub fn is_active(&self) -> bool {
        self.invert || self.dim
    }

    pub fn brightness(&self, cfg: &ScreenFilter) -> f32 {
        if self.dim {
            cfg.dim_brightness as f32
        } else {
            1.0
        }
    }

    /// Keeps the runtime invert state across a reload unless the config changed `invert`.
    pub fn on_config_reload(&mut self, old: &ScreenFilter, new: &ScreenFilter) {
        if old.invert != new.invert {
            self.invert = new.invert;
        }
    }
}

/// Runtime overrides of the visual aids, toggled by actions and kept across config reloads.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct VisualsOverride {
    /// Turns dim-inactive off regardless of the config.
    pub dim_inactive_disabled: bool,
    /// Turns focus-flash off regardless of the config.
    pub focus_flash_disabled: bool,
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
        };
        let inv = ScreenFilterState {
            invert: true,
            dim: false,
        };
        assert!(!needs_postprocess(RenderTarget::Output, 1.0, &off));
        assert!(needs_postprocess(RenderTarget::Output, 1.0, &inv));
        assert!(needs_postprocess(RenderTarget::Output, 3.0, &off));
        assert!(needs_postprocess(RenderTarget::Output, 3.0, &inv));
        assert!(!needs_postprocess(RenderTarget::Output, f64::NAN, &off));
        for t in [RenderTarget::Screencast, RenderTarget::ScreenCapture] {
            assert!(!needs_postprocess(t, 3.0, &inv));
        }
    }
}
