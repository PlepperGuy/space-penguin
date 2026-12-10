# Space Penguin — Linux Configurator for Flydigi Controllers

**Space Penguin** (`spacepenguin` CLI + `spacepenguin-gui` desktop app) is an unofficial, Linux-first, cross-platform open-source alternative to Flydigi Space Station for configuring **Flydigi Vader 4 Pro**, **Flydigi Apex 4**, and **Flydigi Direwolf 4** onboard flash profiles over **wired USB** (XInput & DInput) and the **2.4 GHz wireless dongle**.

> **Flydigi Apex 4:** Supported in **wired XInput mode** (USB serial `Flydigi APEX 4`, `DeviceId 84`). The Apex 4 uses a shorter `790`-byte (V3.0) profile layout, which `spacepenguin` detects automatically. `spacepenguin global` shows and changes the Apex 4's sleep timer (`--sleep 0|1|5|15|60|180`, 0 = never), quick profile switching (`--quick-switch true|false`), and screen status bar (`--status-bar true|false`). `spacepenguin trigger <left|right|both> <off|race|sniper|recoil|lock|vibration> [...]` applies a force-trigger effect live without saving it (`spacepenguin trigger reset` restores the profile's stored trigger settings). `spacepenguin screen upload <png|jpg|gif|bin>` uploads a custom 160×80 image or animation (up to 35 frames) to the controller's screen.
>
> **2.4 GHz Wireless Dongle:** Through Flydigi's 2.4 GHz receiver (`Flydigi VADER3`) you can read and back up profiles, change sleep timer / quick-switch, and apply live trigger effects. Saving profiles wirelessly is opt-in with `--wireless` (GUI: *"Allow profile writes over 2.4 GHz dongle"*); each wireless write is read back and verified (~7–13 s instead of ~1 s). The USB cable is the safer choice because the receiver occasionally resets after a save. Screen status bar changes and screen image uploads require a USB cable.
>
> **Flydigi Direwolf 4:** Supported over wired USB XInput and the 2.4 GHz wireless dongle (`045E:028E`, serial `Flydigi Direwolf 4`, `DeviceId 132`). Uses the full `840`-byte (V3.1) profile layout with `2` back buttons (`M1`/`M2`), gyro + response curve, grip rumble, and global settings (`spacepenguin global`) — with no RGB lighting or screen.

Unlike host-side remappers (`input-remapper`, Steam Input), **Space Penguin** reads and writes the controller's **4 onboard flash profiles** directly so button mappings, stick/trigger tuning, hardware macros, gyro-to-stick, RGB lighting, rumble strength, and global settings run directly on the controller across Linux machines and Steam Deck without any background daemon.

> **Disclaimer:** Unofficial community tool for Linux and cross-platform interoperability — **100% written by an AI agent** (with human direction and live hardware testing). Not affiliated with, endorsed by, or supported by Flydigi. Review the code and always keep slot backups before writing to onboard flash.

## Supported Controllers & Roadmap

| Controller | Status | Transports & Highlights |
|---|---|---|
| **Flydigi Vader 4 Pro** | Supported | Wired XInput (`V3.1` 840B), Wired DInput HID, 2.4 GHz dongle, 4 back paddles, C/Z, gyro curve, trigger rumble |
| **Flydigi Apex 4** | Supported | Wired XInput (`V3.0` 790B), 2.4 GHz dongle, adaptive force-feedback triggers + live preview, 160×80 screen upload |
| **Flydigi Direwolf 4** | Supported | Wired XInput (`V3.1` 840B), 2.4 GHz dongle, 2 back buttons (`M1`/`M2`), gyro + curve, global settings |
| **Flydigi Direwolf 3** | Planned | Capability-driven UI ready for 2 back paddles once hardware/protocol captures are available |
| **Other Flydigi Models** | Contributions / Donations Welcome | Capability-driven architecture makes adding new models straightforward (see [Hardware Donations](#supporting-more-models--hardware-donations)) |

![Space Penguin GUI screenshot](docs/screenshot-gui.png)

<details>
<summary>More GUI Screenshots (Buttons, Sticks, Triggers, Macros, Gyro, Lighting)</summary>

| Button Mapping | Thumbsticks |
| --- | --- |
| ![Button Mapping](docs/screenshots/buttons.png) | ![Thumbsticks](docs/screenshots/sticks.png) |

| Triggers | Macros |
| --- | --- |
| ![Triggers](docs/screenshots/triggers.png) | ![Macros](docs/screenshots/macros.png) |

| Gyroscope | Lighting & Rumble |
| --- | --- |
| ![Gyroscope](docs/screenshots/gyro.png) | ![Lighting & Rumble](docs/screenshots/lighting.png) |

</details>

## Features

- **Button Remapping:** A/B/X/Y, LB/RB/LT/RT, LS/RS, D-Pad, Start/Select/Home/Menu, **C/Z**, and **M1–M4** paddles -> gamepad buttons, disabled/host-emulation stubs, onboard macros, and turbo (Hold / Toggle).
- **Stick Tuning:** Inner/outer deadzones, Radial vs. Square circularity (Vader 4 Pro, Direwolf 4), and multi-point response curves.
- **Trigger Settings:** Deadzones, response curves, impulse trigger rumble (Vader 4 Pro), and Apex 4 adaptive force-feedback modes (`Normal`, `Race`, `Sniper`, `Recoil`, `Lock`, `Vibration`) with live *"Feel it now"* preview.
- **Onboard Hardware Macros:** Up to 5 timed sequences (128-action budget) with `Once`, `HoldLoop`, and `ToggleLoop` trigger modes.
- **Gyro / Motion Mapping:** Off, Left/Right stick emulation (standalone onboard), or Mouse mode *(host-side warning shown)*, with activation button, sensitivity, deadzone, racing mode, and curve (Vader 4 Pro, Direwolf 4).
- **Lighting, Screen & Global Settings:** RGB `NewLedConfig` (`Off`, `Static`, `Breathing`, `Rainbow`, `Reactive`), grip & trigger rumble levels, Apex 4 160×80 PNG/JPEG/GIF/raw `.bin` screen image upload, controller settings, and Slots `1`–`4`.

> **Host-Emulation Note:** Keyboard/mouse button actions (`KEY:...` / `MOUSE:...`) and gyro-to-mouse (`gyro.output_mode = "mouse"`) are host-side Space Station features. When applied to onboard flash, `spacepenguin` warns clearly on stderr and inside the GUI.

## Safety Guardrails

- **Firmware/OTA Command Firewall:** `frame::validate_safe_command` blocks all MCU bootloader, OTA upgrade, restart, and hardware ID overwrite opcodes before any packet reaches USB.
- **Backup Before Write:** `apply` (CLI & GUI) automatically reads and saves the existing slot archive (`840`B or `790`B config + `500`B `NewLedConfig`) before overwriting flash.
- **Minimal Writes:** `apply`, `map`, and the GUI only re-encode the profile sections you changed; every other byte of the slot (including unmodeled per-LED colors or bind settings) is preserved verbatim.
- **Dry-Run & Validation:** Validate and inspect encoded bytes before touching controller memory.

## Connection Modes: Linux vs. Windows

- **Linux:** Supports **Wired DInput HID** (`0x04B4:2410/2411/2412/2414`, `0x04B5:2413/2415` via `hidapi`/`hidraw`), **Wired XInput** (`0x045E:028E`, USB serial `Flydigi VADER4` / `FLYDIGI_VADER4` / `Flydigi APEX 4` / `Flydigi Direwolf 4` via `rusb`/`libusb` Interrupt endpoints on interface `0`), and the **2.4 GHz Wireless Dongle** (`0x045E:028E`, serial `Flydigi VADER3` or `Flydigi Direwolf 4`).
- **Windows:** Supports **Wired DInput HID** directly via `hidapi` without admin privileges or kernel filter drivers. Wired XInput on Windows uses Microsoft `xusb22` composite drivers (`IG_00`), so switch to wired DInput mode when using `spacepenguin` on Windows.

## Build, Install & Test

### Install from GitHub Releases (`.deb`, `.rpm`, `AppImage`, `.tar.gz`)

Prebuilt `x86_64` Linux packages are attached on the [Releases page](https://github.com/PlepperGuy/space-penguin/releases):

```bash
# Debian / Ubuntu / Pop!_OS / Linux Mint (includes udev rules + desktop launcher)
sudo apt install ./space-penguin_*_amd64.deb

# Fedora / openSUSE (includes udev rules + desktop launcher)
sudo dnf install ./space-penguin-*.x86_64.rpm

# Portable AppImage (Steam Deck / Bazzite / any Linux; install udev rules separately below)
chmod +x space-penguin-*-x86_64.AppImage && ./space-penguin-*-x86_64.AppImage
```

Unplug and replug the controller after installing udev rules.

### Build from Source (Cargo)

```bash
# Linux system build dependencies (Debian/Ubuntu example)
sudo apt install libudev-dev libhidapi-dev libusb-1.0-0-dev

# Run unit tests (no controller required)
cargo test --workspace

# Check full workspace
cargo check --workspace

# Build & install release binaries to ~/.local/bin (Linux)
./scripts/install-linux.sh
```

### Nix / NixOS Flake

This repository includes [flake.nix](flake.nix) packaging both `spacepenguin` and `spacepenguin-gui` (with desktop entry and GUI runtime library wrapper):

```bash
# Build locally or install into user profile
nix build
nix profile add .

# Or launch directly
nix run .#spacepenguin -- info
nix run .
```

On NixOS, add [udev/99-space-penguin.rules](udev/99-space-penguin.rules) declaratively via `services.udev.extraRules` and rebuild (`sudo nixos-rebuild switch`).

## CLI Quick Reference

```bash
# Inspect connected controller + global settings
spacepenguin info

# Validate a profile & preview encoded archive size + warnings
spacepenguin validate examples/default-profile.toml
spacepenguin apply examples/default-profile.toml --slot 1 --dry-run

# Back up all 4 slots before making edits
spacepenguin backup ./backups

# Dump slot 1 to TOML + raw archive
spacepenguin dump --slot 1 --output slot1.toml --raw slot1.bin

# Quick paddle remap or switch active onboard slot
spacepenguin map --slot 1 M1=A M2=B
spacepenguin slot 2

# Read or update controller-wide settings
spacepenguin global
spacepenguin global --polling-rate 1000 --sleep 15 --stick-resolution 12        # Vader 4 Pro / Direwolf 4
spacepenguin global --sleep 60 --quick-switch true --status-bar true          # Apex 4

# Live force-trigger preview & screen upload (Apex 4)
spacepenguin trigger right race --stroke 40 --resistance 120
spacepenguin trigger reset
spacepenguin screen upload picture.gif --fit cover

# Opt-in wireless write over the 2.4 GHz dongle
spacepenguin --wireless apply my-profile.toml --slot 1

# Check for or install GitHub releases
spacepenguin check-update
spacepenguin update

# Launch interactive desktop GUI (optionally open a profile or screen image)
spacepenguin-gui
spacepenguin-gui my-profile.toml
spacepenguin-gui picture.gif
```

## Linux `udev` Setup

Install the udev rules so your user can access both wired XInput, wired DInput, and 2.4 GHz dongle USB/HID interfaces without `sudo`:

```bash
sudo install -m 0644 udev/99-space-penguin.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Unplug and replug your controller or dongle after installing the rules. See [docs/PROTOCOL.md](docs/PROTOCOL.md) for wire framing and onboard memory layout details.

## Supporting More Models & Hardware Donations

Space Penguin is built around a capability-driven multi-model architecture (`ControllerCapabilities`), making it straightforward to add support for additional Flydigi controllers once their USB descriptors, device IDs, and onboard flash layouts are mapped.

- **Hardware Donations:** Any Flydigi controllers donated to the project will be used directly to reverse-engineer, implement, and live-test support for that controller model in **Space Penguin** for the public. If you'd like to donate hardware for model support—or collaborate with USB/protocol captures or PRs—please open an issue on [GitHub](https://github.com/PlepperGuy/space-penguin/issues) to coordinate.

## Contributors & Acknowledgements

- **[@langerhans](https://github.com/langerhans)** — Contributed Flydigi Apex 4 (V3.0) support, Space Station `4.2.0.9` protocol reverse-engineering & codec accuracy fixes, 2.4 GHz wireless dongle support, live force-trigger preview, screen image upload, async worker job architecture, and local AppImage build tooling ([#1](https://github.com/PlepperGuy/space-penguin/issues/1)).
