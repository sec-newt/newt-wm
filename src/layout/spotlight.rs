//! Spotlight: dims (and optionally blurs) a workspace behind its floating windows.
//!
//! A `spotlight {}` window rule asks for it. Each workspace draws at most one, under its whole
//! floating layer, at the strongest `dim` among its floating windows that ask for one. The level
//! animates, so the spotlight fades in with the window's open animation curve and out with the
//! close curve, including when the window closes or its scratchpad hides.

use niri_config::Color;
use smithay::backend::renderer::element::Kind;
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::animation::{Animation, Clock};
use crate::niri_render_elements;
use crate::render_helpers::background_effect::RenderParams;
use crate::render_helpers::blur::BlurOptions;
use crate::render_helpers::framebuffer_effect::{FramebufferEffect, FramebufferEffectElement};
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};

niri_render_elements! {
    SpotlightRenderElement => {
        Dim = SolidColorRenderElement,
        Blur = FramebufferEffectElement,
    }
}

#[derive(Debug)]
pub struct Spotlight {
    clock: Clock,
    /// The dim level asked for by the windows right now; 0 when none asks.
    target: f64,
    /// Fade between the previous level and `target`.
    anim: Option<Animation>,
    /// Whether to blur; kept through a fade-out so the blur leaves with the dim.
    blur: bool,
    buffer: SolidColorBuffer,
    blur_effect: FramebufferEffect,
}

impl Spotlight {
    pub fn new(clock: Clock) -> Self {
        Self {
            clock,
            target: 0.,
            anim: None,
            blur: false,
            buffer: SolidColorBuffer::new(Size::default(), Color::new_unpremul(0., 0., 0., 1.)),
            blur_effect: FramebufferEffect::new(),
        }
    }

    /// The current dim level, 0 to 1.
    pub fn level(&self) -> f64 {
        let level = self.anim.as_ref().map_or(self.target, Animation::value);
        level.clamp(0., 1.)
    }

    /// Combines what the visible floating windows ask for: the strongest dim, and blur if any
    /// of them wants it.
    pub fn combine<'a>(
        wanted: impl Iterator<Item = &'a niri_config::Spotlight>,
    ) -> Option<niri_config::Spotlight> {
        wanted.fold(None, |acc, s| {
            Some(match acc {
                None => *s,
                Some(acc) => niri_config::Spotlight {
                    dim: f64::max(acc.dim, s.dim),
                    blur: acc.blur || s.blur,
                },
            })
        })
    }

    pub fn update(
        &mut self,
        wanted: Option<niri_config::Spotlight>,
        view_size: Size<f64, Logical>,
        animations: &niri_config::Animations,
    ) {
        self.buffer.resize(view_size);

        let target = wanted.map_or(0., |s| s.dim);
        if let Some(wanted) = wanted {
            self.blur = wanted.blur;
        }

        if target != self.target {
            let from = self.level();
            let config = if target > from {
                animations.window_open.anim
            } else {
                animations.window_close.anim
            };
            self.anim = Some(Animation::new(self.clock.clone(), from, target, 0., config));
            self.target = target;
        }
    }

    pub fn advance_animations(&mut self) {
        if self.anim.as_ref().is_some_and(Animation::is_done) {
            self.anim = None;
        }
        if self.target == 0. && self.anim.is_none() {
            self.blur = false;
        }
    }

    pub fn are_animations_ongoing(&self) -> bool {
        self.anim.is_some()
    }

    pub fn render(
        &self,
        blur_config: niri_config::Blur,
        scale: f64,
        push: &mut dyn FnMut(SpotlightRenderElement),
    ) {
        let level = self.level();
        if level <= 0. {
            return;
        }

        // Pushed first, so drawn above the blur.
        let dim = SolidColorRenderElement::from_buffer(
            &self.buffer,
            Point::default(),
            level as f32,
            Kind::Unspecified,
        );
        push(dim.into());

        if self.blur && !blur_config.off {
            let params = RenderParams {
                geometry: Rectangle::from_size(self.buffer.size()),
                subregion: None,
                clip: None,
                scale,
            };
            let elem = self.blur_effect.render(
                None,
                params,
                Some(BlurOptions::from(blur_config)),
                blur_config.noise as f32,
                blur_config.saturation as f32,
            );
            push(elem.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(dim: f64, blur: bool) -> niri_config::Spotlight {
        niri_config::Spotlight { dim, blur }
    }

    #[test]
    fn combine_takes_the_strongest_dim_and_any_blur() {
        assert_eq!(Spotlight::combine([].iter()), None);
        let s = [spot(0.3, false), spot(0.6, false), spot(0.2, true)];
        assert_eq!(Spotlight::combine(s.iter()), Some(spot(0.6, true)));
    }

    #[test]
    fn level_fades_to_the_target_and_back() {
        let mut clock = Clock::with_time(std::time::Duration::ZERO);
        let animations = niri_config::Animations::default();
        let size = Size::from((100., 100.));
        let mut s = Spotlight::new(clock.clone());
        assert_eq!(s.level(), 0.);

        s.update(Some(spot(0.5, true)), size, &animations);
        assert!(s.are_animations_ongoing());
        assert_eq!(s.level(), 0.);

        clock.set_unadjusted(std::time::Duration::from_secs(10));
        s.advance_animations();
        assert!(!s.are_animations_ongoing());
        assert_eq!(s.level(), 0.5);

        // Going away: fades out, keeping the blur until it's gone.
        s.update(None, size, &animations);
        assert!(s.blur);
        clock.set_unadjusted(std::time::Duration::from_secs(20));
        s.advance_animations();
        assert_eq!(s.level(), 0.);
        assert!(!s.blur);
    }
}
