# newt-wm

newt-wm is a GPL fork of the [niri](https://github.com/YaLTeR/niri) Wayland compositor,
based on niri v26.04. It focuses on low-vision accessibility, starting with a built-in
screen magnifier.

## Fork policy

- The fork is pinned to the upstream v26.04 release on the `newt` branch.
- Upstream fixes are pulled in only deliberately, not tracked continuously.

## Baseline

`cargo test --workspace --exclude niri-visual-tests` on stock v26.04 passes:

| Crate | Passed | Failed |
|---|---|---|
| niri (lib) | 195 | 0 |
| niri-config (lib) | 18 | 0 |
| niri-config (wiki-parses) | 1 | 0 |
| niri-ipc | 2 | 0 |
| doc tests | 1 | 0 |

`niri-visual-tests` is excluded because it needs GTK4/graphene development libraries
that are not installed in the build environment.

### Known upstream failures

None.
