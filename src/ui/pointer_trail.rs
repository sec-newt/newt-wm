//! A glowing trail behind the pointer while it moves, so the pointer is easier to follow.
//!
//! Points are recorded once per frame in global coordinates and drop off after the trail's
//! length. The whole trail is one shader element over its bounding box, so it costs nothing while
//! the pointer is still and the trail has faded.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use niri_config::{PointerTrail as Config, PointerTrailStyle};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{Uniform, UniformValue};
use smithay::utils::{Logical, Point, Size};

use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::shader_element::ShaderRenderElement;
use crate::render_helpers::shaders::{ProgramType, Shaders};

/// Most points the shader takes.
pub const MAX_POINTS: usize = 32;
/// Most points kept, before thinning for the shader.
const MAX_KEPT: usize = 512;
/// How far the pointer must stray from a light-cycle run before the wall turns, in logical
/// pixels.
const TURN: f64 = 18.;

#[derive(Debug, Clone, Copy, PartialEq)]
struct TrailPoint {
    pos: Point<f64, Logical>,
    at: Duration,
}

#[derive(Debug, Default)]
pub struct PointerTrail {
    /// Turned off with the toggle action, on top of the config.
    pub disabled: bool,
    points: VecDeque<TrailPoint>,
    /// The style the points were recorded in; they are dropped when it changes.
    style: Option<PointerTrailStyle>,
    /// Light cycle: whether the wall's current run is horizontal.
    horizontal: bool,
}

impl PointerTrail {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.style = None;
    }

    pub fn are_animations_ongoing(&self) -> bool {
        !self.points.is_empty()
    }

    /// Records where the pointer is at `now` (global logical coordinates) and drops points that
    /// are gone.
    pub fn sample(&mut self, pos: Point<f64, Logical>, now: Duration, config: &Config) {
        if config.off || self.disabled {
            self.clear();
            return;
        }
        if self.style != Some(config.style) {
            self.clear();
            self.style = Some(config.style);
        }

        let moved = self.points.back().is_none_or(|last| last.pos != pos);
        if moved {
            if config.style == PointerTrailStyle::LightCycle {
                self.sample_light_cycle(pos, now);
            } else {
                self.points.push_back(TrailPoint { pos, at: now });
            }
        }
        while self.points.len() > MAX_KEPT {
            self.points.pop_front();
        }

        let life = Duration::from_millis(u64::from(config.length_ms()));
        let gone = |p: &TrailPoint| now.saturating_sub(p.at) >= life;
        // Keep one gone point before the first live one, so the oldest segment fades out
        // instead of vanishing.
        while self.points.len() >= 2 && gone(&self.points[1]) {
            self.points.pop_front();
        }
        if self.points.back().is_some_and(gone) {
            self.points.clear();
        }
    }

    /// The light cycle keeps its corners plus one head point that slides along the current run.
    fn sample_light_cycle(&mut self, pos: Point<f64, Logical>, now: Duration) {
        let Some(head) = self.points.back_mut() else {
            self.points.push_back(TrailPoint { pos, at: now });
            self.points.push_back(TrailPoint { pos, at: now });
            self.horizontal = true;
            return;
        };
        let (along, across) = if self.horizontal {
            (&mut head.pos.x, pos.y - head.pos.y)
        } else {
            (&mut head.pos.y, pos.x - head.pos.x)
        };
        *along = if self.horizontal { pos.x } else { pos.y };
        head.at = now;
        if across.abs() > TURN {
            // The head becomes a corner and a new head starts the perpendicular run.
            let corner = *head;
            self.points.push_back(corner);
            self.horizontal = !self.horizontal;
        }
    }

    /// Trail points relative to `origin`, each with its life (1 at the pointer, 0 when gone),
    /// ending at the pointer and thinned to at most [`MAX_POINTS`].
    fn path(
        &self,
        pointer: Point<f64, Logical>,
        origin: Point<f64, Logical>,
        now: Duration,
        config: &Config,
    ) -> Vec<(Point<f64, Logical>, f64)> {
        if self.points.is_empty() {
            return Vec::new();
        }
        let life = config.length_ms() as f64 / 1000.;
        let mut path: Vec<_> = self
            .points
            .iter()
            .map(|p| {
                let age = now.saturating_sub(p.at).as_secs_f64();
                (p.pos - origin, (1. - age / life).clamp(0., 1.))
            })
            .collect();
        if self.points.back().is_some_and(|p| p.pos != pointer) {
            path.push((pointer - origin, 1.));
        }
        thin(path, MAX_POINTS)
    }

    /// The trail as drawn on an output at `output_pos`, or `None` when there's nothing to draw.
    pub fn render(
        &self,
        renderer: &mut impl NiriRenderer,
        pointer: Point<f64, Logical>,
        output_pos: Point<f64, Logical>,
        output_size: Size<f64, Logical>,
        now: Duration,
        scale: f64,
        config: &Config,
    ) -> Option<ShaderRenderElement> {
        if config.off || self.disabled || self.points.is_empty() {
            return None;
        }
        Shaders::get(renderer).program(ProgramType::PointerTrail)?;

        let path = self.path(pointer, output_pos, now, config);
        if path.len() < 2 {
            return None;
        }

        let pad = config.width * 3.;
        let (mut x0, mut y0) = (f64::MAX, f64::MAX);
        let (mut x1, mut y1) = (f64::MIN, f64::MIN);
        for (p, _) in &path {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        // Clip to the output; the trail on other outputs is drawn there.
        let x0 = (x0 - pad).max(0.);
        let y0 = (y0 - pad).max(0.);
        let x1 = (x1 + pad).min(output_size.w);
        let y1 = (y1 + pad).min(output_size.h);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let loc = Point::from((x0, y0));
        let size = Size::from((x1 - x0, y1 - y0));

        let mut matrices = vec![[0f32; 16]; MAX_POINTS / 4];
        for (i, (p, life)) in path.iter().enumerate() {
            let p = *p - loc;
            let m = &mut matrices[i / 4];
            let c = (i % 4) * 4;
            m[c] = p.x as f32;
            m[c + 1] = p.y as f32;
            m[c + 2] = *life as f32;
        }
        let style = match config.style {
            PointerTrailStyle::Comet => 0.,
            PointerTrailStyle::Ribbon => 1.,
            PointerTrailStyle::LightCycle => 2.,
        };

        let uniforms: Rc<[Uniform<'static>]> = Rc::new([
            Uniform::new(
                "pts",
                UniformValue::Matrix4x4 {
                    matrices,
                    transpose: false,
                },
            ),
            Uniform::new("count", path.len() as f32),
            Uniform::new("area_size", [size.w as f32, size.h as f32]),
            Uniform::new("head_color", config.color.to_array_unpremul()),
            Uniform::new("tail_color", config.tail_color.to_array_unpremul()),
            Uniform::new("width", config.width as f32),
            Uniform::new("style", style as f32),
        ]);

        let elem = ShaderRenderElement::new(
            ProgramType::PointerTrail,
            size,
            None,
            scale as f32,
            1.,
            uniforms,
            HashMap::new(),
            Kind::Unspecified,
        );
        Some(elem.with_location(loc))
    }
}

/// Keeps at most `max` points, evenly spread, always keeping the first and the last.
fn thin<T: Copy>(path: Vec<T>, max: usize) -> Vec<T> {
    let n = path.len();
    if n <= max {
        return path;
    }
    (0..max)
        .map(|i| path[(i * (n - 1) + (max - 1) / 2) / (max - 1)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn pt(x: f64, y: f64) -> Point<f64, Logical> {
        Point::from((x, y))
    }

    #[test]
    fn trail_fades_after_the_pointer_stops() {
        let config = Config::default();
        let mut t = PointerTrail::new();
        for i in 0..10 {
            t.sample(pt(i as f64 * 10., 0.), ms(i * 16), &config);
        }
        assert!(t.are_animations_ongoing());
        // Still: no new points, and everything is gone after the trail's length.
        t.sample(pt(90., 0.), ms(200), &config);
        assert!(t.are_animations_ongoing());
        t.sample(pt(90., 0.), ms(144 + 320), &config);
        assert!(!t.are_animations_ongoing());
    }

    #[test]
    fn still_pointer_adds_nothing() {
        let config = Config::default();
        let mut t = PointerTrail::new();
        t.sample(pt(5., 5.), ms(0), &config);
        t.sample(pt(5., 5.), ms(16), &config);
        assert_eq!(t.points.len(), 1);
    }

    #[test]
    fn off_and_toggle_record_nothing() {
        let mut t = PointerTrail::new();
        let off = Config {
            off: true,
            ..Config::default()
        };
        t.sample(pt(0., 0.), ms(0), &off);
        t.sample(pt(50., 0.), ms(16), &off);
        assert!(!t.are_animations_ongoing());

        let config = Config::default();
        t.disabled = true;
        t.sample(pt(0., 0.), ms(32), &config);
        t.sample(pt(50., 0.), ms(48), &config);
        assert!(!t.are_animations_ongoing());
    }

    #[test]
    fn life_runs_from_tail_to_pointer() {
        let config = Config::default();
        let mut t = PointerTrail::new();
        t.sample(pt(0., 0.), ms(0), &config);
        t.sample(pt(100., 0.), ms(160), &config);
        let path = t.path(pt(100., 0.), pt(0., 0.), ms(160), &config);
        assert_eq!(path.len(), 2);
        assert!((path[0].1 - 0.5).abs() < 1e-9);
        assert_eq!(path[1].1, 1.);
    }

    #[test]
    fn path_is_output_local_and_ends_at_the_pointer() {
        let config = Config::default();
        let mut t = PointerTrail::new();
        t.sample(pt(1930., 10.), ms(0), &config);
        let path = t.path(pt(1950., 10.), pt(1920., 0.), ms(0), &config);
        assert_eq!(path.last().unwrap().0, pt(30., 10.));
        assert_eq!(path[0].0, pt(10., 10.));
    }

    #[test]
    fn light_cycle_turns_square() {
        let config = Config {
            style: PointerTrailStyle::LightCycle,
            ..Config::default()
        };
        let mut t = PointerTrail::new();
        // Diagonal motion: every point of the wall shares an x or a y with the one before.
        for i in 0..20 {
            let v = i as f64 * 7.;
            t.sample(pt(v, v), ms(i * 16), &config);
        }
        let pts: Vec<_> = t.points.iter().map(|p| p.pos).collect();
        assert!(pts.len() > 3, "the wall should have turned: {pts:?}");
        for w in pts.windows(2) {
            assert!(w[0].x == w[1].x || w[0].y == w[1].y, "diagonal: {w:?}");
        }
        // A straight run keeps only its corner and the head.
        let mut t = PointerTrail::new();
        for i in 0..50 {
            t.sample(pt(i as f64 * 5., 0.), ms(i * 4), &config);
        }
        assert_eq!(t.points.len(), 2);
    }

    #[test]
    fn style_change_starts_over() {
        let mut config = Config::default();
        let mut t = PointerTrail::new();
        t.sample(pt(0., 0.), ms(0), &config);
        t.sample(pt(10., 0.), ms(16), &config);
        config.style = PointerTrailStyle::Ribbon;
        t.sample(pt(20., 0.), ms(32), &config);
        assert_eq!(t.points.len(), 1);
    }

    #[test]
    fn thin_keeps_ends() {
        let v: Vec<u32> = (0..100).collect();
        let t = thin(v, MAX_POINTS);
        assert_eq!(t.len(), MAX_POINTS);
        assert_eq!(t[0], 0);
        assert_eq!(*t.last().unwrap(), 99);
        assert!(t.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(thin(vec![1, 2, 3], MAX_POINTS), vec![1, 2, 3]);
    }
}
