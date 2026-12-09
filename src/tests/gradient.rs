//! Gradient rendering through the border shader, with the software GL renderer.

use std::str::FromStr;

use client::ClientId;
use niri_config::{Color, CornerRadius, GradientInterpolation, GradientVia};
use smithay::backend::allocator::Fourcc;
use smithay::utils::{Rectangle, Scale, Size, Transform};
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::render_to_vec;

const W: i32 = 120;

/// Renders a left-to-right gradient strip and returns its middle row as RGBA.
fn render_strip(from: &str, via: &str, to: &str) -> Vec<[u8; 4]> {
    let mut f = Fixture::new();
    f.niri_state().backend.headless().add_renderer().unwrap();

    let size = Size::from((W as f64, 4.));
    let rect = Rectangle::from_size(size);
    let elem = BorderRenderElement::new(
        size,
        rect,
        GradientInterpolation::default(),
        Color::from_str(from).unwrap(),
        Color::from_str(to).unwrap(),
        GradientVia::from_str(via).unwrap(),
        // Radians, 0 = left to right (CSS angle=90).
        0.,
        rect,
        0.,
        CornerRadius::default(),
        1.,
        1.,
    );

    f.niri_state()
        .backend
        .headless()
        .with_primary_renderer(|renderer| {
            let pixels = render_to_vec(
                renderer,
                Size::from((W, 4)),
                Scale::from(1.),
                Transform::Normal,
                Fourcc::Abgr8888,
                std::iter::once(elem),
            )
            .unwrap();
            let row = 2 * W as usize * 4;
            pixels[row..row + W as usize * 4]
                .chunks(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect()
        })
        .unwrap()
}

fn close(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    (0..4).all(|i| a[i].abs_diff(b[i]) <= tolerance)
}

#[test]
fn via_stops_are_hit_in_order() {
    let row = render_strip("#ff0000", "#00ff00", "#0000ff");
    assert!(close(row[0], [255, 0, 0, 255], 8), "{:?}", row[0]);
    assert!(
        close(row[W as usize / 2], [0, 255, 0, 255], 8),
        "{:?}",
        row[W as usize / 2]
    );
    assert!(close(row[W as usize - 1], [0, 0, 255, 255], 8));

    // Three stops split the strip into quarters.
    let row = render_strip("#000000", "#ff0000 #00ff00 #0000ff", "#ffffff");
    for (x, want) in [
        (W / 4, [255, 0, 0, 255]),
        (W / 2, [0, 255, 0, 255]),
        (3 * W / 4, [0, 0, 255, 255]),
    ] {
        let got = row[x as usize];
        assert!(close(got, want, 8), "x={x}: {got:?} != {want:?}");
    }
}

#[test]
fn a_via_on_the_straight_line_changes_nothing() {
    // The sRGB midpoint of red and blue as a via stop gives the plain two-stop gradient, so the
    // segment maths lines up with the original path.
    let plain = render_strip("#ff0000", "", "#0000ff");
    let with_mid = render_strip("#ff0000", "#800080", "#0000ff");
    for (x, (a, b)) in plain.iter().zip(&with_mid).enumerate() {
        assert!(close(*a, *b, 2), "x={x}: {a:?} vs {b:?}");
    }
}

/// Opens one window with a focus ring gradient that spins every `spin` seconds.
fn set_up_spinning(spin: f64) -> (Fixture, ClientId, WlSurface) {
    let mut config = niri_config::Config::default();
    config.layout.focus_ring.off = false;
    let mut gradient = niri_config::Gradient::from(Color::from_str("#39ff5a").unwrap());
    gradient.to = Color::from_str("#ff2bd6").unwrap();
    gradient.spin = niri_config::FloatOrInt(spin);
    config.layout.focus_ring.active_gradient = Some(gradient);

    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(200, 200);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    (f, id, surface)
}

/// Whether the output wants another frame once every regular animation has finished.
fn keeps_redrawing(f: &mut Fixture) -> bool {
    f.niri_complete_animations();
    let output = f.niri_output(1);
    let niri = f.niri();
    niri.layout.update_render_elements(Some(&output));
    niri.layout.are_animations_ongoing(Some(&output))
}

#[test]
fn spinning_gradient_keeps_redrawing_only_while_it_matters() {
    // No spin: the output goes idle.
    let (mut f, _, _) = set_up_spinning(0.);
    assert!(!keeps_redrawing(&mut f));

    // Spin: it keeps asking for frames.
    let (mut f, id, surface) = set_up_spinning(4.);
    assert!(keeps_redrawing(&mut f));

    // Animations off: still, and idle.
    let output = f.niri_output(1);
    f.niri().clock.set_complete_instantly(true);
    f.niri().layout.update_render_elements(Some(&output));
    assert!(!f.niri().layout.are_animations_ongoing(Some(&output)));
    f.niri().clock.set_complete_instantly(false);
    assert!(keeps_redrawing(&mut f));

    // On a workspace that isn't shown: idle.
    f.niri().layout.switch_workspace_down();
    assert!(!keeps_redrawing(&mut f));
    f.niri().layout.switch_workspace_up();
    assert!(keeps_redrawing(&mut f));

    // Window closed: idle.
    f.client(id).window(&surface).destroy_toplevel();
    f.double_roundtrip(id);
    assert!(!keeps_redrawing(&mut f));
}

#[test]
fn spin_turns_the_angle_with_time() {
    use std::time::Duration;

    let mut g = niri_config::Gradient::from(Color::default());
    g.angle = 90;
    assert_eq!(g.angle_at(Duration::from_secs(3)), 90.);

    g.spin = niri_config::FloatOrInt(4.);
    assert_eq!(g.angle_at(Duration::ZERO), 90.);
    assert_eq!(g.angle_at(Duration::from_secs(1)), 180.);
    assert_eq!(g.angle_at(Duration::from_secs(2)), 270.);
    // Whole turns wrap around.
    assert_eq!(g.angle_at(Duration::from_secs(5)), 180.);
}
