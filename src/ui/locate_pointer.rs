//! A shrinking ring drawn around the cursor so it is easy to find on a big or busy screen.

use niri_config::{CornerRadius, GradientInterpolation, GradientVia, LocatePointer as Config};
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::animation::{Animation, Clock, Curve};
use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::renderer::NiriRenderer;

/// How many times the ring shrinks onto the cursor.
const PULSES: f64 = 2.;
/// Length of one pulse.
const PULSE_MS: u64 = 700;
/// Radius the ring shrinks to, in logical pixels.
const END_RADIUS: f64 = 24.;
/// Thickness of the ring line, in logical pixels.
const WIDTH: f64 = 6.;

#[derive(Debug, Default)]
pub struct LocatePointer {
    anim: Option<Animation>,
}

impl LocatePointer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the rings over from the beginning.
    pub fn start(&mut self, clock: Clock) {
        self.anim = Some(Animation::ease(
            clock,
            0.,
            PULSES,
            0.,
            PULSE_MS * PULSES as u64,
            Curve::Linear,
        ));
    }

    pub fn are_animations_ongoing(&self) -> bool {
        self.anim.as_ref().is_some_and(|a| !a.is_done())
    }

    pub fn advance_animations(&mut self) {
        if self.anim.as_ref().is_some_and(|a| a.is_done()) {
            self.anim = None;
        }
    }

    /// Ring around `pointer` (output-local), or `None` when no ring is showing.
    pub fn render(
        &self,
        renderer: &mut impl NiriRenderer,
        pointer: Point<f64, Logical>,
        scale: f64,
        config: &Config,
    ) -> Option<BorderRenderElement> {
        let anim = self.anim.as_ref()?;
        if anim.is_done() || !BorderRenderElement::has_shader(renderer) {
            return None;
        }
        let (radius, alpha) = ring_at(anim.value(), config.size)?;

        let size = Size::from((radius * 2., radius * 2.));
        let area = Rectangle::from_size(size);
        let color = config.color;
        let elem = BorderRenderElement::new(
            size,
            area,
            GradientInterpolation::default(),
            color,
            color,
            GradientVia::default(),
            0.,
            area,
            WIDTH as f32,
            CornerRadius::from(radius as f32),
            scale as f32,
            alpha,
        );
        Some(elem.with_location(pointer - Point::from((radius, radius))))
    }
}

/// Radius and opacity of the ring at `progress` (0 to [`PULSES`]) for a ring starting at
/// `size`.
fn ring_at(progress: f64, size: f64) -> Option<(f64, f32)> {
    if !(0. ..PULSES).contains(&progress) {
        return None;
    }
    let phase = progress.fract();
    // Fast at first, slowing as it closes in on the cursor.
    let eased = 1. - (1. - phase).powi(3);
    let radius = size + (END_RADIUS - size) * eased;
    // Fade out over the last fifth of each pulse.
    let alpha = if phase > 0.8 { (1. - phase) / 0.2 } else { 1. };
    Some((radius, alpha as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_shrinks_onto_the_cursor() {
        let (start, a) = ring_at(0., 250.).unwrap();
        assert_eq!(start, 250.);
        assert_eq!(a, 1.);
        let (mid, _) = ring_at(0.5, 250.).unwrap();
        assert!(mid < start && mid > END_RADIUS);
        let (late, a) = ring_at(0.99, 250.).unwrap();
        assert!((late - END_RADIUS).abs() < 1.);
        assert!(a < 0.1);
    }

    #[test]
    fn ring_pulses_then_stops() {
        assert_eq!(ring_at(1.0, 250.).unwrap().0, 250.);
        assert!(ring_at(PULSES, 250.).is_none());
        assert!(ring_at(-0.1, 250.).is_none());
    }
}
