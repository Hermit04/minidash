# Minidash

A clock and PC stats dashboard for a small second screen on Windows. Written in Rust with no external packages.

![Levels view](docs/levels.png)

| Dashboard | Big clock |
|---|---|
| ![Dashboard view](docs/dashboard.png) | ![Big clock view, Black theme](docs/clock.png) |
| **Graphs** | **Alert** |
| ![Graphs view, Light theme](docs/graphs.png) | ![Full-screen alert for a hot GPU](docs/alert.png) |

*Screenshots use sample values.*

## Features

- Clock, date, CPU, RAM, disk C:, download and upload speed
- GPU load, temperature and video memory (AMD only)
- Four views and three themes. In Levels, each column fills to the current value and its top edge is the recent history.
- Adapts to the screen's size and shape, from 320x240 to 1920x1080, wide or tall
- Colours turn amber, then red, when something runs high
- A full-screen alert when the GPU is too hot, or memory or the disk is almost full
- Light: about 4 MB of private memory and under 1% CPU at 800x480 with the default 5 updates per second, measured on a Ryzen 5 3400G

## Download

Get `minidash.exe` from the [latest release](https://github.com/Hermit04/minidash/releases/latest). There is nothing to install. The file is not code-signed, so Windows may show a warning the first time you open it.

## Using it

Run `minidash.exe`. It fills the second screen and stays on top there. It picks a USB display whose driver name contains `usb_graphic` if there is one, otherwise the smallest screen that is not the primary one. With no second screen, it stays hidden until one is connected.

- **Click** to switch to the next view, or to dismiss an alert.
- **Right-click** for settings: view, theme, 12/24-hour clock, updates per second, alerts, start with Windows, and close.

Settings are saved in `%APPDATA%\minidash\settings.txt`. "Start with Windows" points to the program's current location, so turn it on again if you move the file.

| Warning colour | Amber | Red |
|---|---|---|
| CPU load | 75% | 90% |
| GPU temperature | 80°C | 90°C |
| RAM | 80% | 92% |
| Disk used | 85% | 95% |

When GPU temperature, RAM or disk stays red for 5 seconds, the alert fills the screen. A dismissed alert comes back only after the value has returned to normal and risen again. CPU load never raises one, because short bursts at 100% are normal.

## Building

Install [Rust](https://rustup.rs), then:

```
cargo build --release
```

The program is written to `target\release\minidash.exe`.

```
cargo test                                                       # all tests; sample images go to target\renders
cargo test --release compare_cache -- --ignored --nocapture      # drawing speed at several sizes
```

## Limits

- Windows only. Developed and tested on one Windows 11 PC with a Radeon RX 570.
- GPU figures come from AMD's driver library. Other GPUs show "no sensor data".
- No CPU temperature, because reading it generally needs an extra kernel driver.
- Only drive C: is shown.

## Code

| File | Purpose |
|---|---|
| `src/main.rs` | Window, timer, menu, and finding the screen |
| `src/ui.rs` | Views, themes and responsive layout |
| `src/alert.rs` | Decides when to show an alert |
| `src/gfx.rs` | Anti-aliased renderer for levels, cards, rings and graphs |
| `src/stats.rs` | CPU, RAM, disk and network readings |
| `src/gpu.rs` | AMD GPU readings |
| `src/settings.rs` | Saved settings and "Start with Windows" |
| `src/win.rs` | Windows API declarations |

## Licence

[MIT](LICENSE)
