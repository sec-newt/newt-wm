//! Keybinding modes: named sets of binds toggled with `enter-mode` / `exit-mode`.

use smithay::input::keyboard::Keysym;
use tracing::warn;

use crate::input::{mods_with_finger_scroll_binds, mods_with_mouse_binds, mods_with_wheel_binds};
use crate::niri::State;

/// The mode that is currently on.
///
/// `Niri::active_mode` holds this. [`State::enter_mode`] and [`State::exit_mode`] are the only
/// code that writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveMode {
    pub name: String,
}

/// Whether the keysym is a modifier (or lock) key.
///
/// Pressing one of these alone is never a mode catchall, since it is the first half of a chord
/// like `Shift+Left`.
pub fn is_modifier_keysym(sym: Keysym) -> bool {
    matches!(
        sym,
        Keysym::Shift_L
            | Keysym::Shift_R
            | Keysym::Control_L
            | Keysym::Control_R
            | Keysym::Alt_L
            | Keysym::Alt_R
            | Keysym::Super_L
            | Keysym::Super_R
            | Keysym::Meta_L
            | Keysym::Meta_R
            | Keysym::Hyper_L
            | Keysym::Hyper_R
            | Keysym::ISO_Level3_Shift
            | Keysym::ISO_Level5_Shift
            | Keysym::Caps_Lock
    )
}

impl State {
    /// Turns the named mode on, replacing any active mode.
    ///
    /// An unknown name does nothing.
    pub fn enter_mode(&mut self, name: &str) {
        if self.niri.config.borrow().find_mode(name).is_none() {
            warn!("enter-mode: no mode named `{name}`");
            return;
        }

        self.niri.active_mode = Some(ActiveMode {
            name: name.to_owned(),
        });
        self.update_mods_with_binds();
    }

    /// Turns the active mode off. Does nothing if no mode is on.
    pub fn exit_mode(&mut self) {
        self.niri.active_mode = None;
        self.update_mods_with_binds();
    }

    /// Recomputes which modifier sets have live mouse, wheel and touchpad-scroll binds.
    ///
    /// These depend on the active mode, so they change whenever it does.
    fn update_mods_with_binds(&mut self) {
        let config = self.niri.config.borrow();
        let mod_key = self.backend.mod_key(&config);
        let active = self.niri.active_mode.as_ref();
        let mouse = mods_with_mouse_binds(mod_key, &config, active);
        let wheel = mods_with_wheel_binds(mod_key, &config, active);
        let finger_scroll = mods_with_finger_scroll_binds(mod_key, &config, active);
        drop(config);
        self.niri.mods_with_mouse_binds = mouse;
        self.niri.mods_with_wheel_binds = wheel;
        self.niri.mods_with_finger_scroll_binds = finger_scroll;
    }
}
