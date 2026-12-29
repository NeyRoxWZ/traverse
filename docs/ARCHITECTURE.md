# Architecture

Traverse is a single native binary per platform, written in Rust, plus a small SwiftUI settings window on macOS. This page explains how the pieces fit together, so you can find your way around the code.

## Overview

```mermaid
flowchart TB
    subgraph Process["Traverse (background app)"]
        direction TB
        P[platform/win.rs · platform/mac.rs<br/>capture, injection, overlay, clipboard]
        E[engine.rs<br/>modes, edge push, panic key]
        A[app.rs<br/>clipboard sync, lock/sleep, pause, pairing]
        N[net.rs + proto.rs<br/>UDP discovery & encrypted input]
        B[bulk.rs<br/>encrypted TCP: clipboard & files]
        C[ctl.rs<br/>local control channel]
        P <--> E
        E <--> A
        A <--> N
        A <--> B
        A <--> C
    end
    S["Settings window<br/>settings.rs (egui, Windows) · Settings.swift (SwiftUI, Mac)"] <-- "127.0.0.1:24843" --> C
    N <-- "UDP 24842" --> Other[(Other computers)]
    B <-- "TCP 24842" --> Other
```

The background app has **no window of its own**: an icon in the menu bar (Mac) or the notification area (Windows), and a transparent overlay used for the edge animation. The settings window is a **separate process**, started only when you open it, so it costs nothing the rest of the time.

## Source layout

| File | Role |
|---|---|
| `src/main.rs` | Entry point, picks the platform module. |
| `src/engine.rs` | Platform-independent brain: *Idle / Sending / Receiving* modes, edge push detection, which computer to send to, panic key, translated shortcuts. Fully unit-tested with a fake backend. |
| `src/detect.rs` | Edges and the "pressure" model: how long and how hard you push before switching. |
| `src/app.rs` | Glue between the engine, the network and the system: clipboard sync, lock/sleep sync, pause switch, pairing, settings commands. |
| `src/net.rs` | UDP socket: discovery beacons, list of computers seen, pairing handshake, per-computer replay protection. |
| `src/proto.rs` | Wire format of every packet and message, encryption helpers. |
| `src/bulk.rs` | Encrypted TCP transfers: clipboard text/images/files and drag & drop. |
| `src/shortcuts.rs` | Windows ↔ Mac shortcut translation table. |
| `src/keymap.rs` | Physical key codes (USB HID) ↔ Windows scan codes ↔ Mac key codes. |
| `src/overlay.rs` | Software-rendered edge animation (screen distortion or glow). |
| `src/i18n.rs` + `i18n/` | Translations (`i18n/langs.tsv` list + one `i18n/<code>.tsv` per language, English keys), shared with the SwiftUI settings. |
| `src/config.rs` | Settings file (`key=value`) and log. |
| `src/ctl.rs` | Local control channel between the background app and the settings window. |
| `src/update.rs` | Automatic updates from GitHub Releases, SHA-256 checked. |
| `src/ui.rs` | Menu-bar/tray icon and its menu. |
| `src/platform/win.rs` | Windows backend: low-level hooks, Raw Input, `SendInput`, layered overlay, OLE drop target, clipboard, installer. |
| `src/platform/mac.rs` | macOS backend: `CGEventTap`, `CGEventPost`, `NSWindow` overlay, pasteboard, IOKit sleep notifications. |
| `src/settings.rs` | Windows settings window (egui). |
| `mac-settings/Settings.swift` | macOS settings window (SwiftUI), embedded in `Traverse.app`. |

## The three modes

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Sending: push against an edge<br/>with a computer behind it
    Sending --> Idle: the other computer sends us back (Leave)<br/>or panic key, or it disconnects
    Idle --> Receiving: another computer's cursor arrives (Enter)
    Receiving --> Idle: push against the return edge<br/>or panic key, or it disconnects
```

- **Idle**: you use this computer normally. Traverse only watches raw mouse movement near the edges that have a computer behind them.
- **Sending**: this computer's mouse and keyboard drive another one. Local input is captured and swallowed, the cursor is hidden, and every movement, click, scroll and key is forwarded.
- **Receiving**: another computer drives this one. Its input is injected as if it came from local devices.

## Edge push detection

Crossing is deliberate: the cursor must be **on an outer edge** (one that doesn't lead to another monitor of the same computer), the mouse must **keep pushing** in that direction, for the configured time (0.2 to 10 s). Letting go resets the gauge. While pushing, the overlay shows the screen bending a little more each frame. Crossing is never allowed when:

- Traverse is paused,
- an app hides or locks the cursor (most games),
- the app in front is fullscreen (if enabled),
- the app in front is in the exclusion list.

## Input capture and injection

| | Windows | macOS |
|---|---|---|
| Detect pushes | Raw Input (`WM_INPUT`, relative deltas) | `CGEventTap` (mouse moved / dragged deltas) |
| Capture while sending | `WH_MOUSE_LL` + `WH_KEYBOARD_LL` hooks, cursor parked and hidden | Same event tap returns `NULL` to swallow events |
| Inject while receiving | `SendInput` with scan codes | `CGEventPost` at the HID level |
| Permissions | none | Accessibility (required), Screen Recording (animation only) |

Keys travel as **USB HID usage codes** (physical positions), so each computer applies its own keyboard layout. Ctrl and Cmd are swapped between Windows and Mac, and common shortcuts are rewritten by `shortcuts.rs` (looking up the right physical key for letters, so AZERTY works).

## Clipboard and files

`app.rs` polls the system clipboard's change counter every 400 ms (cheap: no content is read unless it changed). When it changes, the content is read in priority order **files → text → image** and sent to every connected computer through `bulk.rs`. The receiver writes it into its own clipboard and remembers it, so it is never sent back (no ping-pong).

Drag & drop: when you push against an edge while dragging, the dragged items are read from the system (the Finder's drag pasteboard on Mac, an invisible OLE drop target strip at the screen edge on Windows), the local drag is cancelled, and the files are sent with the cursor.

## Multiple computers

Each computer keeps a list of paired computers, each attached to one edge (`peer=edge|code|name` in the settings file). When you place a computer on your right, Traverse tells it, and it places you on its left (*Introduce* message), so layouts stay consistent. Mouse and keyboard go to one computer at a time; clipboard, pause and lock/sleep go to all.

## Settings window

The settings window talks to the background app over `127.0.0.1:24843` (UDP, loopback only): `status` returns a `key=value` snapshot, other commands (`enabled=0`, `pair-request=<id>`, `peer-edge=<code>|right`, `lang=de`…) change things. Plain settings are written to `config.txt` and followed by a `reload` command.

## Updates

`update.rs` checks `https://api.github.com/repos/NeyRoxWZ/traverse/releases/latest` 20 seconds after launch and every 6 hours, downloads the asset for the platform, verifies its SHA-256, and replaces the app (renaming the running `.exe` on Windows, swapping the `.app` bundle on Mac), then restarts. It waits while you're controlling or being controlled.
