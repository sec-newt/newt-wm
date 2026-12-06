use knuffel::errors::DecodeError;

use crate::utils::MergeWith;
use crate::FloatOrInt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub step: f64,
    pub max: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            step: 1.0,
            max: 10.0,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct ZoomPart {
    #[knuffel(child, unwrap(argument))]
    pub step: Option<ZoomStep>,
    #[knuffel(child, unwrap(argument))]
    pub max: Option<FloatOrInt<1, 100>>,
}

impl MergeWith<ZoomPart> for Zoom {
    fn merge_with(&mut self, part: &ZoomPart) {
        if let Some(step) = part.step {
            self.step = step.0;
        }
        merge!((self, part), max);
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
