//! The pointer trail: recording, the toggle, and drawing through its shader with the software GL
//! renderer.

use std::time::Duration;

use niri_config::binds::Action;
use niri_config::{PointerTrail as TrailConfig, PointerTrailStyle};
use smithay::backend::allocator::Fourcc;
use smithay::utils::{Point, Scale, Size, Transform};

use super::*;
use crate::render_helpers::render_to_vec;
use crate::ui::pointer_trail::PointerTrail;

fn move_pointer(f: &mut Fixture, x: f64, y: f64) {
    let niri = f.niri();
    niri.tablet_cursor_location = Some(Point::from((x, y)));
    niri.advance_animations();
}

#[test]
fn moving_the_pointer_leaves_a_trail_that_toggles_off() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    move_pointer(&mut f, 100., 100.);
    move_pointer(&mut f, 200., 120.);
    assert!(f.niri().pointer_trail.are_animations_ongoing());

    f.niri_state().do_action(Action::TogglePointerTrail, false);
    assert!(!f.niri().pointer_trail.are_animations_ongoing());
    move_pointer(&mut f, 300., 140.);
    move_pointer(&mut f, 400., 160.);
    assert!(!f.niri().pointer_trail.are_animations_ongoing());

    f.niri_state().do_action(Action::TogglePointerTrail, false);
    move_pointer(&mut f, 500., 180.);
    move_pointer(&mut f, 600., 200.);
    assert!(f.niri().pointer_trail.are_animations_ongoing());
}

#[test]
fn trail_ends_with_the_animations() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    move_pointer(&mut f, 100., 100.);
    move_pointer(&mut f, 200., 120.);
    f.niri_complete_animations();
    assert!(!f.niri().pointer_trail.are_animations_ongoing());
}

#[test]
fn config_off_records_nothing() {
    let mut config = niri_config::Config::default();
    config.pointer_trail.off = true;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    move_pointer(&mut f, 100., 100.);
    move_pointer(&mut f, 200., 120.);
    assert!(!f.niri().pointer_trail.are_animations_ongoing());
}

#[test]
fn animations_off_records_nothing() {
    let mut config = niri_config::Config::default();
    config.animations.off = true;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    move_pointer(&mut f, 100., 100.);
    move_pointer(&mut f, 200., 120.);
    assert!(!f.niri().pointer_trail.are_animations_ongoing());
}

const W: i32 = 200;
const H: i32 = 60;

/// Draws a trail from (20, 30) to the pointer at (180, 30), recorded over 160 ms, and returns
/// the row at y = 30 as RGBA.
fn render_trail(style: PointerTrailStyle) -> Vec<[u8; 4]> {
    let config = TrailConfig {
        style,
        ..TrailConfig::default()
    };
    let samples: Vec<_> = (0..=16u64)
        .map(|i| (20. + i as f64 * 10., i * 10))
        .collect();
    render_samples(&config, &samples, 160)
}

/// Draws a trail through `samples` (x at y = 30, and the time in ms) seen at `now_ms`, with the
/// pointer at the last sample, and returns the row at y = 30 as RGBA.
fn render_samples(config: &TrailConfig, samples: &[(f64, u64)], now_ms: u64) -> Vec<[u8; 4]> {
    let mut f = Fixture::new();
    f.niri_state().backend.headless().add_renderer().unwrap();

    let mut trail = PointerTrail::new();
    for &(x, at) in samples {
        trail.sample(Point::from((x, 30.)), Duration::from_millis(at), config);
    }
    let pointer = Point::from((samples.last().unwrap().0, 30.));
    let now = Duration::from_millis(now_ms);

    f.niri_state()
        .backend
        .headless()
        .with_primary_renderer(|renderer| {
            let Some(elem) = trail.render(
                renderer,
                pointer,
                Point::from((0., 0.)),
                Size::from((W as f64, H as f64)),
                now,
                1.,
                config,
            ) else {
                return vec![[0; 4]; W as usize];
            };
            let pixels = render_to_vec(
                renderer,
                Size::from((W, H)),
                Scale::from(1.),
                Transform::Normal,
                Fourcc::Abgr8888,
                std::iter::once(elem),
            )
            .unwrap();
            let row = 30 * W as usize * 4;
            pixels[row..row + W as usize * 4]
                .chunks(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect()
        })
        .unwrap()
}

#[test]
fn doubling_back_keeps_the_new_stroke_bright() {
    let config = TrailConfig {
        style: PointerTrailStyle::Ribbon,
        ..TrailConfig::default()
    };
    // Right to 180, then back over the same line to 100, much later.
    let row = render_samples(&config, &[(20., 0), (180., 100), (100., 400)], 400);
    // At x = 140 the old stroke has 35% of its life left and the new one 70%: the new one
    // must win (about 178 alpha, not 89).
    assert!(row[140][3] > 150, "{:?}", row[140]);
}

#[test]
fn transparent_colors_draw_nothing() {
    let clear = niri_config::Color::from_rgba8_unpremul(0, 240, 255, 0);
    let config = TrailConfig {
        color: clear,
        tail_color: clear,
        ..TrailConfig::default()
    };
    let row = render_samples(&config, &[(20., 0), (180., 100)], 100);
    assert!(row.iter().all(|p| p[3] == 0), "{:?}", row[170]);
}

#[test]
fn comet_runs_cyan_at_the_pointer_into_magenta() {
    let row = render_trail(PointerTrailStyle::Comet);
    // Near the pointer: bright, mostly cyan (low red, high blue).
    let head = row[175];
    assert!(head[3] > 200, "head {head:?}");
    assert!(
        head[2] > 200 && head[0] < 80,
        "head should be cyan: {head:?}"
    );
    // Halfway: fainter, and redder than the head.
    let mid = row[100];
    assert!(mid[3] < head[3] && mid[3] > 40, "mid {mid:?}");
    assert!(
        mid[0] > head[0],
        "mid should be pinker: {mid:?} vs {head:?}"
    );
    // Well past the end of the trail: at most a trace of glow.
    assert!(row[2][3] <= 2, "{:?}", row[2]);
}

#[test]
fn every_style_draws() {
    for style in [
        PointerTrailStyle::Comet,
        PointerTrailStyle::Ribbon,
        PointerTrailStyle::LightCycle,
    ] {
        let row = render_trail(style);
        assert!(row[170][3] > 150, "{style:?}: {:?}", row[170]);
    }
}
