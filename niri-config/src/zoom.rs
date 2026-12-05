#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub step: f64,
    pub max: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            step: 1.0,
            max: 10.0,
        }
    }
}
