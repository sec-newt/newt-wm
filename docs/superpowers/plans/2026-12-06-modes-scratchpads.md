# newt-wm Plan 3: Modes, Minimize and Scratchpads — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:**
- **Modes:** keyboard layers reached with one chord. While a mode is on, bare keys do things, and the
  focus ring turns the mode's colour. This replaces the owner's Hyprland submaps WINDOW, LAUNCH and
  A11Y.
- **Real minimize:** a minimized window leaves the screen while its app keeps running. Any of
  these minimizes it:
  - a keybind
  - the app's own minimize button (xdg-shell)
  - a taskbar (wlr-foreign-toplevel)

  It comes back with a keybind, by picking it in Alt+Tab, or by a taskbar click. The window rule
  `open-minimized` starts an app in the background. Hyprland could do none of this, and niri
  ignores minimize requests today.
- **Scratchpads:** named sets of hidden windows that can be summoned as floating windows over the
  focused monitor and sent away again. The owner keeps two: "magic" and a drop-down terminal.

**Architecture:**
- **Modes.**
  - They are top-level `mode "name" { … }` config nodes, each with its own `binds`. The active
    mode lives on `Niri`.
  - `make_binds_iter` swaps the general keyboard binds for the mode's binds. Pointer binds (wheel,
    mouse buttons, touchpad) keep working, so zoom never dies inside a mode.
  - A press that matches nothing exits the mode, so no key can strand you.
  - The mode colour is a runtime override in layout `Options`, carried across config reloads the
    same way Plan 2's toggles are.
  - Mode changes go out on the IPC event stream, for the planned speech daemon.
- **Hidden windows (minimize and scratchpads share this).**
  - `Layout` keeps hidden tiles outside every workspace, as `RemovedTile`s:
    - minimized ones in `minimized: Vec<MinimizedTile<W>>`, which also records the workspace
      each came from
    - scratchpad ones in `Vec<Scratchpad<W>>`
  - Showing one moves its tiles onto the active workspace as floating windows. Hiding one moves
    them back.
  - Hidden windows stay in every window iterator (with no output) so lookups, configures, IPC and
    closing all keep working.

**Tech Stack:** Rust (stable), Smithay (niri's pinned rev), knuffel (KDL config), niri's `Fixture`
and layout `Op` test harnesses.

**Spec:** The design is kept privately by the project owner. Its requirements are restated in
Global Constraints below. Plans 1 and 2 (`docs/superpowers/plans/2026-12-05-zoom.md`,
`2026-12-06-visuals.md`) are the base. Plan 2's `VisualsOverride` and `Options::*_toggled` are the
pattern for runtime overrides that survive reloads.

## Global Constraints

- Work on a branch `modes` cut from `newt`. PR target is `newt`.
- License stays GPL-3.0-or-later. Keep upstream copyright headers.
- New code goes in its own modules where possible: `src/modes.rs`, `niri-config/src/modes.rs`,
  `src/layout/hidden.rs` (minimize + scratchpads), `niri-config/src/minimize.rs`.
- **Everything is configurable or toggleable (the owner's rule).** Every behaviour below that has
  a default has a config knob.
- **Mode config.** Write it like this:
  ```kdl
  mode "window" {
      color "#39ff5a"        // focus ring + active border colour while the mode is on
      sticky                 // stay on after a bind runs; without it the mode is one-shot
      // keep-pointer-binds false  // default true: general wheel/button/touchpad binds stay live
      binds {
          Left  { focus-column-left; }
          1     exit-mode=true { move-window-to-workspace 1; }
      }
  }
  ```
  - A mode with no `color` keeps the normal focus-ring colour.
  - Mode names are unique. If a name repeats, the last definition wins.
  - Mode binds use the normal bind syntax, plus one new bind property, `exit-mode=true`. It leaves
    the mode after the action runs, even in a sticky mode.
- **Mode behaviour.**
  - `enter-mode "name"` turns a mode on. Entering a mode while another is on replaces it.
    Entering an unknown name does nothing and logs a warning. This is fail-safe, matching
    Hyprland.
  - `exit-mode` turns it off.
  - Inside a mode:
    - **Keyboard binds:** only the mode's binds apply. VT switching and the power key still
      work, because they're hardcoded.
    - **Pointer binds:** general binds whose trigger is not a keysym (wheel, mouse buttons,
      touchpad scroll) apply after the mode's binds, unless the mode has
      `keep-pointer-binds false`.
    - **Escape and Return** exit the mode, unless the mode binds them itself.
    - **Any other key press that matches no bind exits the mode and is swallowed (catchall).**
      Pressing a modifier key alone (Shift, Ctrl, Alt, Super, ISO_Level3_Shift) is never a
      catchall.
  - **One-shot vs sticky:**
    - A one-shot mode exits after any of its own binds runs.
    - A sticky mode exits only through `exit-mode=true` binds, Escape/Return, the catchall, or
      `exit-mode`.
    - Pointer pass-through binds never exit a mode.
    - A bind whose action enters another mode leaves that new mode on.
  - **Automatic exits:**
    - the screen locks
    - the active mode disappears from the config on reload
    - the MRU switcher opens (its binds take over)
- **Mode IPC.**
  - Actions `EnterMode { name: String }` and `ExitMode {}`.
  - Event `ModeChanged { mode: Option<String> }`, replicated to new event-stream clients like
    `OverviewOpenedOrClosed`.
  - `niri msg event-stream` prints it as `Mode changed: window` / `Mode changed: none`.
- **Minimize behaviour.**
  - **Ways to minimize** (all reach `Layout::minimize_window`):
    - the `minimize-window` action (optional `id=`)
    - an app's xdg-shell minimize request (`XdgShellHandler::minimize_request`, a no-op in
      smithay by default)
    - wlr-foreign-toplevel `set_minimized`
  - Minimizing hides the window. Focus moves the way closing it would. The window keeps its
    size, its tiled/floating state and its floating position.
  - **Ways to restore:**
    - `restore-minimized` restores the most recently minimized window
    - `restore-window id=N` restores a specific one
    - any activation of a minimized window restores it first: foreign-toplevel `activate` or
      `unset_minimized`, IPC `focus-window`, choosing it in the MRU switcher, and an xdg-activation
      request that niri would honour
  - **Where a restored window goes:**
    - **Default:** onto the active monitor's active workspace. A tiled window becomes a new
      column right of the active column. A floating window goes back to its floating position,
      clamped onto that output.
    - **Config `minimize { restore-to-original-workspace; }`:** back to the workspace it came
      from if that still exists (switching to it), otherwise the default.
  - It is focused after restoring.
  - Minimizing a window that is shown in a scratchpad takes it out of the scratchpad first.
  - Minimizing an already-minimized or a scratchpad-hidden window does nothing.
  - **Alt+Tab (MRU) lists minimized windows** in every scope (they restore "here"), sorted by
    focus time like the others.
  - **Window rule `open-minimized true`:** a new window maps straight into the minimized list and
    never takes focus. It wins over `open-focused`, and over `open-in-scratchpad` if both match
    (log a warning).
  - **Foreign-toplevel handles report the minimized state** (`zwlr_foreign_toplevel_handle_v1`
    state `minimized`), so taskbars like waybar's `wlr/taskbar` show it.
  - **IPC:**
    - actions `MinimizeWindow { id: Option<u64> }`, `RestoreMinimized {}`,
      `RestoreWindow { id: u64 }`
    - `niri_ipc::Window` gains `is_minimized: bool`; a minimized window has
      `workspace_id: None`
    - `niri msg windows` prints `Minimized: yes`
- **Scratchpad behaviour.**
  - Scratchpads are created on first use by name. They need no declaration, and an empty one is
    harmless.
  - `move-window-to-scratchpad "name"` (optional `id=`) puts a window in that scratchpad:
    - if the scratchpad is hidden, the window is hidden with it
    - if it is shown, the window joins it as a floating window in place
  - `toggle-scratchpad "name"`:
    - **Hidden:** show its windows as floating on the active monitor's active workspace, keep
      their last floating size and position, and focus the most recently focused one.
    - **Shown, with all its shown windows on the active workspace:** hide them all.
    - **Shown, but somewhere else** (another workspace or monitor): bring them to the active
      workspace and focus them. Scratchpads are shared across monitors.
  - A shown scratchpad window that leaves floating (`toggle-window-floating` /
    `move-window-to-tiling`) leaves the scratchpad. So does one moved to another workspace by
    action or by mouse. This is checked at hide time: windows that are no longer floating, or no
    longer present, are dropped from the scratchpad.
  - Window rule `open-in-scratchpad "name"` maps a new window straight into that scratchpad,
    hidden. This is how the drop-down terminal starts.
  - Hiding the focused window moves focus the way closing it would.
- **Scratchpad IPC.**
  - Actions `ToggleScratchpad { name: String }` and
    `MoveWindowToScratchpad { name: String, id: Option<u64> }`.
  - `niri_ipc::Window` gains `scratchpad: Option<String>`, the name of the scratchpad the window
    is in, shown or hidden. A hidden window has `workspace_id: None`.
  - `niri msg windows` prints `Scratchpad: "name"` and `(hidden)` when hidden.
- **Defaults stay upstream-like.** `resources/default-config.kdl` gets commented-out examples only
  (one mode, one scratchpad bind). The owner's real modes go in `docs/newt/black-ice.kdl`, below.
- **The owner's modes, for `docs/newt/black-ice.kdl`** (translated from his Hyprland submaps):
  - **WINDOW, entered with `Mod+D`.** Colour `#39ff5a`, sticky.
    - Arrows: focus.
    - `Shift`+arrows: move column/window.
    - `Ctrl`+arrows: `set-column-width "-80"/"+80"` and `set-window-height "-80"/"+80"`.
    - `F`: fullscreen. `Space`: toggle floating. `C`: center column.
    - `1`–`9`, `0`: `move-window-to-workspace N` with `exit-mode=true`.
  - **LAUNCH, entered with `Mod+E`.** Colour `#ff2bd6`, one-shot.
    - `T` alacritty, `G` ghostty, `B` brave-origin, `O` obsidian, `Z` zeditor, `C` t3code,
      `F` dolphin, `J` jellyfin, `S` `flatpak run com.valvesoftware.Steam`. Each is a `spawn`.
    - Use the binaries as the comments in the example say. The exact command lines aren't
      needed: it is an example file.
  - **A11Y, entered with `Mod+A`.** Colour `#ffb340`, sticky, `keep-pointer-binds true`.
    - `WheelScrollUp`/`WheelScrollDown` (bare): zoom in/out.
    - `Plus`/`Equal`: zoom in. `Minus`: zoom out.
    - `I`: `toggle-invert`. `D`: `toggle-screen-dim`.
    - `R`, `W`, `X`, `O`, `M`, `F`, `A`: `spawn-sh` of his scripts under `~/.config/hypr/scripts/`
      and `~/Scripts/Accessibility/`, named as in his Hyprland config: read-selection,
      speak-window, stop-speech, sr-read-screen, sr-read-mouse, toggle-focus-follows-mouse,
      toggle-focus-announce.
  - **Scratchpads:**
    - `Mod+S` `toggle-scratchpad "magic"`, `Mod+Shift+S` `move-window-to-scratchpad "magic"`.
    - `Mod+Ctrl+Return` `toggle-scratchpad "terminal"`, plus a window rule that sends
      `app-id="scratch-term"` there and a `spawn-at-startup` for it.
  - **Minimize:**
    - `Mod+Page_Down` `minimize-window`, `Mod+Page_Up` `restore-minimized`.
    - Add a commented `open-minimized true` window rule example (e.g. for a mail bridge
      app id) so the owner can see how background start works.
  - Before writing these, grep the existing binds in that example for collisions. Plan 2's review
    found them. Where a key collides, keep the mode/scratchpad key and note the collision in the
    task report for the owner.

## Review Focus

1. **Pressing a modifier alone inside a mode**, as the first half of `Shift+Left`. The mode must
   stay on, and `Shift+Left` must then run. Test: `modifier_press_does_not_exit_mode` (Task 1).
2. **A window closing while minimized or hidden in a scratchpad.** Apps in the tray do this.
   It must leave the layout cleanly: no panic, no ghost in `windows()`, and the invariants hold.
   Tests: `closing_hidden_scratchpad_window_removes_it` and `closing_minimized_window_removes_it`
   (Task 3).
3. **A config reload that removes or renames the active mode.** The mode must exit and the focus
   ring go back to normal. If the mode survives the reload, its new colour must apply. Test:
   `reload_without_active_mode_exits_it` (Task 2).
4. **The screen locking while a mode is on.** After unlock the normal binds work. Test:
   `locking_exits_mode` (Task 1).
5. **Restoring a minimized window whose original workspace is gone** (it was a dynamic,
   now-empty workspace that got removed). With `restore-to-original-workspace` set, the window
   still comes back, on the active workspace. Test: `restore_to_vanished_workspace_falls_back`
   (Task 3).

---

### Task 1: Mode config, state and key routing

**Files:**
- Create: `niri-config/src/modes.rs`, `src/modes.rs`, `src/tests/modes.rs`
- Modify: `niri-config/src/lib.rs` (top-level `mode` nodes → `Config::modes: Vec<Mode>`),
  `niri-config/src/binds.rs` (`Bind::exit_mode: bool`, the `exit-mode` property, actions
  `EnterMode(String)` and `ExitMode`), `niri-ipc/src/lib.rs` (the two actions),
  `src/input/mod.rs` (`make_binds_iter`, `should_intercept_key`, `handle_bind`, `do_action`),
  `src/niri.rs` (`Niri::active_mode`, exit on lock), `src/tests/mod.rs`

**Interfaces:**
- Produces (config):
  ```rust
  pub struct Mode {
      pub name: String,
      pub color: Option<Color>,
      pub sticky: bool,
      pub keep_pointer_binds: bool, // default true
      pub binds: Vec<Bind>,
  }
  ```
  `Config::modes: Vec<Mode>`, `Config::find_mode(&self, name: &str) -> Option<&Mode>`. The last
  definition of a name wins.
- Produces (state, in `src/modes.rs`):
  ```rust
  pub struct ActiveMode { pub name: String }
  impl State {
      pub fn enter_mode(&mut self, name: &str);
      pub fn exit_mode(&mut self);
  }
  ```
  - `Niri::active_mode: Option<ActiveMode>` is the state.
  - `enter_mode`/`exit_mode` are the only writers, so Task 2 can hook colour and IPC into them.
  - `exit_mode` on no mode is a no-op.
- Produces: `fn is_modifier_keysym(sym: Keysym) -> bool` in `src/modes.rs`. It covers the
  `Shift_L/R`, `Control_L/R`, `Alt_L/R`, `Super_L/R`, `Meta_L/R`, `Hyper_L/R`,
  `ISO_Level3_Shift`, `ISO_Level5_Shift` and `Caps_Lock` keysyms.

- [ ] **Step 1: Write the failing config tests** (in `niri-config/src/modes.rs` tests)
  - `parse_mode`: parses the Global Constraints example. Assert:
    - `name == "window"`, `color == Some(#39ff5a)`, `sticky`, `keep_pointer_binds`
    - 2 binds, and the second has `exit_mode == true`
  - `mode_defaults`: `mode "x" { binds { A { spawn "a"; } } }` gives `color None`,
    `!sticky`, `keep_pointer_binds`, `exit_mode == false`.
  - `last_mode_definition_wins`: two `mode "x"` nodes → `find_mode("x")` returns the second.
  - `enter_mode_action_parses`: `Mod+D { enter-mode "window"; }` parses to
    `Action::EnterMode("window".into())`.

- [ ] **Step 2: Write the failing behaviour tests** (in `src/tests/modes.rs`, using `Fixture`)
  - **How to drive keys.** Feed key presses through the same path the existing input tests use.
    If `Fixture` has no keyboard-injection helper, add `Fixture::press_key(keysym)` /
    `release_key(keysym)`. They call `State::on_keyboard` with a synthetic event, mirroring how
    `src/tests/` already fakes input.
  - **Config.** `mode "win" { sticky; color "#39ff5a"; binds { Left { focus-column-left; } 1 exit-mode=true { focus-workspace 2; } } }`
    and `mode "one" { binds { T { spawn "true"; } } }`, plus `Mod+D { enter-mode "win"; }`.
    Write the KDL multi-line: single-line nested KDL fails to parse in this codebase.
  - **Tests:**
    - `enter_and_escape`: `enter-mode win` → `active_mode == "win"`. Press Escape → `None`.
    - `mode_binds_replace_keyboard_binds`: with two windows and `win` on, bare Left moves focus.
      With no mode, bare Left is forwarded to the client and focus does not move.
    - `sticky_mode_stays_on`: press Left twice; the mode is still `win`.
    - `exit_mode_bind_exits`: press `1` → active workspace index 1 and mode `None`.
    - `one_shot_exits_after_bind`: enter `one`, press `T` → mode `None`.
    - `catchall_exits_and_swallows`: enter `win`, press `Q` → mode `None`, and the client got no
      key event. Use the client's received-keys record if the test client has one. Otherwise
      assert through `suppressed_keys` containing Q's keycode until release.
    - `modifier_press_does_not_exit_mode` *(Review Focus 1)*: enter `win`, press `Shift_L`
      → still `win`.
    - `pointer_binds_pass_through`: general `Mod+WheelScrollUp { zoom-in; }` still zooms
      inside `win` and does not exit it. With `keep-pointer-binds false` it does nothing.
    - `unknown_mode_is_ignored`: `enter-mode "nope"` → mode stays `None`.
    - `locking_exits_mode` *(Review Focus 4)*: enter `win`, lock the session the way existing
      lock tests do → mode `None`.

- [ ] **Step 3: Run them to verify they fail**

Run: `.superpowers/box "cargo test -p niri-config modes; cargo test --lib modes"`
Expected: compile errors (types and actions missing).

- [ ] **Step 4: Implement**
  - **Config.** Parse top-level `mode` nodes. Look at how `output`/`workspace` nodes are
    collected in `niri-config/src/lib.rs`. Mode binds reuse the `Bind` decoder. Add `exit_mode`
    to `Bind` (default false) and accept the `exit-mode` property next to `repeat`/`cooldown-ms`.
    Every place that constructs `Bind` literally gets `exit_mode: false`.
  - **`make_binds_iter`.** It takes the active mode. When a mode is on and the MRU is closed, it
    yields:
    1. the mode's binds
    2. if `keep_pointer_binds`, the general binds whose `key.trigger` is not
       `Trigger::Keysym(_)`
    3. the MRU binds, as before
  - **`should_intercept_key`.** On a press with no bind found while a mode is on:
    - if the keysym is a modifier → `Forward`
    - otherwise → intercept, as for a found bind, with a synthetic `Bind` whose action is
      `Action::ExitMode` (Escape and Return land here too unless the mode binds them)
  - **`handle_bind`.** Record whether the bind is one of the active mode's own binds, by matching
    `bind.key` against `mode.binds`. After `do_action`, if the same mode is still active and the
    bind was the mode's own and (`bind.exit_mode` or `!mode.sticky`), call `exit_mode()`.
  - **Exits.** On lock, call `exit_mode()` where the session lock begins. When the MRU UI opens,
    call `exit_mode()`.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `.superpowers/box "cargo test -p niri-config; cargo test --lib"`
Expected: all pass, including the existing suite.

- [ ] **Step 6: Commit**

```bash
git add niri-config niri-ipc src
git commit -m "feat(modes): config, key routing, one-shot/sticky and catchall exit"
```

### Task 2: Mode colour, reload handling and IPC event

**Files:**
- Modify: `src/layout/mod.rs` (`Options::mode_color: Option<Color>`, carried in `update_config`,
  `Layout::set_mode_color`), `src/layout/tile.rs` (or the focus-ring/border update site; the
  active colour is replaced by `mode_color`), `src/modes.rs`, `src/niri.rs` (`reload_config`),
  `niri-ipc/src/lib.rs` (`Event::ModeChanged`), `niri-ipc/src/state.rs` (`ModeState`, replicated),
  `src/ipc/server.rs` (`ipc_refresh_mode`), `src/cli` or wherever `event-stream` printing lives,
  `src/tests/modes.rs`
- Docs: `docs/wiki/Configuration:-Modes.md` (new), `docs/wiki/_Sidebar.md`,
  `docs/wiki/Configuration:-Key-Bindings.md` (the `exit-mode` property and the two actions),
  `resources/default-config.kdl` (one commented example mode)

**Interfaces:**
- Consumes: `State::enter_mode`, `State::exit_mode`, `Config::find_mode` (Task 1).
- Produces: `Layout::set_mode_color(&mut self, color: Option<Color>)`. It is a no-op when
  unchanged, and `update_config` preserves it like `dim_inactive_toggled`.
- Produces: `Event::ModeChanged { mode: Option<String> }`.

- [ ] **Step 1: Write the failing tests**
  - `mode_color_applies_and_restores`: in `src/tests/modes.rs`, enter a mode with
    `color "#39ff5a"`. Check the active tile's focus ring active colour equals it (expose a
    `#[cfg(test)]` getter on `FocusRing` if none exists). After `exit-mode`, it equals the config
    colour.
  - `mode_without_color_keeps_ring`: entering `one` (no colour) leaves the ring colour unchanged.
  - `reload_without_active_mode_exits_it` *(Review Focus 3)*:
    - enter `win`, reload a config without `win` → mode `None`, ring back to normal
    - a second case: reload with `win` recoloured → still `win`, new colour applied
  - `mode_color_survives_unrelated_reload`: enter `win`, reload the same config → colour still
    the mode's.
  - `mode_changed_event_replicates`: in `niri-ipc/src/state.rs` tests, `ModeState` applies
    `ModeChanged { mode: Some("win") }` and `replicate()` returns that event.

- [ ] **Step 2: Run them to verify they fail**

Run: `.superpowers/box "cargo test --lib modes; cargo test -p niri-ipc"`
Expected: compile errors.

- [ ] **Step 3: Implement**
  - `enter_mode`/`exit_mode` call `layout.set_mode_color` and `ipc_refresh_mode`, and queue a
    redraw.
  - The mode colour replaces the active colour of both the focus ring and the border (solid
    colour; it also overrides an active gradient). Inactive colours are untouched.
  - In `reload_config`, after the new config is in place:
    - the active mode no longer exists → `exit_mode()`
    - otherwise → re-apply its (possibly new) colour
  - `ModeState` follows `OverviewState`.
  - Docs:
    - the wiki page covers every Global Constraints mode rule, with the example
    - the Key-Bindings page gains `exit-mode=true`, `enter-mode` and `exit-mode`

- [ ] **Step 4: Run the tests to verify they pass**

Run: `.superpowers/box "cargo test -p niri-config; cargo test -p niri-ipc; cargo test --lib; cargo test -p niri-config --test wiki-parses"`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(modes): mode colour on the focus ring, reload handling, ModeChanged event, docs"
```

### Task 3: Hidden windows in the layout: minimize and scratchpads

**Files:**
- Create: `src/layout/hidden.rs`
- Modify: `src/layout/mod.rs`:
  - add the `minimized` and `scratchpads` fields
  - make these include hidden windows: `windows()`, `with_windows`, `with_windows_mut`,
    `find_window_and_output`, `find_window_and_output_mut`, `has_window`
  - make `remove_window` search the hidden tiles too
  - make `activate_window` restore a minimized window first
  - add hidden-window checks to `verify_invariants`
- Modify: `src/layout/tests.rs` (new `Op`s and tests)

**Interfaces:**
- Produces (`src/layout/hidden.rs`):
  ```rust
  pub struct MinimizedTile<W: LayoutElement> {
      removed: RemovedTile<W>,
      origin: Option<WorkspaceId>,
  }
  pub struct Scratchpad<W: LayoutElement> {
      pub name: String,
      hidden: Vec<RemovedTile<W>>,   // most recently focused last
      shown: Vec<W::Id>,
  }
  ```
- Produces (on `Layout<W>`):
  - Minimize:
    - `pub fn minimize_window(&mut self, window: Option<&W::Id>)`. `None` means the active
      window.
    - `pub fn restore_minimized(&mut self) -> Option<W::Id>`, for the most recent.
    - `pub fn restore_window(&mut self, window: &W::Id) -> bool`
    - `pub fn is_minimized(&self, window: &W::Id) -> bool`
    - `pub fn minimized_windows(&self) -> impl Iterator<Item = &W>`
  - Scratchpads:
    - `pub fn move_window_to_scratchpad(&mut self, window: Option<&W::Id>, name: &str)`
    - `pub fn toggle_scratchpad(&mut self, name: &str)`
    - `pub fn scratchpad_of(&self, window: &W::Id) -> Option<(&str, bool /* hidden */)>`
  - `Options::restore_to_original_workspace: bool`, from the Task 4 config. Default false. Until
    Task 4 adds the config, the tests set it directly.
- Hidden windows show up in the iterators with `None` for the monitor/output.

- [ ] **Step 1: Write the failing tests** (in `src/layout/tests.rs`)
  - Add these `Op`s:
    - `Op::MinimizeWindow(Option<usize>)`
    - `Op::RestoreMinimized`
    - `Op::RestoreWindow(usize)`
    - `Op::MoveWindowToScratchpad { id: Option<usize>, name: &'static str }`
    - `Op::ToggleScratchpad { name: &'static str }`

    Pick names from a small fixed set, and add every new op to the random-ops proptest strategy.
  - **Minimize tests:**
    - `minimize_hides_and_keeps_window`: add 2 windows, minimize window 2 (active) → it is on no
      workspace, `has_window(2)`, `is_minimized(2)`, and window 1 is active.
    - `restore_minimized_brings_back_tiled_here`:
      - minimize 2, switch to workspace 2, `restore_minimized` → window 2 is tiled on
        workspace 2 and active
      - with `restore_to_original_workspace` → it is on workspace 1 and workspace 1 is active
    - `restore_order_is_most_recent_first`: minimize 1 then 2; `restore_minimized` returns 2
      first.
    - `floating_restores_floating`: a floating window keeps its floating position after a round
      trip.
    - `activate_restores_minimized`: `activate_window(&2)` on a minimized 2 restores and focuses
      it.
    - `closing_minimized_window_removes_it` *(Review Focus 2)*
    - `restore_to_vanished_workspace_falls_back` *(Review Focus 5)*:
      - minimize the only window on a dynamic workspace and move away, so that workspace is
        cleaned up
      - with `restore_to_original_workspace` set, restore → the window is on the active
        workspace
    - `minimizing_hidden_window_is_noop`
  - **Scratchpad tests:**
    - `move_to_scratchpad_hides`: move window 1 → on no workspace, `has_window(1)`, and
      `scratchpad_of(1) == Some(("s", true))`.
    - `toggle_shows_floating_and_focuses`: then toggle → window 1 is floating on the active
      workspace, active, and `scratchpad_of == Some(("s", false))`.
    - `toggle_again_hides`: toggle twice → hidden again, and focus returns to window 2.
    - `move_into_shown_scratchpad_stays_visible`: show `s`, move window 2 into `s` → visible and
      floating; the next toggle hides both.
    - `tiling_a_shown_window_leaves_scratchpad`
    - `minimizing_shown_scratchpad_window_leaves_scratchpad`
    - `closing_hidden_scratchpad_window_removes_it` *(Review Focus 2)*
    - `toggle_brings_scratchpad_from_other_monitor`: with two outputs, show `s` on output 1 and
      focus output 2; toggle → its windows are on output 2's active workspace, still shown.
    - `hidden_windows_survive_output_removal`: one minimized and one scratchpad-hidden window,
      remove all outputs, add one back → both still hidden.

- [ ] **Step 2: Run them to verify they fail**

Run: `.superpowers/box "cargo test --lib layout::tests"`
Expected: compile errors.

- [ ] **Step 3: Implement**
  - **Hiding (minimize or scratchpad).**
    - `remove_tile` from its workspace using `remove_window`'s internals, without a close
      animation.
    - Minimize records the workspace id as `origin` and keeps `is_floating` as it was. A
      scratchpad marks the tile `is_floating = true`.
    - The window loses focus through the normal removal path. The floating position stays in
      the tile.
  - **Restoring a minimized window.**
    - Pick the target workspace: the active monitor's active workspace, or, with
      `restore_to_original_workspace`, `origin` if it still exists (and activate it there).
    - `add_tile` it with `ActivateWindow::Yes`. A tiled window goes in as a new column right of
      the active column, the same way a new window opens.
  - **Showing a scratchpad.** `add_tile` each hidden tile to the active workspace as floating
    (`ActivateWindow::Yes` for the last, `No` for the rest), and record the ids in `shown`.
  - **Toggling a scratchpad.** First drop from `shown` any id that is gone, no longer floating,
    or minimized. Then follow the Global Constraints rules. Bringing windows from elsewhere uses
    the existing cross-workspace `remove_tile` + `add_tile`, as `move_to_workspace` and
    `move_to_output` do.
  - Hidden tiles keep their `Tile`, so `with_windows_mut` reaches their window for configures.
    The output is `None`.
  - `verify_invariants`:
    - every window id is unique across workspaces, minimized and scratchpads
    - every `shown` id refers to a floating window present in a workspace

- [ ] **Step 4: Run the tests to verify they pass**

Run: `.superpowers/box "cargo test --lib layout"`
Expected: all pass, including the proptests.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(layout): hidden windows for minimize and named scratchpads"
```

### Task 4: Minimize wiring: actions, app and taskbar requests, Alt+Tab, open-minimized, IPC

**Files:**
- Create: `niri-config/src/minimize.rs` (`minimize { restore-to-original-workspace; }`),
  `src/tests/minimize.rs`
- Modify:
  - `niri-config/src/lib.rs`, `niri-config/src/binds.rs`: actions `MinimizeWindow { id }`,
    `RestoreMinimized`, `RestoreWindow { id }`
  - `niri-ipc/src/lib.rs`: the actions, and `Window::is_minimized: bool`
  - `niri-config/src/window_rule.rs`: `open_minimized: Option<bool>`
  - `src/window/mod.rs`: the resolved rule field
  - `src/input/mod.rs`: `do_action` arms
  - `src/handlers/xdg_shell.rs`: `minimize_request`, and the map path for `open-minimized`
  - `src/handlers/compositor.rs`: the map path for `open-minimized`
  - `src/protocols/foreign_toplevel.rs`:
    - `SetMinimized` → minimize, `UnsetMinimized` → restore
    - `Activate` on a minimized window restores it
    - the `minimized` state is sent in handle state updates
  - `src/ui/mru.rs`: thumbnails include `layout.minimized_windows()` in every scope
  - `src/layout/mod.rs`: `Options::from_config` reads `restore_to_original_workspace`
  - `src/ipc/server.rs`: `make_ipc_window` sets `is_minimized`
  - the CLI windows printer
  - `src/ui/hotkey_overlay.rs`: labels, plus listing when bound
- Docs:
  - `docs/wiki/Configuration:-Minimize.md` (new) and `_Sidebar.md`
  - the Window-Rules page: `open-minimized`
  - `resources/default-config.kdl`: commented `Mod+Page_Down` / `Mod+Page_Up` examples

**Interfaces:**
- Consumes: the Task 3 minimize methods.

- [ ] **Step 1: Write the failing tests**
  - `src/tests/minimize.rs` (Fixture):
    - `minimize_action_and_restore`:
      - `MinimizeWindow { id: None }` hides the focused window
      - its IPC window has `is_minimized` and `workspace_id == None`
      - `RestoreMinimized` brings it back focused
    - `client_minimize_request_minimizes`: the test client sends `xdg_toplevel.set_minimized`
      → the window is minimized. Add the request to the test client if it lacks one.
    - `focus_window_restores`: IPC `FocusWindow { id }` on a minimized window restores and
      focuses it.
    - `open_minimized_rule`: a window rule `match app-id="bg"` with `open-minimized true`.
      Mapping such a window leaves it minimized, and keyboard focus stays where it was.
    - `mru_lists_minimized`: open the MRU UI the way `src/ui/mru` tests do. The minimized
      window's id is among its thumbnails, and confirming it restores the window.
    - `foreign_toplevel_reports_minimized`: if the foreign-toplevel code has a testable state
      function, assert that a minimized window's state includes minimized. Otherwise, unit-test
      the state-building helper directly.
  - Config tests:
    - `parse_minimize_config`
    - `open_minimized_parses`
    - `minimize_actions_parse`
  - Hotkey overlay: `bound_minimize_actions_are_listed`.

- [ ] **Step 2: Run them to verify they fail**

Run: `.superpowers/box "cargo test --lib minimize; cargo test -p niri-config"`
Expected: compile errors.

- [ ] **Step 3: Implement** following the Files list. Every restore path goes through
  `State::focus_window`, or calls `layout.restore_window` and then focuses, so cursor warping and
  the Plan 2 focus flash behave as for any focus change.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `.superpowers/box "cargo test -p niri-config; cargo test -p niri-ipc; cargo test --lib"`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(minimize): real minimize from keys, apps and taskbars; Alt+Tab, open-minimized, IPC"
```

### Task 5: Scratchpad actions, window rule, IPC and the owner's example

**Files:**
- Modify:
  - `niri-config/src/binds.rs`: actions `ToggleScratchpad(String)` and
    `MoveWindowToScratchpad { name, id }`
  - `niri-ipc/src/lib.rs`: the actions, and `Window::scratchpad: Option<String>`
  - `niri-config/src/window_rule.rs`: `open_in_scratchpad: Option<String>`
  - `src/input/mod.rs`: `do_action` arms
  - `src/handlers/xdg_shell.rs` / `src/handlers/compositor.rs`: on map, if the resolved rule
    has `open_in_scratchpad`, call `move_window_to_scratchpad` right after `add_window`
  - `src/window/mod.rs`: the resolved-rule field
  - `src/ipc/server.rs`: `make_ipc_window` fills `scratchpad`, and hidden windows report
    `workspace_id: None`
  - `src/ipc/client.rs` or the CLI printer: `Scratchpad:` line
  - `src/ui/hotkey_overlay.rs`: `action_name` labels, plus listing when bound, the same as
    Plan 2's display aids
  - `src/tests/` (new `scratchpad.rs`)
- Docs:
  - `docs/wiki/Configuration:-Scratchpads.md` (new) and `_Sidebar.md`
  - the Window-Rules page: `open-in-scratchpad`
  - `resources/default-config.kdl`: one commented example bind
  - `docs/newt/black-ice.kdl`: the owner's three modes, two scratchpads and minimize binds from Global
    Constraints
  - `docs/newt/README.md`: hand checks for modes, minimize (including a waybar `wlr/taskbar` click) and scratchpads

**Interfaces:**
- Consumes:
  - `Layout::move_window_to_scratchpad`, `toggle_scratchpad`, `scratchpad_of` (Task 3)
  - `Config::modes` (Task 1) and the minimize config and actions (Task 4), for the example
    parse test

- [ ] **Step 1: Write the failing tests**
  - `src/tests/scratchpad.rs` (Fixture):
    - `scratchpad_round_trip`:
      - `MoveWindowToScratchpad { name: "magic", id: None }` hides the focused window
      - IPC `Window` for it has `scratchpad == Some("magic")` and `workspace_id == None`
      - `ToggleScratchpad("magic")` brings it back focused
    - `open_in_scratchpad_rule`: a window rule `match app-id="scratch"` with
      `open-in-scratchpad "terminal"`. Mapping a window with that app id leaves it hidden, and
      keyboard focus is not on it.
    - `hidden_window_can_close`: hide a window, then destroy its toplevel from the client → no
      panic, gone from IPC windows.
  - Config tests:
    - `open_in_scratchpad_parses`
    - `scratchpad_actions_parse`
  - `niri-config/tests/wiki-parses.rs`: `black_ice_example_parses` must still pass with the new
    modes and scratchpads in the example.
  - Hotkey overlay: `bound_scratchpad_actions_are_listed`.

- [ ] **Step 2: Run them to verify they fail**

Run: `.superpowers/box "cargo test --lib scratchpad; cargo test -p niri-config"`
Expected: compile errors.

- [ ] **Step 3: Implement** following the Files list. `move-window-to-scratchpad` takes the name
  as its argument and `id=` as an optional property, like `move-window-to-workspace`.

- [ ] **Step 4: Run the full suite**

Run: `.superpowers/box "cargo fmt --all -- --check; cargo clippy --all-targets 2>&1 | grep -E '^error' ; cargo test -p niri-config; cargo test -p niri-ipc; cargo test --lib; cargo test --doc"`
Expected:
- formatting is clean apart from the known `src/protocols/foreign_toplevel.rs` drift
- no clippy errors
- all tests pass

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(scratchpad): actions, open-in-scratchpad rule, IPC, docs and the Black ICE example"
```
