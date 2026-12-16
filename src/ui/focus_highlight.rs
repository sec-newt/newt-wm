//! Focus highlight: an outline around the focused control (button, field, menu item), like
//! ZoomText's focus enhancement.
//!
//! `newt-caret` hears focus changes on the accessibility bus and sends the control's rectangle,
//! relative to the window's surface. It is drawn over the window wherever the window is drawn,
//! so it follows scrolling and animations, inside the zoom so it is magnified with the screen,
//! and only on the live display, never in screenshots or screencasts.

use std::cell::RefCell;

use niri_config::{
    CornerRadius, FocusHighlight as Config, FocusHighlightShape, GradientInterpolation, GradientVia,
};
use smithay::backend::renderer::element::Kind;
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};

/// How opaque the `block` shape is, relative to the colour's own alpha.
const BLOCK_ALPHA: f32 = 0.35;

/// The control to highlight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub window_id: u64,
    /// Relative to the window's surface.
    pub rect: Rectangle<f64, Logical>,
}

pub enum FocusHighlightElement {
    Border(BorderRenderElement),
    Solid(SolidColorRenderElement),
}

pub struct FocusHighlight {
    target: Option<Target>,
    /// Turned off with `toggle-focus-highlight`.
    pub disabled: bool,
    /// Hidden because the pointer moved (`keyboard-only`); stays hidden until focus moves.
    pub hidden_by_pointer: bool,
    // Kept between frames so an unchanged highlight causes no damage.
    border: RefCell<BorderRenderElement>,
    fill: RefCell<SolidColorBuffer>,
}

impl FocusHighlight {
    pub fn new() -> Self {
        Self {
            target: None,
            disabled: false,
            hidden_by_pointer: false,
            border: RefCell::new(BorderRenderElement::empty()),
            fill: RefCell::new(SolidColorBuffer::default()),
        }
    }

    pub fn target(&self) -> Option<Target> {
        self.target
    }

    /// Sets the control to highlight; returns whether anything changed.
    pub fn set_target(&mut self, target: Option<Target>) -> bool {
        let changed = self.target != target;
        self.target = target;
        changed
    }

    /// The highlight for a control at `control` (output-local), or `None` when it can't be
    /// drawn.
    pub fn render(
        &self,
        renderer: &mut impl NiriRenderer,
        control: Rectangle<f64, Logical>,
        scale: f64,
        config: &Config,
    ) -> Option<FocusHighlightElement> {
        let (rect, shape) = shape_rect(control, config);
        match shape {
            FocusHighlightShape::Outline => {
                if !BorderRenderElement::has_shader(renderer) {
                    return None;
                }
                let area = Rectangle::from_size(rect.size);
                let mut border = self.border.borrow_mut();
                border.update(
                    rect.size,
                    area,
                    GradientInterpolation::default(),
                    config.color,
                    config.color,
                    GradientVia::default(),
                    0.,
                    area,
                    config.width as f32,
                    CornerRadius::from(config.width as f32),
                    scale as f32,
                    1.,
                );
                Some(FocusHighlightElement::Border(
                    border.clone().with_location(rect.loc),
                ))
            }
            FocusHighlightShape::Underline | FocusHighlightShape::Block => {
                let alpha = if shape == FocusHighlightShape::Block {
                    BLOCK_ALPHA
                } else {
                    1.
                };
                let mut fill = self.fill.borrow_mut();
                fill.update(rect.size, config.color);
                Some(FocusHighlightElement::Solid(
                    SolidColorRenderElement::from_buffer(&fill, rect.loc, alpha, Kind::Unspecified),
                ))
            }
        }
    }
}

/// Where the highlight goes for a control at `control`: the frame for `outline`, the bar for
/// `underline`, the covered area for `block`.
pub fn shape_rect(
    control: Rectangle<f64, Logical>,
    config: &Config,
) -> (Rectangle<f64, Logical>, FocusHighlightShape) {
    let pad = config.padding;
    let width = config.width;
    let padded = Rectangle::new(
        control.loc - Point::from((pad, pad)),
        control.size + Size::from((pad * 2., pad * 2.)),
    );
    let rect = match config.shape {
        // The border is drawn inside its area, so grow the area by the line width.
        FocusHighlightShape::Outline => Rectangle::new(
            padded.loc - Point::from((width, width)),
            padded.size + Size::from((width * 2., width * 2.)),
        ),
        FocusHighlightShape::Underline => Rectangle::new(
            Point::from((padded.loc.x, padded.loc.y + padded.size.h)),
            Size::from((padded.size.w, width)),
        ),
        FocusHighlightShape::Block => padded,
    };
    (rect, config.shape)
}

/// Where a control at `rect` (relative to the window surface) is on the output, for a window
/// whose geometry is drawn at `window` with `zoom`; `geometry_loc` is the window geometry's
/// offset within its surface.
pub fn control_on_output(
    rect: Rectangle<f64, Logical>,
    window: Rectangle<f64, Logical>,
    geometry_loc: Point<f64, Logical>,
    zoom: f64,
) -> Rectangle<f64, Logical> {
    let loc = window.loc + (rect.loc - geometry_loc).upscale(zoom);
    Rectangle::new(loc, rect.size.upscale(zoom))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rectangle<f64, Logical> {
        Rectangle::new(Point::from((x, y)), Size::from((w, h)))
    }

    #[test]
    fn outline_surrounds_the_padded_control() {
        let config = Config {
            width: 4.,
            padding: 3.,
            ..Config::default()
        };
        let (r, shape) = shape_rect(rect(100., 50., 80., 30.), &config);
        assert_eq!(shape, FocusHighlightShape::Outline);
        assert_eq!(r, rect(93., 43., 94., 44.));
    }

    #[test]
    fn underline_sits_below_and_block_covers() {
        let base = Config {
            width: 4.,
            padding: 2.,
            ..Config::default()
        };
        let under = Config {
            shape: FocusHighlightShape::Underline,
            ..base
        };
        assert_eq!(
            shape_rect(rect(100., 50., 80., 30.), &under).0,
            rect(98., 82., 84., 4.)
        );
        let block = Config {
            shape: FocusHighlightShape::Block,
            ..base
        };
        assert_eq!(
            shape_rect(rect(100., 50., 80., 30.), &block).0,
            rect(98., 48., 84., 34.)
        );
    }

    #[test]
    fn control_follows_the_window() {
        // Surface has a 10 px client-side shadow before the window geometry.
        let window = rect(500., 200., 800., 600.);
        let geo_loc = Point::from((10., 10.));
        assert_eq!(
            control_on_output(rect(30., 40., 100., 20.), window, geo_loc, 1.),
            rect(520., 230., 100., 20.)
        );
        // In a half-size overview.
        assert_eq!(
            control_on_output(rect(30., 40., 100., 20.), window, geo_loc, 0.5),
            rect(510., 215., 50., 10.)
        );
    }
}
