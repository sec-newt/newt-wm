### Overview

Newt Notice shows small app badges just under the mouse pointer when something elsewhere on screen wants you.
It's for when you're zoomed in on one part of the screen and can't see a terminal asking for your password, or a reply that just finished.

- Up to three badges are shown, then a "+N" count. The leftmost is next.
- Urgent badges come first and have a thick gold edge; the rest are in the order they arrived.
- Each badge is the app's icon, or its first letter when the app has no PNG icon.
- The badges are drawn by newt-wm in the same frame as the cursor, so they never trail behind it, and they grow with zoom like the cursor does.
- They never take clicks and never move the pointer.
- They don't show in screenshots or screencasts, and they wait while a fullscreen window has focus.

### Keys

| Action | Does |
|---|---|
| `notice-jump` | Go to the first badge's window and remove the badge. `notice-jump 2` goes to the second. The pointer moves to the window, so the zoom follows. |
| `notice-dismiss` | Remove the first badge. |
| `notice-dismiss-all` | Remove every badge. |
| `toggle-notices` | Hide or show the badges; they still collect while hidden. |
| `toggle-notice-sound` | Mute or unmute the alert sounds. |

```kdl
binds {
    Mod+N       { notice-jump; }
    Mod+Shift+N { notice-dismiss-all; }
}
```

`niri msg notices` lists what's waiting.

Badges also clear themselves:
- when you look at the badge's window for a moment (`dwell-ms`), except urgent ones, which only go by a jump or a dismiss, so a password prompt can't disappear because the pointer crossed the terminal;
- when its window closes;
- low-priority badges after `low-expire-secs`.

### Settings

```kdl
notice {
    // off

    // Badge size in logical pixels, 8 to 256. It grows with zoom, like the cursor.
    badge-size 16

    // Gap from the pointer tip down to the badges. Near the bottom of the screen they go above.
    offset 40

    // Badges shown before the rest become "+N".
    max-visible 3

    // How long a window must keep focus before its normal and low badges clear.
    dwell-ms 2000

    // How long a low-priority badge stays.
    low-expire-secs 600

    // One sound per new badge; while a fullscreen window has focus, only urgent ones sound.
    // no-sound
    sound-command "pw-play"
    sound-urgent "/usr/share/sounds/freedesktop/stereo/dialog-warning.oga"
    sound-normal "/usr/share/sounds/freedesktop/stereo/message.oga"
}
```

### Where badges come from

The `newt-notice` helper raises them.
It watches desktop notifications and windows turning urgent, and only apps in its rules get a badge.
It watches notifications rather than replacing your notification daemon, so mako, dunst or your panel keep working.

```sh
cargo build --release -p newt-notice
cp target/release/newt-notice ~/.local/bin/
```

```kdl
spawn-at-startup "newt-notice"
```

The rules live in `~/.config/newt-notice/config.toml`. Without the file, these apply:

```toml
[apps.terminal]   # a terminal turning urgent is always an urgent badge
match = ["com.mitchellh.ghostty", "ghostty", "alacritty", "Alacritty", "foot"]
label = "Terminal"

[apps.t3]
match = ["com.t3tools.t3code", "t3", "claude"]
label = "T3"

[apps.brave]
match = ["brave-origin", "brave", "brave-browser"]
label = "Brave"

[apps.discord]
match = ["discord", "vesktop"]
label = "Discord"
```

A rule can also set `priority = "low"` (or `"urgent"`), `enabled = false`, `sound = false`, `icon = "/path/to/icon.png"`, and `sites = { "news.example" = "low" }` to change the priority of notifications that mention a site.
`match` is compared, ignoring case, with window app ids, notification desktop entries and notification app names.

#### Password prompts in a terminal

Make `sudo` ring the terminal bell when it asks, and let the bell mark the window urgent:

```sh
# ~/.bashrc or ~/.zshrc
export SUDO_PROMPT=$'\a[sudo] password for %p: '
```

- foot: `[bell]` section, `urgent=yes`.
- Ghostty: `bell-features = attention`.
- Alacritty asks for attention on the bell by default.

newt-wm doesn't mark the window you're already in as urgent, so this only raises a badge for a terminal you're not looking at.

#### From scripts and hooks

Anything can raise a badge with `notice-add`:

```sh
niri msg action notice-add --app t3 --app-id com.t3tools.t3code --label "T3: reply ready"
```

`--priority urgent|normal|low`, `--window-id` to jump to one window, `--key` so repeats update one badge instead of stacking, `--icon` for a PNG, and `--silent` for no sound.
A Claude Code `Stop` hook running that line puts a T3 badge under the pointer when a reply finishes.
