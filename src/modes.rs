//! Keybinding modes: named sets of binds toggled with `enter-mode` / `exit-mode`.

use niri_config::binds::{Modifiers, Trigger};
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
            | Keysym::ISO_Level3_Latch
            | Keysym::ISO_Level3_Lock
            | Keysym::ISO_Level5_Shift
            | Keysym::ISO_Level5_Latch
            | Keysym::ISO_Level5_Lock
            | Keysym::Caps_Lock
            | Keysym::Shift_Lock
            | Keysym::Num_Lock
            | Keysym::Scroll_Lock
            | Keysym::ISO_Next_Group
            | Keysym::ISO_Prev_Group
            | Keysym::ISO_Level2_Latch
            | Keysym::ISO_Group_Shift // also Mode_switch: same keysym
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
        // The screenshot UI owns the keyboard and Escape there cancels it, so a mode entered now
        // (e.g. over IPC) could not be left with Escape.
        if self.niri.screenshot_ui.is_open() {
            warn!("enter-mode: ignored while the screenshot UI is open");
            return;
        }

        self.niri.active_mode = Some(ActiveMode {
            name: name.to_owned(),
        });
        self.niri.mode_epoch = self.niri.mode_epoch.wrapping_add(1);
        self.update_mods_with_binds();
        self.apply_mode_visuals();
    }

    /// Whether the active mode itself binds any of these triggers with exactly these modifiers.
    ///
    /// Used to let a mode's own scroll binds win over the overview's built-in scrolling.
    pub fn mode_binds_any(&self, triggers: &[Trigger], modifiers: Modifiers) -> bool {
        let Some(active) = &self.niri.active_mode else {
            return false;
        };
        let config = self.niri.config.borrow();
        config.find_mode(&active.name).is_some_and(|mode| {
            mode.binds
                .iter()
                .any(|b| b.key.modifiers == modifiers && triggers.contains(&b.key.trigger))
        })
    }

    /// Turns the active mode off. Does nothing if no mode is on.
    pub fn exit_mode(&mut self) {
        if self.niri.active_mode.take().is_some() {
            self.niri.mode_epoch = self.niri.mode_epoch.wrapping_add(1);
        }
        self.update_mods_with_binds();
        self.apply_mode_visuals();
    }

    /// Re-applies the active mode after a config reload.
    ///
    /// Exits the mode if the new config no longer has it, otherwise picks up its new colour.
    pub fn refresh_mode_after_reload(&mut self) {
        let Some(active) = &self.niri.active_mode else {
            return;
        };
        let exists = self.niri.config.borrow().find_mode(&active.name).is_some();
        if exists {
            self.apply_mode_visuals();
        } else {
            self.exit_mode();
        }
    }

    /// Pushes the active mode's colour to the layout, updates IPC and queues a redraw.
    fn apply_mode_visuals(&mut self) {
        let color = self.niri.active_mode.as_ref().and_then(|active| {
            let config = self.niri.config.borrow();
            config.find_mode(&active.name).and_then(|mode| mode.color)
        });
        self.niri.layout.set_mode_color(color);
        self.ipc_refresh_mode();
        self.niri.queue_redraw_all();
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
