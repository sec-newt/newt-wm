use crate::appearance::{Color, WorkspaceShadow, WorkspaceShadowPart, DEFAULT_BACKDROP_COLOR};
use crate::utils::{Flag, MergeWith};
use crate::FloatOrInt;

#[derive(knuffel::Decode, Debug, Clone, PartialEq, Eq)]
pub struct SpawnAtStartup {
    #[knuffel(arguments)]
    pub command: Vec<String>,
}

#[derive(knuffel::Decode, Debug, Clone, PartialEq, Eq)]
pub struct SpawnShAtStartup {
    #[knuffel(argument)]
    pub command: String,
}

#[derive(Debug, PartialEq)]
pub struct Cursor {
    pub xcursor_theme: String,
    pub xcursor_size: u8,
    pub hide_when_typing: bool,
    pub hide_after_inactive_ms: Option<u32>,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            xcursor_theme: String::from("default"),
            xcursor_size: 24,
            hide_when_typing: false,
            hide_after_inactive_ms: None,
        }
    }
}

#[derive(knuffel::Decode, Debug, PartialEq)]
pub struct CursorPart {
    #[knuffel(child, unwrap(argument))]
    pub xcursor_theme: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub xcursor_size: Option<u8>,
    #[knuffel(child)]
    pub hide_when_typing: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub hide_after_inactive_ms: Option<u32>,
}

impl MergeWith<CursorPart> for Cursor {
    fn merge_with(&mut self, part: &CursorPart) {
        merge_clone!((self, part), xcursor_theme, xcursor_size);
        merge!((self, part), hide_when_typing);
        merge_clone_opt!((self, part), hide_after_inactive_ms);
    }
}

#[derive(knuffel::Decode, Debug, Clone, PartialEq)]
pub struct ScreenshotPath(#[knuffel(argument)] pub Option<String>);

impl Default for ScreenshotPath {
    fn default() -> Self {
        Self(Some(String::from(
            "~/Pictures/Screenshots/Screenshot from %Y-%m-%d %H-%M-%S.png",
        )))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyOverlay {
    pub skip_at_startup: bool,
    pub hide_not_bound: bool,
    /// Text size in logical pixels.
    pub text_size: u8,
}

impl Default for HotkeyOverlay {
    fn default() -> Self {
        Self {
            skip_at_startup: false,
            hide_not_bound: false,
            text_size: 14,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyOverlayPart {
    #[knuffel(child)]
    pub skip_at_startup: Option<Flag>,
    #[knuffel(child)]
    pub hide_not_bound: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub text_size: Option<HotkeyOverlayTextSize>,
}

/// Hotkey overlay text size: 8 to 72 logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyOverlayTextSize(pub u8);

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for HotkeyOverlayTextSize {
    fn type_check(
        type_name: &Option<knuffel::span::Spanned<knuffel::ast::TypeName, S>>,
        ctx: &mut knuffel::decode::Context<S>,
    ) {
        <u8 as knuffel::DecodeScalar<S>>::type_check(type_name, ctx);
    }

    fn raw_decode(
        val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, knuffel::errors::DecodeError<S>> {
        let v = <u8 as knuffel::DecodeScalar<S>>::raw_decode(val, ctx)?;
        if (8..=72).contains(&v) {
            Ok(Self(v))
        } else {
            ctx.emit_error(knuffel::errors::DecodeError::conversion(
                val,
                "text-size must be between 8 and 72",
            ));
            Ok(Self(HotkeyOverlay::default().text_size))
        }
    }
}

impl MergeWith<HotkeyOverlayPart> for HotkeyOverlay {
    fn merge_with(&mut self, part: &HotkeyOverlayPart) {
        merge!((self, part), skip_at_startup, hide_not_bound);
        if let Some(size) = part.text_size {
            self.text_size = size.0;
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ConfigNotification {
    pub disable_failed: bool,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ConfigNotificationPart {
    #[knuffel(child)]
    pub disable_failed: Option<Flag>,
}

impl MergeWith<ConfigNotificationPart> for ConfigNotification {
    fn merge_with(&mut self, part: &ConfigNotificationPart) {
        merge!((self, part), disable_failed);
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Clipboard {
    pub disable_primary: bool,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardPart {
    #[knuffel(child)]
    pub disable_primary: Option<Flag>,
}

impl MergeWith<ClipboardPart> for Clipboard {
    fn merge_with(&mut self, part: &ClipboardPart) {
        merge!((self, part), disable_primary);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overview {
    pub zoom: f64,
    pub backdrop_color: Color,
    pub workspace_shadow: WorkspaceShadow,
}

impl Default for Overview {
    fn default() -> Self {
        Self {
            zoom: 0.5,
            backdrop_color: DEFAULT_BACKDROP_COLOR,
            workspace_shadow: WorkspaceShadow::default(),
        }
    }
}

#[derive(knuffel::Decode, Debug, Clone, Copy, PartialEq)]
pub struct OverviewPart {
    #[knuffel(child, unwrap(argument))]
    pub zoom: Option<FloatOrInt<0, 1>>,
    #[knuffel(child)]
    pub backdrop_color: Option<Color>,
    #[knuffel(child)]
    pub workspace_shadow: Option<WorkspaceShadowPart>,
}

impl MergeWith<OverviewPart> for Overview {
    fn merge_with(&mut self, part: &OverviewPart) {
        merge!((self, part), zoom, workspace_shadow);
        merge_clone!((self, part), backdrop_color);
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq, Eq)]
pub struct Environment(#[knuffel(children)] pub Vec<EnvironmentVariable>);

#[derive(knuffel::Decode, Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentVariable {
    #[knuffel(node_name)]
    pub name: String,
    #[knuffel(argument)]
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XwaylandSatellite {
    pub off: bool,
    pub path: String,
}

impl Default for XwaylandSatellite {
    fn default() -> Self {
        Self {
            off: false,
            path: String::from("xwayland-satellite"),
        }
    }
}

#[derive(knuffel::Decode, Debug, Clone, PartialEq, Eq)]
pub struct XwaylandSatellitePart {
    #[knuffel(child)]
    pub off: bool,
    #[knuffel(child)]
    pub on: bool,
    #[knuffel(child, unwrap(argument))]
    pub path: Option<String>,
}

impl MergeWith<XwaylandSatellitePart> for XwaylandSatellite {
    fn merge_with(&mut self, part: &XwaylandSatellitePart) {
        self.off |= part.off;
        if part.on {
            self.off = false;
        }

        merge_clone!((self, part), path);
    }
}

/// Look of the ring that `locate-pointer` draws around the cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocatePointer {
    pub color: Color,
    /// Radius the ring starts at, in logical pixels.
    pub size: f64,
}

impl Default for LocatePointer {
    fn default() -> Self {
        Self {
            color: Color::new_unpremul(1.0, 0.85, 0.0, 1.0),
            size: 250.,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct LocatePointerPart {
    #[knuffel(child)]
    pub color: Option<Color>,
    #[knuffel(child, unwrap(argument))]
    pub size: Option<FloatOrInt<50, 2000>>,
}

impl MergeWith<LocatePointerPart> for LocatePointer {
    fn merge_with(&mut self, part: &LocatePointerPart) {
        merge!((self, part), size);
        merge_clone!((self, part), color);
    }
}

/// An outline around the focused control (button, field, menu item), like ZoomText's focus
/// enhancement. `newt-caret` reports where the control is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusHighlight {
    pub off: bool,
    pub shape: FocusHighlightShape,
    pub color: Color,
    /// Line thickness in logical pixels (outline and underline).
    pub width: f64,
    /// Gap between the control and the highlight, in logical pixels.
    pub padding: f64,
    /// Only show it while the output is zoomed in.
    pub only_when_zoomed: bool,
    /// Hide it when the mouse moves, until focus moves with the keyboard again.
    pub keyboard_only: bool,
    /// When zoomed in, pan the view to the focused control.
    pub zoom_follow: bool,
}

impl Default for FocusHighlight {
    fn default() -> Self {
        Self {
            off: false,
            shape: FocusHighlightShape::Outline,
            color: Color::from_rgba8_unpremul(0xff, 0xb3, 0x40, 0xff),
            width: 4.,
            padding: 3.,
            only_when_zoomed: false,
            keyboard_only: false,
            zoom_follow: true,
        }
    }
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FocusHighlightShape {
    /// A frame around the control.
    #[default]
    Outline,
    /// A bar under the control.
    Underline,
    /// A see-through block over the control.
    Block,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct FocusHighlightPart {
    #[knuffel(child)]
    pub off: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub shape: Option<FocusHighlightShape>,
    #[knuffel(child)]
    pub color: Option<Color>,
    #[knuffel(child, unwrap(argument))]
    pub width: Option<FloatOrInt<1, 32>>,
    #[knuffel(child, unwrap(argument))]
    pub padding: Option<FloatOrInt<0, 64>>,
    #[knuffel(child)]
    pub only_when_zoomed: Option<Flag>,
    #[knuffel(child)]
    pub keyboard_only: Option<Flag>,
    #[knuffel(child)]
    pub zoom_follow: Option<Flag>,
}

impl MergeWith<FocusHighlightPart> for FocusHighlight {
    fn merge_with(&mut self, part: &FocusHighlightPart) {
        merge!(
            (self, part),
            off,
            width,
            padding,
            only_when_zoomed,
            keyboard_only,
            zoom_follow,
        );
        merge_clone!((self, part), shape, color);
    }
}

/// A glowing trail behind the pointer while it moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerTrail {
    pub off: bool,
    pub style: PointerTrailStyle,
    /// Color at the pointer.
    pub color: Color,
    /// Color the trail fades into at its far end.
    pub tail_color: Color,
    /// Thickness at the pointer, in logical pixels.
    pub width: f64,
    /// How long a point of the trail stays before it is gone, in milliseconds. `None` uses the
    /// style's own length.
    pub length_ms: Option<u32>,
}

impl Default for PointerTrail {
    fn default() -> Self {
        Self {
            off: false,
            style: PointerTrailStyle::Comet,
            color: Color::from_rgba8_unpremul(0x00, 0xf0, 0xff, 0xff),
            tail_color: Color::from_rgba8_unpremul(0xff, 0x2b, 0xd6, 0xff),
            width: 9.,
            length_ms: None,
        }
    }
}

impl PointerTrail {
    /// How long the trail lasts, in milliseconds.
    pub fn length_ms(&self) -> u32 {
        self.length_ms.unwrap_or(match self.style {
            PointerTrailStyle::Comet => 320,
            PointerTrailStyle::Ribbon => 500,
            PointerTrailStyle::LightCycle => 600,
        })
    }
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PointerTrailStyle {
    /// Thick at the pointer, tapering to nothing.
    #[default]
    Comet,
    /// The same width end to end, following the exact path.
    Ribbon,
    /// Straight runs and square turns, like a light-cycle wall.
    LightCycle,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct PointerTrailPart {
    #[knuffel(child)]
    pub off: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub style: Option<PointerTrailStyle>,
    #[knuffel(child)]
    pub color: Option<Color>,
    #[knuffel(child)]
    pub tail_color: Option<Color>,
    #[knuffel(child, unwrap(argument))]
    pub width: Option<FloatOrInt<1, 64>>,
    #[knuffel(child, unwrap(argument))]
    pub length_ms: Option<u32>,
}

impl MergeWith<PointerTrailPart> for PointerTrail {
    fn merge_with(&mut self, part: &PointerTrailPart) {
        merge!((self, part), off, width);
        merge_clone!((self, part), style, color, tail_color);
        if let Some(ms) = part.length_ms {
            self.length_ms = Some(ms.clamp(50, 5000));
        }
    }
}

/// Newt Notice: attention badges drawn under the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub off: bool,
    /// Badge size in logical pixels; it grows with zoom, like the cursor.
    pub badge_size: f64,
    /// Gap from the pointer tip down to the badges, in logical pixels.
    pub offset: f64,
    /// Badges shown before the rest are summed up as "+N".
    pub max_visible: u8,
    /// How long a window must stay focused before its normal and low badges clear.
    pub dwell_ms: u32,
    /// How long a low-priority badge stays.
    pub low_expire_secs: u32,
    pub no_sound: bool,
    /// Program that plays a sound file given as its last argument.
    pub sound_command: String,
    pub sound_urgent: String,
    pub sound_normal: String,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            off: false,
            badge_size: 16.,
            offset: 40.,
            max_visible: 3,
            dwell_ms: 2000,
            low_expire_secs: 600,
            no_sound: false,
            sound_command: String::from("pw-play"),
            sound_urgent: String::from("/usr/share/sounds/freedesktop/stereo/dialog-warning.oga"),
            sound_normal: String::from("/usr/share/sounds/freedesktop/stereo/message.oga"),
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct NoticePart {
    #[knuffel(child)]
    pub off: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub badge_size: Option<FloatOrInt<8, 256>>,
    #[knuffel(child, unwrap(argument))]
    pub offset: Option<FloatOrInt<0, 500>>,
    #[knuffel(child, unwrap(argument))]
    pub max_visible: Option<u8>,
    #[knuffel(child, unwrap(argument))]
    pub dwell_ms: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub low_expire_secs: Option<u32>,
    #[knuffel(child)]
    pub no_sound: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub sound_command: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub sound_urgent: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub sound_normal: Option<String>,
}

impl MergeWith<NoticePart> for Notice {
    fn merge_with(&mut self, part: &NoticePart) {
        merge!((self, part), off, badge_size, offset, no_sound);
        merge_clone!(
            (self, part),
            max_visible,
            dwell_ms,
            low_expire_secs,
            sound_command,
            sound_urgent,
            sound_normal,
        );
    }
}
