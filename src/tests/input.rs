//! Synthetic keyboard, wheel and pointer motion events for driving `State::process_input_event`
//! from tests.

use smithay::backend::input::{
    Axis, AxisRelativeDirection, AxisSource, Event, InputBackend, InputEvent, KeyState,
    KeyboardKeyEvent, PointerAxisEvent, PointerMotionEvent, UnusedEvent,
};
use smithay::backend::winit::WinitVirtualDevice;
use smithay::input::keyboard::Keycode;

use super::Fixture;

/// Input backend that only produces the events below.
pub struct TestInput;

pub struct TestKeyEvent {
    key_code: Keycode,
    state: KeyState,
}

pub struct TestAxisEvent {
    vertical_v120: f64,
}

impl Event<TestInput> for TestKeyEvent {
    fn time(&self) -> u64 {
        0
    }

    fn device(&self) -> WinitVirtualDevice {
        WinitVirtualDevice
    }
}

impl KeyboardKeyEvent<TestInput> for TestKeyEvent {
    fn key_code(&self) -> Keycode {
        self.key_code
    }

    fn state(&self) -> KeyState {
        self.state
    }

    fn count(&self) -> u32 {
        1
    }
}

impl Event<TestInput> for TestAxisEvent {
    fn time(&self) -> u64 {
        0
    }

    fn device(&self) -> WinitVirtualDevice {
        WinitVirtualDevice
    }
}

impl PointerAxisEvent<TestInput> for TestAxisEvent {
    fn amount(&self, _axis: Axis) -> Option<f64> {
        None
    }

    fn amount_v120(&self, axis: Axis) -> Option<f64> {
        Some(match axis {
            Axis::Horizontal => 0.,
            Axis::Vertical => self.vertical_v120,
        })
    }

    fn source(&self) -> AxisSource {
        AxisSource::Wheel
    }

    fn relative_direction(&self, _axis: Axis) -> AxisRelativeDirection {
        AxisRelativeDirection::Identical
    }
}

pub struct TestMotionEvent {
    delta: (f64, f64),
}

impl Event<TestInput> for TestMotionEvent {
    fn time(&self) -> u64 {
        0
    }

    fn device(&self) -> WinitVirtualDevice {
        WinitVirtualDevice
    }
}

impl PointerMotionEvent<TestInput> for TestMotionEvent {
    fn delta_x(&self) -> f64 {
        self.delta.0
    }

    fn delta_y(&self) -> f64 {
        self.delta.1
    }

    fn delta_x_unaccel(&self) -> f64 {
        self.delta.0
    }

    fn delta_y_unaccel(&self) -> f64 {
        self.delta.1
    }
}

impl InputBackend for TestInput {
    type Device = WinitVirtualDevice;
    type KeyboardKeyEvent = TestKeyEvent;
    type PointerAxisEvent = TestAxisEvent;
    type PointerButtonEvent = UnusedEvent;
    type PointerMotionEvent = TestMotionEvent;
    type PointerMotionAbsoluteEvent = UnusedEvent;

    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;

    type TouchDownEvent = UnusedEvent;
    type TouchUpEvent = UnusedEvent;
    type TouchMotionEvent = UnusedEvent;
    type TouchCancelEvent = UnusedEvent;
    type TouchFrameEvent = UnusedEvent;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;

    type SwitchToggleEvent = UnusedEvent;

    type SpecialEvent = UnusedEvent;
}

/// Linux evdev key codes (`input-event-codes.h`) used by the tests.
pub mod evdev {
    pub const ESC: u32 = 1;
    pub const KEY_1: u32 = 2;
    pub const EQUAL: u32 = 13;
    pub const Q: u32 = 16;
    pub const T: u32 = 20;
    pub const LEFT_CTRL: u32 = 29;
    pub const LEFT_SHIFT: u32 = 42;
    pub const LEFT_ALT: u32 = 56;
    pub const CAPS_LOCK: u32 = 58;
    pub const NUMLOCK: u32 = 69;
    pub const SCROLLLOCK: u32 = 70;
    pub const LEFT: u32 = 105;
    pub const LEFT_META: u32 = 125;
}

/// The XKB keycode (evdev code + 8) the compositor sees for an evdev key.
pub fn xkb_keycode(evdev: u32) -> Keycode {
    Keycode::from(evdev + 8)
}

impl Fixture {
    fn key_event(&mut self, evdev: u32, state: KeyState) {
        let event = TestKeyEvent {
            key_code: xkb_keycode(evdev),
            state,
        };
        self.niri_state()
            .process_input_event::<TestInput>(InputEvent::Keyboard { event });
    }

    /// Presses a key, given as an evdev key code.
    pub fn press_key(&mut self, evdev: u32) {
        self.key_event(evdev, KeyState::Pressed);
    }

    /// Releases a key, given as an evdev key code.
    pub fn release_key(&mut self, evdev: u32) {
        self.key_event(evdev, KeyState::Released);
    }

    /// Moves the mouse.
    pub fn move_mouse(&mut self, dx: f64, dy: f64) {
        self.niri_state()
            .process_input_event::<TestInput>(InputEvent::PointerMotion {
                event: TestMotionEvent { delta: (dx, dy) },
            });
    }

    /// Scrolls the mouse wheel up by one notch.
    pub fn wheel_up(&mut self) {
        self.wheel_up_ticks(1);
    }

    /// One wheel event that scrolls up by several notches at once.
    pub fn wheel_up_ticks(&mut self, ticks: u8) {
        self.niri_state()
            .process_input_event::<TestInput>(InputEvent::PointerAxis {
                event: TestAxisEvent {
                    vertical_v120: -120. * f64::from(ticks),
                },
            });
    }
}
