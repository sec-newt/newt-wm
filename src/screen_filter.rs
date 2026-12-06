use niri_config::ScreenFilter;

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
