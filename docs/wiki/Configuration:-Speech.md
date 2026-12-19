The `speech` config section configures `newt-speak`, the program that speaks short announcements: which window got focus, which workspace you switched to, modes, minimize and scratchpads.

The compositor never speaks itself.
`newt-speak` is a separate program that listens to the [IPC event stream](./IPC.md), so speech can crash or restart without affecting the desktop.
Start it from your config:

```kdl
spawn-at-startup "newt-speak"
```

It reads this section from the same config file as the compositor and picks up changes when the config reloads.

```kdl
speech {
    // Turn newt-speak off entirely.
    // off

    // "speech-dispatcher" (default), "piper" or "command".
    backend "speech-dispatcher"

    // With backend "piper": the voice, and how long to stay silent before unloading it
    // (0 keeps it loaded). Without piper-voice, the first .onnx in ~/.local/share/piper-voices.
    // piper-voice "~/.local/share/piper-voices/en_US-lessac-medium.onnx"
    // piper-unload-after-secs 600

    // With backend "command": the program to run. The text is its last argument.
    // command "tts-speak.sh"

    // newt-speak's own volume and speaking rate, from -100 to 100.
    // These only change newt-speak, not other apps or other Speech Dispatcher users.
    volume 0
    rate 0

    // What gets announced.
    announce-focus false
    announce-workspace true
    announce-mode true
    announce-minimize true
    announce-scratchpad true

    // Wait this long for focus to settle before announcing a window,
    // so moving quickly across several windows only speaks the last one.
    focus-delay-ms 150

    // Window titles longer than this are cut.
    max-title-length 80

    // While Orca is running, skip what Orca already says (workspace switches).
    quiet-when-orca true
}
```

### What gets said

| Event | Example | Setting |
|---|---|---|
| A window gets focus | "Nautilus. Downloads" | `announce-focus` |
| You switch workspace | "Workspace 2, Brave, 3 windows" | `announce-workspace` |
| A mode turns on or off | "Window mode", "Mode off" | `announce-mode` |
| A window is minimized or restored | "Minimized Firefox, 3 minimized", "Restored Firefox" | `announce-minimize` |
| A scratchpad is shown or hidden | "Scratchpad magic shown" | `announce-scratchpad` |

The app name comes from the window's app ID, tidied up: `org.gnome.Nautilus` is read as "Nautilus".

### Commands

Bind these with `spawn`, for example in an [A11Y mode](./Configuration:-Modes.md):

- `newt-speak window` speaks the focused window, even when focus announcements are off.
- `newt-speak stop` stops speaking at once.
- `newt-speak toggle-focus` turns focus announcements on or off until the next login. It overrides `announce-focus`.
- `newt-speak say "text"` speaks any text, useful for testing the voice.
- `newt-speak read-selection` reads the highlighted text aloud, or the clipboard if nothing is highlighted. It says "Nothing selected" when there is neither. Pressing it again stops the reading and starts over with the new selection, and `newt-speak stop` cuts it off, even before the text has arrived. It reads at most 60,000 bytes (over an hour), and gives up on a selection that takes more than 5 seconds to arrive, and nothing when `off` is set. `--clipboard` reads the clipboard even when something is highlighted. It needs `wl-paste` (the `wl-clipboard` package); without it, it says so.

```kdl
binds {
    Mod+Ctrl+S { spawn "newt-speak" "window"; }
    Mod+Alt+R { spawn "newt-speak" "read-selection"; }
    Mod+Ctrl+X { spawn "newt-speak" "stop"; }
}
```

### Backends

**Speech Dispatcher** is the standard Linux speech service, the same one Orca uses.
`newt-speak` talks to it directly and starts it if it isn't running.
Choose the voice in Speech Dispatcher's own configuration (`spd-conf`), for example a [Piper](https://github.com/rhasspy/piper) voice.
Status announcements (workspace, mode, minimize, scratchpad) queue up, so a new one waits for the one before it to finish, and a focus sentence never cuts one off.
A focus sentence is cut off by any newer speech, so moving focus quickly only speaks the window you land on.

Speech Dispatcher plays its audio as its own stream, so it also has its own volume slider in a mixer such as `pavucontrol`.

**Piper** speaks with a [Piper](https://github.com/rhasspy/piper) neural voice directly, without Speech Dispatcher.
It needs the `piper` program (or `piper-tts`), a voice (`.onnx` plus its `.onnx.json`), and `pw-play` (or `aplay`).
Without `piper-voice`, it uses the first `.onnx` (by name) in `~/.local/share/piper-voices`, or `$XDG_DATA_HOME/piper-voices` when `XDG_DATA_HOME` is set and not empty (then `piper/voices` in the same place).

```kdl
speech {
    backend "piper"
    piper-voice "~/.local/share/piper-voices/en_US-lessac-medium.onnx"
}
```

`newt-speak` keeps the voice loaded and streams its audio, so speech starts about a tenth of a second after an announcement, and a long sentence starts playing before Piper has finished it.
Loading the voice takes a few hundred milliseconds; that happens on the first announcement, after the voice was unloaded, and when a new announcement cuts off one that is still playing.
After `piper-unload-after-secs` of silence (default 600, so ten minutes) the voice is unloaded to free its memory; set it to 0 to keep it loaded.
`rate` changes how fast the voice speaks (100 is twice as fast, -100 half as fast).
`volume` can only turn it down, because the stream is already at full volume; it plays with the Accessibility role, so it also gets its own slider in `pavucontrol`.
Any new announcement cuts off the one before it.

**Command** runs any program with the text as its last argument, for example an existing text-to-speech script.
It runs through `sh`, so `~/` paths and extra arguments work:

```kdl
speech {
    backend "command"
    command "~/.config/hypr/scripts/tts-speak.sh"
}
```

A new announcement stops the previous program first.
The `volume` and `rate` settings only apply to Speech Dispatcher and Piper.

### Orca

Orca works in a full newt-wm session.
The compositor also sends mode, minimize and scratchpad changes to Orca, so Orca users hear them without `newt-speak`.
With `quiet-when-orca`, `newt-speak` stays quiet about workspace, mode, minimize and scratchpad changes while Orca is running, because Orca already announces them.
Focus sentences still follow `announce-focus`.

### Limits

`newt-speak` reads the config file newt-wm started with.
If you switch newt-wm to a different file while it runs (`niri msg action load-config-file`), restart `newt-speak` with the new file's full path, for example `newt-speak -c /home/you/.config/niri/other.kdl`.
A plain restart still reads the file newt-wm started with.
Edits to the same file are picked up straight away.
