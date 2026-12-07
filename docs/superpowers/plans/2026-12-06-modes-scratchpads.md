# newt-wm Plan 3: Modes and Scratchpads — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:**
- **Modes:** keyboard layers reached with one chord. While a mode is on, bare keys do things, and the
  focus ring turns the mode's colour. This replaces the owner's Hyprland submaps WINDOW, LAUNCH and
  A11Y.
- **Scratchpads:** named sets of hidden windows that can be summoned as floating windows over the
  focused monitor and sent away again. "Minimize" is one of them.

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
- **Scratchpads.**
  - `Layout` keeps hidden tiles outside every workspace, as `RemovedTile`s in a
    `Vec<Scratchpad<W>>`.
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
  `src/layout/scratchpad.rs`.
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
    hidden. This covers the owner's startup/scratchpad-terminal workspaces.
  - Hiding the focused window moves focus the way closing it would.
- **Scratchpad IPC.**
  - Actions `ToggleScratchpad { name: String }` and
    `MoveWindowToScratchpad { name: String, id: Option<u64> }`.
  - `niri_ipc::Window` gains `scratchpad: Option<String>`, the name of the scratchpad the window
    is in, shown or hidden. A hidden window has `workspace_id: None`.
  - A bar counts minimized windows from `niri msg windows` / `WindowsChanged`.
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
    - `Mod+Ctrl+0` `toggle-scratchpad "startup"`.
    - `Mod+Page_Down` `move-window-to-scratchpad "minimized"`, `Mod+Page_Up`
      `toggle-scratchpad "minimized"`.
  - Before writing these, grep the existing binds in that example for collisions. Plan 2's review
    found them. Where a key collides, keep the mode/scratchpad key and note the collision in the
    task report for the owner.

## Review Focus

1. **Pressing a modifier alone inside a mode**, as the first half of `Shift+Left`. The mode must
   stay on, and `Shift+Left` must then run. Test: `modifier_press_does_not_exit_mode` (Task 1).
2. **A window closing while hidden in a scratchpad.** It must leave the layout cleanly: no panic,
   no ghost in `windows()`, and the invariants hold. Test:
   `closing_hidden_scratchpad_window_removes_it` (Task 3).
3. **A config reload that removes or renames the active mode.** The mode must exit and the focus
   ring go back to normal. If the mode survives the reload, its new colour must apply. Test:
   `reload_without_active_mode_exits_it` (Task 2).
4. **The screen locking while a mode is on.** After unlock the normal binds work. Test:
   `locking_exits_mode` (Task 1).
5. **Toggling a scratchpad shown on another monitor.** Its windows come to the focused monitor
   and are not hidden. Test: `toggle_brings_scratchpad_from_other_monitor` (Task 3).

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

### Task 3: Layout scratchpads

**Files:**
- Create: `src/layout/scratchpad.rs`
- Modify: `src/layout/mod.rs`:
  - add the `scratchpads: Vec<Scratchpad<W>>` field
  - make these include hidden windows: `windows()`, `with_windows`, `with_windows_mut`,
    `find_window_and_output`, `find_window_and_output_mut`, `has_window`
  - make `remove_window` search the hidden tiles too
  - add scratchpad checks to `verify_invariants`
- Modify: `src/layout/tests.rs` (new `Op`s and tests)

**Interfaces:**
- Produces (`src/layout/scratchpad.rs`):
  ```rust
  pub struct Scratchpad<W: LayoutElement> {
      pub name: String,
      hidden: Vec<RemovedTile<W>>,   // most recently focused last
      shown: Vec<W::Id>,
  }
  ```
- Produces (on `Layout<W>`):
  - `pub fn move_window_to_scratchpad(&mut self, window: Option<&W::Id>, name: &str)`.
    `None` means the active window.
  - `pub fn toggle_scratchpad(&mut self, name: &str)`
  - `pub fn scratchpad_of(&self, window: &W::Id) -> Option<(&str, bool /* hidden */)>`
- Hidden windows show up in the iterators with `None` for the monitor/output.

- [ ] **Step 1: Write the failing tests** (in `src/layout/tests.rs`)
  - Add `Op::MoveWindowToScratchpad { id: Option<usize>, name: &'static str }` and
    `Op::ToggleScratchpad { name: &'static str }`. Pick names from a small fixed set so the
    existing random-ops proptest also exercises them. Add both to the proptest strategy.
  - **Tests:**
    - `move_to_scratchpad_hides`: add 2 windows, move window 1 → it is not on any workspace,
      `has_window(1)` is still true, and `scratchpad_of(1) == Some(("s", true))`.
    - `toggle_shows_floating_and_focuses`: then toggle → window 1 is floating on the active
      workspace, active, and `scratchpad_of == Some(("s", false))`.
    - `toggle_again_hides`: toggle twice → hidden again, and focus returns to window 2.
    - `move_into_shown_scratchpad_stays_visible`: show `s`, move window 2 into `s` → 2 is
      floating and visible, and the next toggle hides both.
    - `tiling_a_shown_window_leaves_scratchpad`: show `s`, toggle window 1 floating→tiling,
      toggle `s` → window 1 stays tiled and `scratchpad_of(1) == None`.
    - `closing_hidden_scratchpad_window_removes_it` *(Review Focus 2)*: hide window 1, then
      `Op::CloseWindow(1)` / `remove_window` → `has_window(1)` false and invariants hold.
    - `toggle_brings_scratchpad_from_other_monitor` *(Review Focus 5)*:
      - with two outputs, show `s` on output 1, then focus output 2
      - toggle `s` → its windows are on output 2's active workspace, still shown, not hidden
    - `hidden_window_survives_output_removal`: hide a window, remove all outputs, add one back
      → the window is still hidden in `s`.

- [ ] **Step 2: Run them to verify they fail**

Run: `.superpowers/box "cargo test --lib layout::tests::scratchpad; cargo test --lib layout::tests::move_to_scratchpad"`
Expected: compile errors.

- [ ] **Step 3: Implement**
  - **Hiding.** `remove_tile` from its workspace (use `remove_window`'s internals, without the
    close animation). Mark the tile `is_floating = true` and push it to `hidden`. The window
    gets `set_activated(false)` and loses focus through the normal removal path. Its floating
    position is kept in the tile, so showing it again restores it.
  - **Showing.** `add_tile` each hidden tile to the active monitor's active workspace as floating
    (`ActivateWindow::Yes` for the last, `No` for the rest). Record the ids in `shown`.
  - **Toggling.** Before deciding what to do, drop from `shown` any id that is no longer in the
    layout or no longer floating. That covers windows that were tiled, moved away or closed.
    Then follow the Global Constraints rules.
  - **Bringing windows here.** Moving shown windows from another workspace or monitor uses the
    existing cross-workspace tile move (`remove_tile` + `add_tile`), as `move_to_workspace` and
    `move_to_output` do.
  - Hidden tiles keep their `Tile`, so `with_windows_mut` reaches their window for configures.
    The output is `None`.
  - `verify_invariants`: every hidden tile's window id is unique across the layout, and every
    `shown` id refers to a floating window present in a workspace.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `.superpowers/box "cargo test --lib layout"`
Expected: all pass, including the proptests.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(scratchpad): hidden named scratchpads in the layout"
```

### Task 4: Scratchpad actions, window rule, IPC and the owner's example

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
  - `docs/newt/black-ice.kdl`: the owner's three modes and four scratchpads from Global
    Constraints
  - `docs/newt/README.md`: hand checks for modes and scratchpads

**Interfaces:**
- Consumes:
  - `Layout::move_window_to_scratchpad`, `toggle_scratchpad`, `scratchpad_of` (Task 3)
  - `Config::modes` (Task 1), for the example parse test

- [ ] **Step 1: Write the failing tests**
  - `src/tests/scratchpad.rs` (Fixture):
    - `minimize_and_restore`:
      - `MoveWindowToScratchpad { name: "minimized", id: None }` hides the focused window
      - IPC `Window` for it has `scratchpad == Some("minimized")` and `workspace_id == None`
      - `ToggleScratchpad("minimized")` brings it back focused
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
