<h1 align="center"><img alt="newt" width="600" src="docs/wiki/img/newt-logo-trail.png"></h1>
<p align="center"><b>A Wayland window manager for people who need to see their screen differently.</b></p>
<p align="center">Zoom, invert, dim, speech and focus tracking built into the compositor itself.<br>A fork of <a href="https://github.com/niri-wm/niri">niri</a>.</p>

<p align="center">
    <a href="#features">Features</a> | <a href="#try-it">Try it</a> | <a href="https://sec-newt.github.io/newt-wm/">Docs</a> | <a href="docs/wiki/Accessibility.md">Accessibility</a> | <a href="#built-on-niri">Built on niri</a>
</p>

<img alt="newt-wm with the Black ICE look: spectrum focus ring, dimmed inactive windows" src="docs/wiki/img/readme/hero.png">

## Why

I'm low vision, and I've used Linux for over a decade.
Accessibility has always been the hard part.

Tiling window managers won me over early: a simple look, everything on the keyboard, nothing in the way.
What I wanted was one that assumed zoom was something I'd use all day, not an add-on.
Hyprland got closest and I used it for a few years.
It had zoom, but only as a fixed setting, so I wrote my own script to drive it from the scroll wheel.
In newt-wm that's just built in.
I kept wanting to build more like that, and you can only go so far when you don't control the compositor.
So I started my own.

newt-wm is a fork of niri.
I didn't expect to like a scrolling layout this much, and now I don't want to go back.
On top of it I'm building the tools I actually use, inside the compositor instead of bolted on:

- Zoom is drawn in the same frame as everything else, so it never trails the pointer.
- Invert works on a zoomed screen all the way to the edges.
- Notifications find you where you're looking instead of in a corner you can't see.

Every feature has an off switch, and a feature that's off costs nothing.

## Status

I've used newt-wm as my daily desktop since December 2026.
It's a one-person project, so expect rough edges, and expect things to change.
Everything niri does still works.

## Features

### 🔍 Zoom

A full-screen magnifier from 1× to 100×, centred on the pointer.
`zoom-to-window` fits the focused window to the screen width in one key.
With the `newt-caret` helper, the zoom follows the text cursor as you type in GTK, Qt, Firefox, Chromium and LibreOffice.

<img alt="Zooming in to 3.5x on a terminal and back out" src="docs/wiki/img/readme/zoom.gif">

[Zoom docs](docs/wiki/Configuration:-Zoom.md)

### 🌗 Invert and dim

Invert every monitor's colors with one key, or dim the whole screen.
Both work together with zoom, and neither shows up in screenshots or screencasts.

<img alt="The same desktop with colors inverted" src="docs/wiki/img/readme/invert.png">

[Screen filter docs](docs/wiki/Configuration:-Screen-Filter.md)

### 🔔 Newt Notice

When something wants you, like a password prompt in a terminal or a new message, its app badge appears right under the mouse pointer.
It's for when you're zoomed in on one corner and can't see the rest of the screen.

[Newt Notice docs](docs/wiki/Configuration:-Notice.md)

### 🗣️ Speech

The `newt-speak` helper says which window got focus, which workspace you switched to, and when you change mode or minimize a window.
It uses Speech Dispatcher or Piper, has its own volume, and stays quiet for whatever Orca already says.

[Speech docs](docs/wiki/Configuration:-Speech.md)

### ⌨️ Modes, minimize and scratchpads

- **Modes** are sets of keybindings you switch into, so bare keys like `Z` or `H` can do things without a chord.
  An on-screen list shows the keys for the current mode.
- **Minimize** that works with taskbars, app title-bar buttons and Alt+Tab.
- **Scratchpads** keep a terminal or notes window one key away.

<img alt="The on-screen key list for a mode" src="docs/wiki/img/readme/modes.png">

[Modes](docs/wiki/Configuration:-Modes.md) · [Minimize](docs/wiki/Configuration:-Minimize.md) · [Scratchpads](docs/wiki/Configuration:-Scratchpads.md)

### 🎯 Focus highlight (in progress)

A ZoomText-style outline around the focused button, field or menu item, which the zoom follows as you tab around.
It works, but it still has known issues.

[Focus highlight docs](docs/wiki/Configuration:-Focus-Highlight.md)

### ⚡ Black ICE

The look in these screenshots: near-black with neon cyan, magenta and green, spectrum focus rings, and an optional CRT scan-line effect.
It's a config file you include, not a fork of the theme system.
High contrast is the point, not decoration.

[docs/newt/black-ice.kdl](docs/newt/black-ice.kdl)

## Try it

newt-wm builds and runs exactly like niri; the binary is still called `niri`.

```sh
git clone https://github.com/sec-newt/newt-wm
cd newt-wm
cargo build --release
```

Build dependencies and session setup are the same as niri's: see [Getting Started](docs/wiki/Getting-Started.md).
Running `./target/release/niri` inside an existing desktop opens it as a window, which is the easiest way to look around.

The helpers are separate programs in the same workspace: `newt-speak`, `newt-caret` and `newt-notice`.
Start the ones you want with `spawn-at-startup` in your config.

## Built on niri

newt-wm is a fork of [niri](https://github.com/niri-wm/niri) by Ivan Molodetskikh and contributors, and almost all of the code is theirs.
From niri you get:

- Scrollable tiling: windows sit in columns on an endless strip, and opening a window never resizes the others.
- Dynamic workspaces, with each monitor kept separate.
- An overview, a built-in screenshot UI, screencasting, tabs, gestures, gradient borders, blur, animations with custom shaders and a live-reloading config.
- Screen reader support for Orca.

If you don't need the accessibility features, use niri. It's excellent, and it has a community behind it.
Please don't report newt-wm bugs to the niri project.

## License

GPL-3.0-or-later, the same as niri. See [LICENSE](LICENSE).
