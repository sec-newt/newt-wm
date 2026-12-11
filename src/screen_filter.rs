use std::path::Path;

use niri_config::{Crt, CrtMode, ScreenFilter};
use smithay::backend::renderer::gles::Uniform;
use smithay::utils::{Physical, Size};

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

/// The GLSL of a CRT `custom-shader` setting.
///
/// The setting is either the source itself (anything mentioning `newt_crt`) or a path to a file,
/// absolute or starting with `~`.
pub fn load_crt_body(setting: &str) -> Result<String, String> {
    if setting.contains("newt_crt") {
        return Ok(setting.to_owned());
    }

    let path = Path::new(setting.trim());
    let path = match crate::utils::expand_home(path) {
        Ok(Some(expanded)) => expanded,
        Ok(None) => path.to_owned(),
        Err(err) => return Err(format!("{err:#}")),
    };
    if !path.is_absolute() {
        return Err(format!(
            "custom-shader path {path:?} must be absolute or start with ~"
        ));
    }
    std::fs::read_to_string(&path).map_err(|err| format!("can't read {path:?}: {err}"))
}

/// Everything that decides how the filter draws the offscreen texture.
///
/// When it changes, the whole output is redrawn, since the contents didn't change but how they
/// look did.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterKey {
    pub invert: bool,
    pub brightness: f32,
    pub crt: CrtMode,
    /// CRT settings, only while the CRT is on, so editing them with it off redraws nothing.
    pub crt_settings: Option<Crt>,
    /// Framebuffer size, which the CRT pattern is laid out on.
    pub screen_px: Size<i32, Physical>,
}

impl FilterKey {
    pub fn new(
        filter: &ScreenFilterState,
        cfg: &ScreenFilter,
        screen_px: Size<i32, Physical>,
    ) -> Self {
        let crt_on = filter.crt != CrtMode::Off;
        Self {
            invert: filter.invert,
            brightness: filter.brightness(cfg),
            crt: filter.crt,
            crt_settings: crt_on.then(|| cfg.crt.clone()),
            screen_px: if crt_on { screen_px } else { Size::default() },
        }
    }
}

/// Uniforms for the plain screen filter (`screen_filter.frag`).
pub fn filter_uniforms(key: &FilterKey) -> Vec<Uniform<'static>> {
    vec![
        Uniform::new("invert", if key.invert { 1.0_f32 } else { 0.0 }),
        Uniform::new("brightness", key.brightness),
    ]
}

/// Uniforms for the CRT shader (`crt.frag`): the filter's plus the CRT settings.
///
/// The flat mode is the curved one with no curvature.
pub fn crt_uniforms(key: &FilterKey, crt: &Crt) -> Vec<Uniform<'static>> {
    let curve = if key.crt == CrtMode::Curved {
        crt.curve as f32
    } else {
        0.0
    };
    let mut uniforms = filter_uniforms(key);
    uniforms.extend([
        Uniform::new(
            "screen_px",
            (key.screen_px.w.max(1) as f32, key.screen_px.h.max(1) as f32),
        ),
        Uniform::new("curve", curve),
        Uniform::new("scanlines", crt.scanlines as f32),
        Uniform::new("scan_px", crt.scanline_spacing.max(1.) as f32),
        Uniform::new("mask", crt.mask as f32),
        Uniform::new("chroma", crt.chroma as f32),
        Uniform::new("glow", crt.glow as f32),
        Uniform::new("glow_px", crt.glow_radius as f32),
        Uniform::new("vignette", crt.vignette as f32),
        Uniform::new("crt_tint", (crt.tint.r, crt.tint.g, crt.tint.b)),
    ]);
    uniforms
}

#[cfg(test)]
mod tests {
    use smithay::backend::renderer::gles::UniformValue;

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

    #[test]
    fn filter_key_ignores_crt_settings_while_crt_is_off() {
        let size = Size::from((1920, 1080));
        let mut cfg = ScreenFilter::default();
        let mut state = ScreenFilterState::from_config(&cfg);
        let off = FilterKey::new(&state, &cfg, size);

        // Editing CRT settings with the CRT off doesn't redraw.
        cfg.crt.scanlines = 0.5;
        assert_eq!(FilterKey::new(&state, &cfg, Size::from((800, 600))), off);

        // Turning it on does, and so does any setting while it's on.
        state.crt = CrtMode::Flat;
        let flat = FilterKey::new(&state, &cfg, size);
        assert_ne!(flat, off);
        cfg.crt.glow = 0.9;
        assert_ne!(FilterKey::new(&state, &cfg, size), flat);

        // So does the mode alone and the screen size.
        let mut curved_state = state;
        curved_state.crt = CrtMode::Curved;
        assert_ne!(
            FilterKey::new(&curved_state, &cfg, size),
            FilterKey::new(&state, &cfg, size)
        );
        assert_ne!(
            FilterKey::new(&state, &cfg, Size::from((800, 600))),
            FilterKey::new(&state, &cfg, size)
        );
    }

    #[test]
    fn crt_uniforms_flatten_the_flat_mode() {
        let cfg = ScreenFilter::default();
        let size = Size::from((1920, 1080));
        let curve_of = |mode| {
            let state = ScreenFilterState {
                invert: false,
                dim: false,
                crt: mode,
            };
            let key = FilterKey::new(&state, &cfg, size);
            let uniforms = crt_uniforms(&key, &cfg.crt);
            let u = uniforms.iter().find(|u| u.name == "curve").unwrap();
            format!("{:?}", u.value)
        };
        assert_eq!(
            curve_of(CrtMode::Flat),
            format!("{:?}", UniformValue::_1f(0.0))
        );
        assert_eq!(
            curve_of(CrtMode::Curved),
            format!("{:?}", UniformValue::_1f(cfg.crt.curve as f32))
        );
    }

    #[test]
    fn crt_body_is_inline_source_or_a_file() {
        let inline = "vec4 newt_crt(vec2 uv, vec2 px) { return newt_sample(uv); }";
        assert_eq!(load_crt_body(inline).unwrap(), inline);

        let dir = std::env::temp_dir().join(format!("newt-crt-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("look.glsl");
        std::fs::write(&file, "// from a file").unwrap();
        assert_eq!(
            load_crt_body(file.to_str().unwrap()).unwrap(),
            "// from a file"
        );
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(load_crt_body("shaders/look.glsl")
            .unwrap_err()
            .contains("must be absolute"));
        assert!(load_crt_body("/nonexistent/look.glsl")
            .unwrap_err()
            .contains("can't read"));
    }

    #[test]
    fn custom_crt_body_replaces_only_the_look() {
        use crate::render_helpers::shaders::crt_source_with_body;

        let src = crt_source_with_body("vec4 newt_crt(vec2 a, vec2 b) { return vec4(1.0); }");
        // The user's look is in, the built-in one is out.
        assert!(src.contains("return vec4(1.0);"));
        assert!(!src.contains("Phosphor glow"));
        // The prelude and the accessibility epilogue stay.
        assert!(src.contains("vec4 newt_sample(vec2 screen_uv)"));
        assert!(src.contains("color.rgb = color.rgb * brightness;"));
        assert!(src.contains("vec3(color.a) - color.rgb"));
    }
}
