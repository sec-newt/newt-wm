use knuffel::errors::DecodeError;

use crate::utils::MergeWith;
use crate::FloatOrInt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub step: f64,
    pub max: f64,
    /// After a mouse click, how long the view ignores requests to pan to a caret or focused
    /// control (and so doesn't move the pointer). What was clicked is already under the pointer.
    /// 0 turns the pause off.
    pub click_pause_ms: u32,
    /// Whether the view pans to the text caret and the focused control at all.
    pub follow: bool,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            step: 1.0,
            max: 10.0,
            click_pause_ms: 500,
            follow: true,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct ZoomPart {
    #[knuffel(child, unwrap(argument))]
    pub step: Option<ZoomStep>,
    #[knuffel(child, unwrap(argument))]
    pub max: Option<FloatOrInt<1, 100>>,
    #[knuffel(child, unwrap(argument))]
    pub click_pause_ms: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub follow: Option<bool>,
}

impl MergeWith<ZoomPart> for Zoom {
    fn merge_with(&mut self, part: &ZoomPart) {
        if let Some(step) = part.step {
            self.step = step.0;
        }
        merge!((self, part), max);
        if let Some(ms) = part.click_pause_ms {
            self.click_pause_ms = ms;
        }
        if let Some(follow) = part.follow {
            self.follow = follow;
        }
    }
}

/// Zoom step: a finite number in the half-open range `(0, 10]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomStep(pub f64);

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for ZoomStep {
    fn type_check(
        type_name: &Option<knuffel::span::Spanned<knuffel::ast::TypeName, S>>,
        ctx: &mut knuffel::decode::Context<S>,
    ) {
        <FloatOrInt<0, 10> as knuffel::DecodeScalar<S>>::type_check(type_name, ctx);
    }

    fn raw_decode(
        val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let FloatOrInt(v) = <FloatOrInt<0, 10> as knuffel::DecodeScalar<S>>::raw_decode(val, ctx)?;
        if v.is_finite() && v > 0. {
            Ok(Self(v))
        } else {
            ctx.emit_error(DecodeError::conversion(
                val,
                "value must be greater than 0 and at most 10",
            ));
            Ok(Self(Zoom::default().step))
        }
    }
}
