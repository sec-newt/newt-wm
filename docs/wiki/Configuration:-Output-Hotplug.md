The `output-hotplug` config section sets how newt-wm reacts when a monitor disconnects.

Some KVM switches and monitors drop the DisplayPort link when the monitors power off, then announce the same monitor again a second later, over and over for as long as the screens stay off.
Without a grace period, every one of those flaps removes the output and adds it back: workspaces move to the other monitor and back, a screen reader announces the workspace change, and clients that draw something on every monitor make a new surface each time.
A lock screen that leaks one 4K surface per flap can fill the GPU's memory, and then system RAM, within a few hours, until the kernel's out-of-memory killer ends the session.

With the grace period, newt-wm waits before acting on a disconnect.
If the same monitor (same make, model and serial) comes back on the same connector in time, nothing happens: clients never see the output leave.
If it doesn't come back in time, the output is removed as usual.

```kdl
output-hotplug {
    // Milliseconds to wait before removing a disconnected monitor.
    // 0 turns the grace period off and removes it straight away, like upstream niri.
    reconnect-grace-ms 3000
}
```

The default is 3000 ms. On the KVM this was made for, each flap brings the monitor back in about a second.

### When it applies

- Only to monitors that are in use. A connector newt-wm has switched off (for example `off` in its `output` section) is removed straight away.
- Whether the monitors are powered on or off. While they're powered off (`power-off-monitors`), a monitor that comes back stays off until you wake them.
- To each monitor on its own. If two monitors flap together, each gets its own grace period.

### Limits

- Unplugging a monitor for real takes up to `reconnect-grace-ms` before its windows move to another monitor.
- During the grace period the monitor is missing from `niri msg outputs`, but its workspaces and windows stay where they were.
- A different monitor plugged into the same connector, or one that comes back on a different CRTC, is treated as a new monitor: the old output is removed right away and the new one added.
- Monitors are told apart by make, model and serial. Two identical monitors without serial numbers, swapped on one connector within the grace period, look like the same monitor coming back. Set `reconnect-grace-ms 0` if you swap monitors like that.
- If the screen locks while a monitor is in its grace period, newt-wm blanks that monitor's output first, so what was on it before the lock can't show when it comes back; it then shows the lock screen. If blanking fails, the lock fails rather than leave it showing.
- Setting `reconnect-grace-ms 0` and reloading the config removes any monitor still in its grace period right away.

### Cost

Nothing at idle. A timer exists only while a disconnect is waiting out its grace period.
