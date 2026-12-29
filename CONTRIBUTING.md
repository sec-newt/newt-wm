# Contributing to newt-wm

Thanks for looking!
newt-wm is a one-person project: an accessible fork of [niri] built around what a low-vision user needs every day.
Help is welcome, especially from people who use zoom, inversion, a screen reader or other assistive tech themselves.

## Where to send it

- **Bugs in newt-wm features** (zoom, screen filter, speech, caret following, focus highlight, Newt Notice, Black ICE, modes, minimize, scratchpads): open a pull request, or describe the problem in one.
- **Bugs that also happen in plain niri**: report them to [niri], not here. Please don't send newt-wm bugs to the niri project.
- **Problems with X11 apps** usually belong to [xwayland-satellite].

When you report a problem, include:

- what you did, what you expected, and what happened instead;
- the output of `niri -V` (the binary is still called `niri`);
- your distro and GPU;
- the relevant part of your config, if a newt-wm option is involved.

## Accessibility comes first

These rules decide whether a change fits:

- **Every feature has an off switch.** It can be turned off and tuned in the config, and anything you toggle in daily use gets an action you can bind.
- **Off means free.** A feature that's turned off adds no idle CPU, memory or startup time. If yours does, say so in the PR.
- **Contrast is a bug, not a style choice.** Text and focus indicators should stay readable for low-vision users. Don't use color alone to carry meaning.
- **Keyboard first.** Everything should be reachable without a mouse.

## Writing pull requests

- Base your branch on `newt`, the default branch.
- Keep each PR to one feature or fix.
- Format only the files you touched: `rustfmt <file>`.
- Run the tests: `cargo test --workspace --exclude niri-visual-tests`.
- A new config option needs:
  - a page or section in `docs/wiki/` (what it does, how to set it up, its options and actions, its limits);
  - its entry in the config snapshot test in `niri-config/src/lib.rs`.
- Add tests. Unit tests at least, and an integration test in `src/tests/` if the feature has visible behavior.
- If the change is visible, attach a screenshot or short video to the PR.

Reviews start with [CodeRabbit](https://coderabbit.ai) (comment `@coderabbitai review` on the PR), then I review it and test it by hand on my own desktop before it merges.

## AI-assisted contributions

newt-wm is openly built with AI.
Most of its code is written with [Claude Code](https://claude.com/claude-code): I decide what gets built and how it should behave, review every change, and test it by hand before it merges.

AI-assisted pull requests are welcome on the same terms:

- **You've run it.** You built it and tried the feature yourself, not just the tests.
- **You understand it.** You can explain why the change works and answer questions about it.
- **Keep it tight.** Trim generated descriptions and comments down to what matters.

[niri]: https://github.com/niri-wm/niri
[xwayland-satellite]: https://github.com/Supreeeme/xwayland-satellite
