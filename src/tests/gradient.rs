//! Gradient rendering through the border shader, with the software GL renderer.

use std::str::FromStr;

use niri_config::{Color, CornerRadius, GradientInterpolation, GradientVia};
use smithay::backend::allocator::Fourcc;
use smithay::utils::{Rectangle, Scale, Size, Transform};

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
