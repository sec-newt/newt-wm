//! Built-in screen magnifier: zoom math and per-output state.

use std::borrow::Cow;

use niri_config::Zoom;
use smithay::backend::renderer::element::RenderElementStates;
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::animation::{Animation, Clock};
use crate::render_helpers::offscreen::OffscreenData;

/// Lowest zoom level; 1.0 means no zoom.
pub const MIN_ZOOM: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomStep {
    In,
    Out,
}

/// Applies one additive zoom step, clamped to `[MIN_ZOOM, cfg.max]`.
pub fn stepped_zoom(current: f64, step: ZoomStep, cfg: &Zoom) -> f64 {
    let delta = match step {
        ZoomStep::In => cfg.step,
        ZoomStep::Out => -cfg.step,
    };
    clamp_zoom(current + delta, cfg)
}

pub fn clamp_zoom(level: f64, cfg: &Zoom) -> f64 {
    if level.is_nan() {
        return MIN_ZOOM;
    }
    level.clamp(MIN_ZOOM, cfg.max.max(MIN_ZOOM))
}

/// Maps an output-local point to where it appears on screen when zooming around `focal`.
pub fn map_to_screen(
    p: Point<f64, Logical>,
    focal: Point<f64, Logical>,
    zoom: f64,
) -> Point<f64, Logical> {
    focal + (p - focal).upscale(zoom)
}

/// Zoom level and focal point that make `rect` (output-local) fill the width of an output of
/// `size`, as far as the configured maximum allows.
///
/// Along each axis the rect is centered on screen when it fits there, else its start edge is
/// put at the screen edge, so the top of a tall window stays in view.
pub fn fit_rect(
    rect: Rectangle<f64, Logical>,
    size: Size<f64, Logical>,
    cfg: &Zoom,
) -> (f64, Point<f64, Logical>) {
    let center = Point::from((rect.loc.x + rect.size.w / 2., rect.loc.y + rect.size.h / 2.));
    let level = if rect.size.w > 0. {
        clamp_zoom(size.w / rect.size.w, cfg)
    } else {
        MIN_ZOOM
    };
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(level > MIN_ZOOM) {
        return (MIN_ZOOM, clamp_focal(center, size));
    }
    let focal = Point::from((
        fit_axis(rect.loc.x, rect.size.w, size.w, level),
        fit_axis(rect.loc.y, rect.size.h, size.h, level),
    ));
    (level, clamp_focal(focal, size))
}

/// Focal coordinate that puts the span `[start, start + len]` on screen at `zoom`.
fn fit_axis(start: f64, len: f64, extent: f64, zoom: f64) -> f64 {
    if len * zoom <= extent {
        // Solves map_to_screen(center) == extent / 2.
        let center = start + len / 2.;
        (center * zoom - extent / 2.) / (zoom - 1.)
    } else {
        // Solves map_to_screen(start) == 0.
        start * zoom / (zoom - 1.)
    }
}

/// How close, in screen pixels, a followed rect may come to the screen edge before the view pans.
pub const FOLLOW_MARGIN: f64 = 64.;

/// Focal point that brings `rect` into view at `zoom` with the least panning.
///
/// The view stays put while the rect is in view with [`FOLLOW_MARGIN`] to spare; otherwise it
/// pans just far enough. Used to keep a text caret in view while typing.
pub fn follow_rect(
    rect: Rectangle<f64, Logical>,
    focal: Point<f64, Logical>,
    zoom: f64,
    size: Size<f64, Logical>,
) -> Point<f64, Logical> {
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(zoom > MIN_ZOOM) {
        return focal;
    }
    let focal = clamp_focal(focal, size);
    let focal = Point::from((
        follow_axis(rect.loc.x, rect.size.w, focal.x, zoom, size.w),
        follow_axis(rect.loc.y, rect.size.h, focal.y, zoom, size.h),
    ));
    clamp_focal(focal, size)
}

/// Focal coordinate that brings `[start, start + len]` into view along one axis.
fn follow_axis(start: f64, len: f64, focal: f64, zoom: f64, extent: f64) -> f64 {
    // The output-local span on screen: map_from_screen of 0 and of extent.
    let view_start = focal - focal / zoom;
    let view_len = extent / zoom;
    // A margin in output-local units, shrunk so a big rect still fits between the margins.
    let margin = (FOLLOW_MARGIN / zoom).min(((view_len - len) / 2.).max(0.));

    let new_start = if len + 2. * margin > view_len || start - margin < view_start {
        start - margin
    } else if start + len + margin > view_start + view_len {
        start + len + margin - view_len
    } else {
        return focal;
    };
    // Solves map_from_screen(0) == new_start.
    new_start * zoom / (zoom - 1.)
}

/// Maps an on-screen point back to the output-local point drawn there when zooming around
/// `focal`; the inverse of [`map_to_screen`].
pub fn map_from_screen(
    p: Point<f64, Logical>,
    focal: Point<f64, Logical>,
    zoom: f64,
) -> Point<f64, Logical> {
    focal + (p - focal).downscale(zoom)
}

/// Keeps a focal point inside an output of the given size.
///
/// The focal point is only refreshed when the pointer moves, so after an output resize it can
/// lie outside the output, which would magnify empty space into view.
pub fn clamp_focal(focal: Point<f64, Logical>, size: Size<f64, Logical>) -> Point<f64, Logical> {
    Point::from((
        focal.x.clamp(0., size.w.max(0.)),
        focal.y.clamp(0., size.h.max(0.)),
    ))
}

/// Merges the states of elements drawn inside the zoom offscreen into the output's states.
///
/// Elements rendered into the offscreen don't appear in the output's own render states, so
/// without this their surfaces would look invisible and stop receiving frame callbacks. The
/// contents only count when the offscreen itself was presented on the output.
pub fn merge_offscreen_states<'a>(
    output_states: &'a RenderElementStates,
    data: Option<&OffscreenData>,
) -> Cow<'a, RenderElementStates> {
    let Some(data) = data else {
        return Cow::Borrowed(output_states);
    };
    if !output_states.element_was_presented(data.id.clone()) {
        return Cow::Borrowed(output_states);
    }

    let mut merged = output_states.clone();
    for (id, state) in &data.states.states {
        // Keep the output's own state for anything that was also drawn directly on it.
        merged.states.entry(id.clone()).or_insert(*state);
    }
    Cow::Owned(merged)
}

/// Per-output zoom state.
#[derive(Debug)]
pub struct OutputZoom {
    target: f64,
    /// Configured maximum level at the time of the last `set_target()`.
    max: f64,
    anim: Option<Animation>,
    focal: Point<f64, Logical>,
}

impl Default for OutputZoom {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputZoom {
    pub fn new() -> Self {
        Self {
            target: MIN_ZOOM,
            max: f64::INFINITY,
            anim: None,
            focal: Point::from((0., 0.)),
        }
    }

    /// Animated zoom level, or the target when idle.
    ///
    /// Kept within `[MIN_ZOOM, max]`, so an overshooting animation curve can't zoom past the
    /// configured bounds, while overshoot inside them is preserved.
    pub fn current(&self) -> f64 {
        let Some(anim) = &self.anim else {
            return self.target;
        };
        let value = anim.value();
        if value.is_nan() {
            return self.target;
        }
        value.clamp(MIN_ZOOM, self.max.max(MIN_ZOOM))
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    /// Animates towards `level`; `max` is the configured maximum the animation must stay under.
    pub fn set_target(&mut self, level: f64, max: f64, clock: Clock, anim: niri_config::Animation) {
        self.max = max;
        if level == self.target {
            return;
        }

        let from = self.current();
        self.target = level;
        self.anim = Some(Animation::new(clock, from, level, 0., anim));
        self.drop_finished_animation();
    }

    pub fn focal(&self) -> Point<f64, Logical> {
        self.focal
    }

    pub fn set_focal(&mut self, p: Point<f64, Logical>) {
        self.focal = p;
    }

    pub fn is_active(&self) -> bool {
        self.current() > MIN_ZOOM || self.are_animations_ongoing()
    }

    pub fn are_animations_ongoing(&self) -> bool {
        self.anim.as_ref().is_some_and(|a| !a.is_done())
    }

    /// Drops the zoom animation once it has finished.
    pub fn advance_animations(&mut self) {
        self.drop_finished_animation();
    }

    fn drop_finished_animation(&mut self) {
        if self.anim.as_ref().is_some_and(|a| a.is_done()) {
            self.anim = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use smithay::backend::renderer::element::{
        Id, RenderElementPresentationState, RenderElementState,
    };

    use super::*;

    #[test]
    fn zoom_in_is_additive_and_clamped_to_max() {
        let cfg = Zoom {
            step: 1.0,
            max: 3.0,
            ..Zoom::default()
        };
        assert_eq!(stepped_zoom(1.0, ZoomStep::In, &cfg), 2.0);
        assert_eq!(stepped_zoom(2.5, ZoomStep::In, &cfg), 3.0);
        assert_eq!(stepped_zoom(3.0, ZoomStep::In, &cfg), 3.0);
    }

    #[test]
    fn clamp_handles_non_finite_input() {
        let cfg = Zoom {
            step: 1.0,
            max: 10.0,
            ..Zoom::default()
        };
        assert_eq!(clamp_zoom(f64::NAN, &cfg), 1.0);
        assert_eq!(clamp_zoom(f64::INFINITY, &cfg), cfg.max);
        assert_eq!(clamp_zoom(f64::NEG_INFINITY, &cfg), 1.0);
    }

    #[test]
    fn zoom_out_stops_at_one() {
        let cfg = Zoom {
            step: 1.0,
            max: 10.0,
            ..Zoom::default()
        };
        assert_eq!(stepped_zoom(2.0, ZoomStep::Out, &cfg), 1.0);
        assert_eq!(stepped_zoom(1.5, ZoomStep::Out, &cfg), 1.0);
        assert_eq!(stepped_zoom(1.0, ZoomStep::Out, &cfg), 1.0);
    }

    #[test]
    fn point_under_cursor_does_not_move() {
        let focal = Point::from((640., 360.));
        assert_eq!(map_to_screen(focal, focal, 4.0), focal);
    }

    #[test]
    fn zoom_viewport_stays_inside_output() {
        // 1920x1080 output, 4x zoom, cursor at each corner: the screen corner nearest the
        // cursor must show content from inside the output, never from outside it.
        let (w, h) = (1920., 1080.);
        for focal in [(0., 0.), (w, 0.), (0., h), (w, h)].map(Point::from) {
            let tl = map_to_screen(Point::from((0., 0.)), focal, 4.0);
            let br = map_to_screen(Point::from((w, h)), focal, 4.0);
            assert!(
                tl.x <= 0. && tl.y <= 0.,
                "content gap at top-left for {focal:?}"
            );
            assert!(
                br.x >= w && br.y >= h,
                "content gap at bottom-right for {focal:?}"
            );
        }
    }

    #[test]
    fn animations_off_makes_zoom_instant() {
        use niri_config::animations::{Curve, EasingParams, Kind};

        let clock = Clock::with_time(Duration::ZERO);
        let mut z = OutputZoom::new();
        let anim = niri_config::Animation {
            off: true,
            kind: Kind::Easing(EasingParams {
                duration_ms: 300,
                curve: Curve::Linear,
            }),
        };
        z.set_target(3.0, 10.0, clock, anim);
        assert_eq!(z.current(), 3.0);
        assert!(!z.are_animations_ongoing());
    }

    #[test]
    fn map_from_screen_inverts_map_to_screen() {
        let focal = Point::from((640., 360.));
        let p = Point::from((720., 360.));
        let shown = map_to_screen(p, focal, 2.0);
        assert_eq!(shown, Point::from((800., 360.)));
        assert_eq!(map_from_screen(shown, focal, 2.0), p);
    }

    #[test]
    fn focal_is_clamped_into_a_resized_output() {
        let size = Size::from((1280., 720.));
        assert_eq!(
            clamp_focal(Point::from((1900., 1000.)), size),
            Point::from((1280., 720.))
        );
        assert_eq!(
            clamp_focal(Point::from((-5., 300.)), size),
            Point::from((0., 300.))
        );
        assert_eq!(
            clamp_focal(Point::from((100., 200.)), size),
            Point::from((100., 200.))
        );
    }

    fn overshoot_anim() -> niri_config::Animation {
        use niri_config::animations::{Curve, EasingParams, Kind};

        niri_config::Animation {
            off: false,
            kind: Kind::Easing(EasingParams {
                duration_ms: 300,
                curve: Curve::CubicBezier(0., 2., 1., 2.),
            }),
        }
    }

    /// Samples the zoom level every 10 ms over a 300 ms animation.
    fn sample_levels(z: &OutputZoom, clock: &mut Clock) -> Vec<f64> {
        (0..=300)
            .step_by(10)
            .map(|ms| {
                clock.set_unadjusted(Duration::from_millis(ms));
                z.current()
            })
            .collect()
    }

    #[test]
    fn overshooting_curve_stays_within_configured_bounds() {
        let mut clock = Clock::with_time(Duration::ZERO);
        let mut z = OutputZoom::new();
        z.set_target(10.0, 10.0, clock.clone(), overshoot_anim());
        for level in sample_levels(&z, &mut clock) {
            assert!((MIN_ZOOM..=10.0).contains(&level), "level {level}");
        }
    }

    #[test]
    fn overshoot_inside_bounds_is_preserved() {
        let mut clock = Clock::with_time(Duration::ZERO);
        let mut z = OutputZoom::new();
        z.set_target(2.0, 10.0, clock.clone(), overshoot_anim());
        let peak = sample_levels(&z, &mut clock)
            .into_iter()
            .fold(f64::MIN, f64::max);
        assert!(peak > 2.0, "peak {peak} should overshoot the target");
        assert!(peak <= 10.0);
    }

    fn presented() -> RenderElementState {
        RenderElementState {
            visible_area: 1,
            presentation_state: RenderElementPresentationState::Rendering { reason: None },
            needs_capture: false,
        }
    }

    #[test]
    fn merged_states_include_offscreen_contents() {
        let window = Id::new();
        let offscreen = Id::new();
        let mut inner = RenderElementStates::default();
        inner.states.insert(window.clone(), presented());
        let mut outer = RenderElementStates::default();
        outer.states.insert(offscreen.clone(), presented());
        let data = OffscreenData {
            id: offscreen.clone(),
            states: inner,
        };

        let merged = merge_offscreen_states(&outer, Some(&data));
        assert!(merged.element_was_presented(window.clone()));
        assert!(merged.element_was_presented(offscreen.clone()));

        // An offscreen that wasn't presented must not leak its contents.
        let empty = RenderElementStates::default();
        assert!(!merge_offscreen_states(&empty, Some(&data)).element_was_presented(window.clone()));

        // Without offscreen data the output states are passed through untouched.
        assert!(matches!(
            merge_offscreen_states(&outer, None),
            Cow::Borrowed(_)
        ));
    }

    fn cfg(max: f64) -> Zoom {
        Zoom {
            step: 1.0,
            max,
            ..Zoom::default()
        }
    }

    fn on_screen(p: (f64, f64), level: f64, focal: Point<f64, Logical>) -> (f64, f64) {
        let p = map_to_screen(Point::from(p), focal, level);
        (p.x, p.y)
    }

    #[test]
    fn fit_rect_fills_the_width() {
        let size = Size::from((1920., 1080.));
        let rect = Rectangle::new(Point::from((480., 200.)), Size::from((480., 200.)));
        let (level, focal) = fit_rect(rect, size, &cfg(10.));
        assert_eq!(level, 4.);
        let (left, top) = on_screen((480., 200.), level, focal);
        let (right, bottom) = on_screen((960., 400.), level, focal);
        assert!(left.abs() < 1e-6 && (right - 1920.).abs() < 1e-6);
        // Short enough to fit, so it is centered vertically.
        assert!(((top + bottom) / 2. - 540.).abs() < 1e-6);
    }

    #[test]
    fn fit_rect_keeps_the_top_of_a_tall_window() {
        let size = Size::from((1920., 1080.));
        let rect = Rectangle::new(Point::from((960., 100.)), Size::from((960., 900.)));
        let (level, focal) = fit_rect(rect, size, &cfg(10.));
        assert_eq!(level, 2.);
        let (left, top) = on_screen((960., 100.), level, focal);
        assert!(left.abs() < 1e-6);
        assert!(top.abs() < 1e-6);
    }

    #[test]
    fn fit_rect_respects_max_and_wide_windows() {
        let size = Size::from((1920., 1080.));
        let small = Rectangle::new(Point::from((100., 100.)), Size::from((100., 100.)));
        let (level, focal) = fit_rect(small, size, &cfg(3.));
        assert_eq!(level, 3.);
        let (cx, _) = on_screen((150., 150.), level, focal);
        assert!((0. ..=1920.).contains(&cx));

        let wide = Rectangle::new(Point::from((0., 0.)), Size::from((1920., 1080.)));
        assert_eq!(fit_rect(wide, size, &cfg(10.)).0, MIN_ZOOM);
    }

    fn caret(x: f64, y: f64) -> Rectangle<f64, Logical> {
        Rectangle::new(Point::from((x, y)), Size::from((2., 20.)))
    }

    #[test]
    fn follow_rect_leaves_a_visible_caret_alone() {
        let size = Size::from((1920., 1080.));
        let focal = Point::from((960., 540.));
        // At 2x the view shows 480..1440 by 270..810.
        assert_eq!(follow_rect(caret(900., 500.), focal, 2., size), focal);
    }

    #[test]
    fn follow_rect_pans_just_enough() {
        let size = Size::from((1920., 1080.));
        let focal = Point::from((960., 540.));
        // Past the right edge: the caret ends up the margin away from it.
        let f = follow_rect(caret(1500., 500.), focal, 2., size);
        let (right, _) = on_screen((1502., 500.), 2., f);
        assert!((right - (1920. - FOLLOW_MARGIN)).abs() < 1e-6);
        assert_eq!(f.y, focal.y);
        // Above the top edge: the caret top ends up the margin below it.
        let f = follow_rect(caret(900., 100.), focal, 2., size);
        let (_, top) = on_screen((900., 100.), 2., f);
        assert!((top - FOLLOW_MARGIN).abs() < 1e-6);
        assert_eq!(f.x, focal.x);
    }

    #[test]
    fn follow_rect_stays_inside_the_output_and_ignores_no_zoom() {
        let size = Size::from((1920., 1080.));
        let focal = Point::from((960., 540.));
        assert_eq!(follow_rect(caret(5., 5.), focal, 1., size), focal);
        let f = follow_rect(caret(1919., 1070.), focal, 4., size);
        assert!(f.x <= 1920. && f.y <= 1080.);
        let (x, y) = on_screen((1919., 1070.), 4., f);
        assert!((0. ..=1920.).contains(&x) && (0. ..=1080.).contains(&y));
    }
}
