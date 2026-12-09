use niri_config::binds::Action;
use niri_config::{CrtMode, ScreenFilter};

use super::*;
use crate::screen_filter::ScreenFilterState;

#[test]
fn invert_and_dim_actions_toggle_state() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state().do_action(Action::ToggleInvert, false);
    assert!(f.niri().screen_filter.invert);
    f.niri_state().do_action(Action::ScreenDimOn, false);
    f.niri_state().do_action(Action::ScreenDimOn, false); // idempotent
    assert!(f.niri().screen_filter.dim);
    f.niri_state().do_action(Action::ToggleScreenDim, false);
    assert!(!f.niri().screen_filter.dim);
    f.niri_state().do_action(Action::ScreenDimOff, false);
    assert!(!f.niri().screen_filter.dim);
}

#[test]
fn reload_keeps_runtime_invert_unless_config_changes_it() {
    let mut s = ScreenFilterState {
        invert: true,
        dim: false,
        crt: CrtMode::Off,
    };
    let off = ScreenFilter::default();
    s.on_config_reload(&off, &off);
    assert!(s.invert);
    let on = ScreenFilter {
        invert: true,
        ..off.clone()
    };
    s.invert = false;
    s.on_config_reload(&off, &on);
    assert!(s.invert);
}

#[test]
fn brightness_is_one_unless_dimmed() {
    let cfg = ScreenFilter::default();
    let inverted = ScreenFilterState {
        invert: true,
        dim: false,
        crt: CrtMode::Off,
    };
    assert_eq!(inverted.brightness(&cfg), 1.0);
    let dimmed = ScreenFilterState {
        invert: false,
        dim: true,
        crt: CrtMode::Off,
    };
    assert_eq!(dimmed.brightness(&cfg), 0.35);
}

#[test]
fn crt_actions_cycle_and_set_mode() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Flat);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Curved);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Curved), false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Curved);
    f.niri_state().do_action(Action::CrtOff, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
}

/// Draws the output for display with the software GL renderer and returns one column of
/// pixels down the middle of the screen as RGBA.
fn render_middle_column(f: &mut Fixture) -> Vec<[u8; 4]> {
    render_column(f, false)
}

/// Like `render_middle_column()`, or the way a screenshot renders when `capture` is set.
fn render_column(f: &mut Fixture, capture: bool) -> Vec<[u8; 4]> {
    use smithay::backend::allocator::Fourcc;
    use smithay::utils::{Scale, Transform};

    use crate::render_helpers::{render_to_vec, RenderCtx, RenderTarget};

    let output = f.niri_output(1);
    let state = f.niri_state();
    let niri = &state.niri;
    let size = output.current_mode().unwrap().size;
    state
        .backend
        .headless()
        .with_primary_renderer(|renderer| {
            let ctx = RenderCtx {
                renderer,
                target: if capture {
                    RenderTarget::ScreenCapture
                } else {
                    RenderTarget::Output
                },
                xray: None,
                display_aids: !capture,
            };
            let elements = if capture {
                niri.render_to_vec(ctx, &output, false)
            } else {
                niri.render_for_display_to_vec(ctx, &output, false)
            };
            assert!(!elements.is_empty());
            let pixels = render_to_vec(
                renderer,
                size,
                Scale::from(1.),
                Transform::Normal,
                Fourcc::Abgr8888,
                elements.iter().rev(),
            )
            .unwrap();
            let x = size.w as usize / 2;
            (0..size.h as usize)
                .map(|y| {
                    let i = (y * size.w as usize + x) * 4;
                    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
                })
                .collect()
        })
        .unwrap()
}

#[test]
fn crt_shader_compiles_and_draws_scanlines() {
    // Nothing on screen but the background.
    let mut config = niri_config::Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, (320, 240));

    let plain = render_middle_column(&mut f);
    // Without the CRT a flat background is the same on every row.
    let mid = plain.len() / 2;
    assert!(plain[mid - 6..mid + 6].windows(2).all(|w| w[0] == w[1]));
    assert_ne!(
        plain[mid],
        [0, 0, 0, 255],
        "test needs a background that isn't black"
    );

    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Flat), false);
    let crt = f
        .niri_state()
        .backend
        .headless()
        .with_primary_renderer(|r| {
            crate::render_helpers::shaders::Shaders::get(r)
                .crt
                .is_some()
        })
        .unwrap();
    assert!(crt, "the built-in CRT shader failed to compile");

    let flat = render_middle_column(&mut f);
    // Scanlines: rows near the middle now vary, repeating every `scanline-spacing` (3) px.
    let near = |a: [u8; 4], b: [u8; 4]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 1);
    let rows = &flat[mid - 6..mid + 6];
    assert!(rows.windows(2).any(|w| !near(w[0], w[1])), "{rows:?}");
    assert!(rows.windows(4).all(|w| near(w[0], w[3])), "{rows:?}");

    // Curved: the corners are outside the glass and go black.
    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Curved), false);
    let curved = render_middle_column(&mut f);
    assert_eq!(curved[0], [0, 0, 0, 255]);
    assert_eq!(*curved.last().unwrap(), [0, 0, 0, 255]);

    // Off again: back to the plain image.
    f.niri_state().do_action(Action::CrtOff, false);
    assert_eq!(render_middle_column(&mut f), plain);
}

/// Sets the CRT `custom-shader` setting and loads it, as a config reload would.
fn set_custom_crt(f: &mut Fixture, setting: Option<&str>) {
    let state = f.niri_state();
    state
        .niri
        .config
        .borrow_mut()
        .screen_filter
        .crt
        .custom_shader = setting.map(String::from);
    let niri = &mut state.niri;
    state
        .backend
        .headless()
        .with_primary_renderer(|renderer| niri.load_custom_crt(renderer))
        .unwrap();
}

#[test]
fn custom_crt_shader_is_used_and_a_broken_one_falls_back() {
    let mut config = niri_config::Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, (320, 240));
    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Flat), false);
    // Only the middle of the screen is compared: the error notification slides in at the top.
    let middle = |col: Vec<[u8; 4]>| col[60..180].to_vec();
    let builtin = middle(render_middle_column(&mut f));
    let mid = 60;

    // A custom look that keeps only green, through newt_sample.
    set_custom_crt(
        &mut f,
        Some(
            "vec4 newt_crt(vec2 screen_uv, vec2 screen_px) {\n\
                 vec4 c = newt_sample(screen_uv);\n\
                 return vec4(0.0, c.g, 0.0, c.a);\n\
             }",
        ),
    );
    let green = middle(render_middle_column(&mut f));
    assert_eq!(green[mid][0], 0);
    assert_eq!(green[mid][2], 0);
    assert!(green[mid][1] > 0);
    assert!(!f.niri().config_error_notification.is_shown());

    // A broken one keeps the built-in look and tells the user.
    set_custom_crt(
        &mut f,
        Some("vec4 newt_crt(vec2 a, vec2 b) { syntax error }"),
    );
    assert_eq!(middle(render_middle_column(&mut f)), builtin);
    assert!(f.niri().config_error_notification.is_shown());

    // So does a file that isn't there.
    set_custom_crt(&mut f, Some("/nonexistent/crt.glsl"));
    assert_eq!(middle(render_middle_column(&mut f)), builtin);

    // Clearing the setting goes back to the built-in look.
    set_custom_crt(&mut f, None);
    assert_eq!(middle(render_middle_column(&mut f)), builtin);
}

/// The example shaders in docs/newt compile with the real shader preludes.
#[test]
fn black_ice_example_shaders_compile() {
    use crate::render_helpers::shaders::{
        compile_crt_program, compile_open_program, crt_source_with_body,
    };

    let mut f = Fixture::new();
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.niri_state()
        .backend
        .headless()
        .with_primary_renderer(|renderer| {
            let crt = include_str!("../../docs/newt/black-ice-crt.glsl");
            compile_crt_program(renderer, &crt_source_with_body(crt)).unwrap();

            let open = include_str!("../../docs/newt/black-ice-open.glsl");
            compile_open_program(renderer, open).unwrap();
        })
        .unwrap();
}

#[test]
fn crt_stays_on_screen_pixels_under_zoom_and_off_captures() {
    use niri_config::FloatOrInt;

    let mut config = niri_config::Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, (320, 240));
    let plain = render_middle_column(&mut f);

    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Flat), false);
    let at_1x = render_middle_column(&mut f);

    // At 3x the flat background is still flat, so a CRT drawn in screen pixels looks the same:
    // same scanline spacing, same vignette. One scaled with the zoom would not.
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(3.0)), false);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    assert_eq!(f.niri().output_state[&o].zoom.current(), 3.0);
    let at_3x = render_middle_column(&mut f);
    assert_eq!(at_3x, at_1x);

    // A screenshot taken with the CRT on (and zoomed) has neither.
    assert_eq!(render_column(&mut f, true), plain);
}
