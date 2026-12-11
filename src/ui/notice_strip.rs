//! Draws the Newt Notice badges just under the pointer.
//!
//! The strip is painted once with Cairo when the badges change and kept as a texture; each frame
//! only places it at the pointer. It is drawn right after the cursor, inside the zoom, so it
//! moves in the same frame as the cursor and grows with it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use niri_config::Notice as NoticeConfig;
use niri_ipc::NoticePriority;
use pango::FontDescription;
use pangocairo::cairo::{self, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::utils::{Logical, Point, Size, Transform};

use crate::notice::{find_icon, letter_for, load_png, IconImage, NoticeItem, NoticeQueue};
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};

/// Gap between badges, in logical pixels.
const GAP: f64 = 4.;
/// Padding inside a badge's tile around its icon.
const PAD: f64 = 2.;

/// What the cached texture shows; a different key means painting again.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    badges: Vec<(u64, NoticePriority, Option<String>, char)>,
    more: usize,
    size: u64,
    scale: u64,
}

#[derive(Default)]
pub struct NoticeStrip {
    texture: RefCell<Option<(Key, Option<TextureBuffer<GlesTexture>>)>>,
    /// Decoded icons by file path or app id; `None` when there is no usable PNG.
    icons: RefCell<HashMap<String, Option<Rc<IconImage>>>>,
}

/// Where the strip goes: centred under the pointer tip, or above it near the bottom edge,
/// always inside the output.
pub fn strip_location(
    pointer: Point<f64, Logical>,
    strip: Size<f64, Logical>,
    output: Size<f64, Logical>,
    offset: f64,
) -> Point<f64, Logical> {
    let x = (pointer.x - strip.w / 2.).clamp(0., (output.w - strip.w).max(0.));
    let below = pointer.y + offset;
    let y = if below + strip.h <= output.h {
        below
    } else {
        (pointer.y - offset - strip.h).max(0.)
    };
    Point::from((x, y))
}

impl NoticeStrip {
    pub fn new() -> Self {
        Self::default()
    }

    /// The strip for `queue`, placed for a pointer at `pointer` (output-local), or `None` when
    /// there is nothing to show.
    pub fn render<R: NiriRenderer>(
        &self,
        renderer: &mut R,
        queue: &NoticeQueue,
        config: &NoticeConfig,
        pointer: Point<f64, Logical>,
        output_size: Size<f64, Logical>,
        scale: f64,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        if queue.is_empty() || queue.hidden || config.off {
            return None;
        }

        let max = usize::from(config.max_visible.max(1));
        let shown = &queue.items()[..queue.items().len().min(max)];
        let key = Key {
            badges: shown
                .iter()
                .map(|i| (i.id, i.priority, self.icon_key(i), letter_for(i)))
                .collect(),
            more: queue.items().len() - shown.len(),
            size: config.badge_size.to_bits(),
            scale: scale.to_bits(),
        };

        let mut texture = self.texture.borrow_mut();
        if texture.as_ref().is_none_or(|(k, _)| *k != key) {
            let renderer = renderer.as_gles_renderer();
            let buffer = self
                .paint(renderer, shown, key.more, config.badge_size, scale)
                .map_err(|err| warn!("error drawing notice badges: {err:?}"))
                .ok();
            *texture = Some((key, buffer));
        }
        let buffer = texture.as_ref()?.1.as_ref()?;

        let size = buffer.logical_size();
        let loc = strip_location(pointer, size, output_size, config.offset);
        let loc = loc.to_physical_precise_round(scale).to_logical(scale);
        let elem = TextureRenderElement::from_texture_buffer(
            buffer.clone(),
            loc,
            1.,
            None,
            None,
            Kind::Unspecified,
        );
        Some(PrimaryGpuTextureRenderElement(elem))
    }

    fn icon_key(&self, item: &NoticeItem) -> Option<String> {
        item.icon.clone().or_else(|| item.app_id.clone())
    }

    fn icon(&self, item: &NoticeItem) -> Option<Rc<IconImage>> {
        let key = self.icon_key(item)?;
        let mut icons = self.icons.borrow_mut();
        icons
            .entry(key.clone())
            .or_insert_with(|| {
                let path = match &item.icon {
                    Some(path) => Some(std::path::PathBuf::from(path)),
                    None => find_icon(&key),
                };
                path.and_then(|p| load_png(&p)).map(Rc::new)
            })
            .clone()
    }

    fn paint(
        &self,
        renderer: &mut GlesRenderer,
        shown: &[NoticeItem],
        more: usize,
        badge: f64,
        scale: f64,
    ) -> anyhow::Result<TextureBuffer<GlesTexture>> {
        let tile = badge + PAD * 2.;
        let font = FontDescription::from_string(&format!("sans bold {}px", (badge * 0.7).round()));

        // Measure the "+N" text first, if any.
        let more_text = (more > 0).then(|| format!("+{more}"));
        let more_w = match &more_text {
            Some(text) => {
                let probe = ImageSurface::create(cairo::Format::ARgb32, 1, 1)?;
                let cr = cairo::Context::new(&probe)?;
                let layout = pangocairo::functions::create_layout(&cr);
                layout.set_font_description(Some(&font));
                layout.set_text(text);
                let (w, _) = layout.pixel_size();
                (f64::from(w) + PAD * 4.).max(tile)
            }
            None => 0.,
        };

        let count = shown.len() as f64;
        let mut width = count * tile + (count - 1.).max(0.) * GAP;
        if more_text.is_some() {
            width += GAP + more_w;
        }
        let height = tile;
        let px_w = (width * scale).ceil() as i32;
        let px_h = (height * scale).ceil() as i32;

        let surface = ImageSurface::create(cairo::Format::ARgb32, px_w, px_h)?;
        {
            let cr = cairo::Context::new(&surface)?;
            cr.scale(scale, scale);

            let mut x = 0.;
            for item in shown {
                draw_tile(&cr, x, tile, item.priority == NoticePriority::Urgent)?;
                match self.icon(item) {
                    Some(icon) => draw_icon(&cr, &icon, x + PAD, PAD, badge)?,
                    None => draw_text(&cr, &font, &letter_for(item).to_string(), x, tile, tile)?,
                }
                x += tile + GAP;
            }
            if let Some(text) = &more_text {
                draw_tile_w(&cr, x, more_w, tile, false)?;
                draw_text(&cr, &font, text, x, more_w, tile)?;
            }
        }

        let data = surface.take_data()?;
        Ok(TextureBuffer::from_memory(
            renderer,
            &data,
            Fourcc::Argb8888,
            (px_w, px_h),
            false,
            scale,
            Transform::Normal,
            Vec::new(),
        )?)
    }
}

fn draw_tile(cr: &cairo::Context, x: f64, tile: f64, urgent: bool) -> anyhow::Result<()> {
    draw_tile_w(cr, x, tile, tile, urgent)
}

/// A dark rounded tile with a light edge, visible on any background. Urgent tiles get a thick
/// edge, so they differ by shape as well as by place.
fn draw_tile_w(cr: &cairo::Context, x: f64, w: f64, h: f64, urgent: bool) -> anyhow::Result<()> {
    let edge = if urgent { 2.5 } else { 1. };
    let r = (h / 4.).min(6.);
    let (x0, y0, x1, y1) = (x + edge / 2., edge / 2., x + w - edge / 2., h - edge / 2.);
    cr.new_sub_path();
    cr.arc(x1 - r, y0 + r, r, -std::f64::consts::FRAC_PI_2, 0.);
    cr.arc(x1 - r, y1 - r, r, 0., std::f64::consts::FRAC_PI_2);
    cr.arc(
        x0 + r,
        y1 - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x0 + r,
        y0 + r,
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.close_path();
    cr.set_source_rgba(0.08, 0.08, 0.08, 0.92);
    cr.fill_preserve()?;
    if urgent {
        cr.set_source_rgb(1., 0.8, 0.);
    } else {
        cr.set_source_rgb(0.95, 0.95, 0.95);
    }
    cr.set_line_width(edge);
    cr.stroke()?;
    Ok(())
}

fn draw_icon(
    cr: &cairo::Context,
    icon: &IconImage,
    x: f64,
    y: f64,
    size: f64,
) -> anyhow::Result<()> {
    let stride = cairo::Format::ARgb32.stride_for_width(icon.width)?;
    let mut data = vec![0u8; stride as usize * icon.height as usize];
    let row = icon.width as usize * 4;
    for (dst, src) in data
        .chunks_exact_mut(stride as usize)
        .zip(icon.data.chunks_exact(row))
    {
        dst[..row].copy_from_slice(src);
    }
    let image = ImageSurface::create_for_data(
        data,
        cairo::Format::ARgb32,
        icon.width as i32,
        icon.height as i32,
        stride,
    )?;
    let longest = f64::from(icon.width.max(icon.height));
    cr.save()?;
    cr.translate(x, y);
    cr.scale(size / longest, size / longest);
    cr.set_source_surface(&image, 0., 0.)?;
    cr.source().set_filter(cairo::Filter::Good);
    cr.paint()?;
    cr.restore()?;
    Ok(())
}

fn draw_text(
    cr: &cairo::Context,
    font: &FontDescription,
    text: &str,
    x: f64,
    w: f64,
    h: f64,
) -> anyhow::Result<()> {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(font));
    layout.set_text(text);
    let (tw, th) = layout.pixel_size();
    cr.move_to(x + (w - f64::from(tw)) / 2., (h - f64::from(th)) / 2.);
    cr.set_source_rgb(1., 1., 1.);
    pangocairo::functions::show_layout(cr, &layout);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_sits_under_the_pointer_and_inside_the_output() {
        let output = Size::from((1920., 1080.));
        let strip = Size::from((60., 20.));
        let at = |x, y| strip_location(Point::from((x, y)), strip, output, 40.);
        assert_eq!(at(500., 300.), Point::from((470., 340.)));
        // Near the bottom it goes above the pointer.
        assert_eq!(at(500., 1050.), Point::from((470., 990.)));
        // At the side edges it stays on the output.
        assert_eq!(at(5., 300.), Point::from((0., 340.)));
        assert_eq!(at(1915., 300.), Point::from((1860., 340.)));
    }
}
