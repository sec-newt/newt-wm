use crate::crt::{Crt, CrtPart};
use crate::utils::MergeWith;
use crate::FloatOrInt;

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenFilter {
    pub invert: bool,
    pub dim_brightness: f64,
    pub crt: Crt,
}

impl Default for ScreenFilter {
    fn default() -> Self {
        Self {
            invert: false,
            dim_brightness: 0.35,
            crt: Crt::default(),
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct ScreenFilterPart {
    #[knuffel(child)]
    pub invert: bool,
    #[knuffel(child, unwrap(argument))]
    pub dim_brightness: Option<FloatOrInt<0, 1>>,
    #[knuffel(child)]
    pub crt: Option<CrtPart>,
}

impl MergeWith<ScreenFilterPart> for ScreenFilter {
    fn merge_with(&mut self, part: &ScreenFilterPart) {
        self.invert |= part.invert;
        merge!((self, part), dim_brightness, crt);
    }
}
