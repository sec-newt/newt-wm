//! Built-in screen magnifier: zoom math and per-output state.

use niri_config::Zoom;
use smithay::utils::{Logical, Point};

use crate::animation::{Animation, Clock};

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

/// Per-output zoom state.
#[derive(Debug)]
pub struct OutputZoom {
    target: f64,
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
            anim: None,
            focal: Point::from((0., 0.)),
        }
    }

    /// Animated zoom level, or the target when idle.
    pub fn current(&self) -> f64 {
        self.anim.as_ref().map_or(self.target, |a| a.value())
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn set_target(&mut self, level: f64, clock: Clock, anim: niri_config::Animation) {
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

    use super::*;

    #[test]
    fn zoom_in_is_additive_and_clamped_to_max() {
        let cfg = Zoom {
            step: 1.0,
            max: 3.0,
        };
        assert_eq!(stepped_zoom(1.0, ZoomStep::In, &cfg), 2.0);
        assert_eq!(stepped_zoom(2.5, ZoomStep::In, &cfg), 3.0);
        assert_eq!(stepped_zoom(3.0, ZoomStep::In, &cfg), 3.0);
    }

    #[test]
    fn zoom_out_stops_at_one() {
        let cfg = Zoom {
            step: 1.0,
            max: 10.0,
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
        z.set_target(3.0, clock, anim);
        assert_eq!(z.current(), 3.0);
        assert!(!z.are_animations_ongoing());
    }
}
