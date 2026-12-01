<p align="center">
  <img src="assets/logo-color.png" width="112" alt="Traverse logo">
</p>

<h1 align="center">Traverse</h1>

<p align="center">
  <b>One mouse and one keyboard for all your computers: Windows ⇄ Mac, Windows ⇄ Windows, Mac ⇄ Mac.</b><br>
  Push the cursor against the edge of the screen and it crosses to the next computer, with your keyboard, your clipboard and your files.
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/NeyRoxWZ/traverse?label=download&color=0a84ff"></a>
  <a href="https://github.com/NeyRoxWZ/traverse/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/NeyRoxWZ/traverse/total?color=34c759"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-lightgrey">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-orange">
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><b>⬇ Download</b></a> ·
  <a href="https://neyroxwz.github.io/traverse/"><b>🌐 Website & live demo</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#install">Install</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="README.fr.md">🇫🇷 Français</a>
</p>

<p align="center">
  <img src="assets/how-it-works.svg" width="820" alt="Push the mouse against the edge of the PC screen and it appears on the Mac">
</p>

---

## Why Traverse?

You have a desk with a Windows PC and a Mac, or two laptops, or three computers. You want **one** mouse and **one** keyboard for all of them, plus copy on one and paste on the other, without a cable, a cloud account or a subscription.

Traverse is a small native app (a few MB, ~0% CPU at rest) that does exactly that on your local network. A few things make it different:

- **Intentional crossing.** The cursor only switches computers when you *push* against the edge for a moment, so it never jumps by accident. A short screen-bending animation shows the push building up.
- **Game-aware.** No switching while a game or video is fullscreen, while an app hides or locks the cursor, or while an app from your exclusion list is in front.
- **Mac ↔ Windows done right.** Keys are sent by physical position, so AZERTY, QWERTZ and QWERTY just work. Ctrl ↔ Cmd is swapped and everyday shortcuts are translated (Alt+Tab → Cmd+Tab, Alt+F4 → Cmd+Q, Win+Shift+S → Cmd+Shift+4…).
- **Private by design.** Everything stays on your network and is encrypted end to end. No account, no server, no telemetry.

## Features

| | |
|---|---|
| 🖱️ **Shared mouse & keyboard** | Up to **4 computers**, one per side of the screen, in any mix: Windows ⇄ Mac, Windows ⇄ Windows, Mac ⇄ Mac. |
| 📋 **Shared clipboard** | Text, images (screenshots included), files and whole folders. Copy here, paste there. |
| 📁 **Drag & drop files** | Drag a file against the edge and it lands on the other computer, in the folder you chose. |
| 📤 **Send files, LocalSend-style** | *Send files…* from the menu-bar/tray icon, or right-click › *Send to › Traverse* in Windows Explorer. Any file, any name, any size, several at once. |
| 🔗 **Drag links** | Drag a link (or the padlock in the address bar) across: it opens in the other computer's browser. |
| ⌨️ **Translated shortcuts** | Windows and Mac shortcuts do the same thing on the other system, respecting your keyboard layout. |
| 🔒 **Synced lock & sleep** | Lock or sleep one computer and the others follow. Automatic idle locks are never forwarded. |
| ⏸️ **One-click pause** | Pause everything from the menu-bar/tray icon, synced on every computer. |
| 🟢 **Status at a glance** | A green dot on the icon means you're controlling another computer, an orange dot means this one is being controlled. |
| 🤝 **Pair in one click** | Computers on your network show up automatically: click **Connect**, accept on the other one. No code to type. |
| 🚨 **Panic key** | Ctrl+Alt+Esc (customizable) gives every computer its own mouse back, instantly. |
| 🌍 **6 languages** | English, Français, Español, Deutsch, Português, Italiano. Follows your system language. |
| ☕ **Never sleep** | Optionally keep a computer awake with its screen on. A controlled computer never sleeps while you use it. |
| 🔄 **Automatic updates** | SHA-256 verified, and never applied while you're controlling another computer. |

Every feature has its own switch in the settings.

## How it works

```mermaid
flowchart LR
    subgraph PC["Windows PC (keyboard + mouse)"]
        H[Low-level hooks<br/>raw mouse input] --> E1[Engine<br/>edge push detection]
    end
    subgraph Mac["Mac"]
        E2[Engine] --> I[CGEventPost<br/>injects mouse & keys]
    end
    E1 -- "UDP · ChaCha20-Poly1305<br/>mouse, keys, control" --> E2
    E1 -- "TCP · ChaCha20-Poly1305<br/>clipboard, files" --> E2
    E1 <-. "UDP broadcast<br/>discovery (port 24842)" .-> E2
```

1. Each computer announces itself on the local network once per second.
2. When you push against an edge with a paired computer behind it, the local computer **captures** the mouse and keyboard (the cursor is hidden here) and forwards every movement and key as small encrypted UDP packets.
3. The other computer **injects** them as if they came from its own devices. Pushing against the opposite edge sends control back.
4. Clipboard content and files travel over a separate encrypted TCP connection, so a 2 GB folder never slows the mouse down.

The full technical description is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/PROTOCOL.md](docs/PROTOCOL.md).

## Install

Download the latest version from **[Releases](https://github.com/NeyRoxWZ/traverse/releases/latest)**:

| System | File | How |
|---|---|---|
| **Windows 10 / 11** | `Traverse-windows-x64.exe` | Run it. Traverse installs itself (Start menu, desktop shortcut, *Installed apps* entry with uninstall) and starts with Windows. |
| **macOS 13+** (Apple Silicon & Intel) | `Traverse-macos.dmg` | Open it and drag **Traverse** into **Applications**. |

On first launch, a short **setup assistant** guides you:

1. **Language**
2. **Permissions** (Mac only): *Accessibility* is required to move the mouse and type. *Screen Recording* is optional and only used for the edge animation.
3. **Find your other computer**: click **Connect**, then accept on the other computer.
4. **Where is it?** Click the side of your screen where it sits.

That's it. Install Traverse on each computer, all on the same Wi-Fi or router. **Every computer must run the same version of Traverse**: if one is behind, Traverse tells you which one to update.

## Comparison

| | Traverse | Synergy | Barrier / Input Leap | Mouse Without Borders | ShareMouse |
|---|:-:|:-:|:-:|:-:|:-:|
| Free & open source | ✅ | ❌ (paid) | ✅ | ✅ (Windows only) | ❌ (paid) |
| Mac ↔ Windows | ✅ | ✅ | ✅ | ❌ | ✅ |
| Windows ↔ Windows, Mac ↔ Mac | ✅ | ✅ | ✅ | Windows only | ✅ |
| No server/client setup | ✅ | ❌ | ❌ | ✅ | ✅ |
| One-click pairing | ✅ | ❌ | ❌ | code | ✅ |
| Intentional (push) crossing | ✅ | ❌ | ❌ | ❌ | ❌ |
| Game / fullscreen aware | ✅ | partial | partial | ❌ | partial |
| Translated shortcuts | ✅ | ❌ | ❌ | ❌ | partial |
| Clipboard: images & files | ✅ | ✅ | text only | ✅ | ✅ |
| End-to-end encryption | ✅ | ✅ | TLS | ✅ | ✅ |

*Comparison as we understand each project; corrections are welcome.*

## FAQ

**Is it really free?** Yes. Free and open source under the GPL-3.0. No account, no cloud, no telemetry.

**Does it work over the internet?** No, only on your local network (same Wi-Fi or router). That keeps it fast (around 1 ms) and private.

**Can I use it with games?** Yes. Traverse never switches computers while a fullscreen app is in front, or while a game hides or locks the cursor. For a game that keeps a visible cursor in a window, add it to *Settings › Switching › Excluded apps*.

**The computers don't see each other.** Make sure they're on the same network and that the firewall allows Traverse (Windows asks on first launch). You can also type the other computer's IP address in *Settings › Devices*.

**macOS asks for permission again after an update.** Open *System Settings › Privacy & Security › Accessibility*, remove Traverse with **−** and add it back with **+**.

**Is my data safe?** Input and clipboard never leave your network, and everything is encrypted with a key only your paired computers know. See [SECURITY.md](SECURITY.md).

**Linux?** Not for now: we only ship what we can test on real machines.

## Build from source

Requirements: [Rust](https://rustup.rs) (stable). On macOS, the Xcode **Command Line Tools** (`xcode-select --install`).

```bash
git clone https://github.com/NeyRoxWZ/traverse.git
cd traverse
cargo test
cargo build --release            # Windows: target/release/traverse.exe
./scripts/build-mac.sh           # macOS: universal Traverse.app + .dmg in dist/
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the project layout, translations and how releases are made.

## Project status

Traverse is young and moves fast. See [CHANGELOG.md](CHANGELOG.md) for what changed. Bug reports and ideas are very welcome in [Issues](https://github.com/NeyRoxWZ/traverse/issues).

## License

[GPL-3.0](LICENSE) © NeyRox. You can use, study, modify and share Traverse. Versions you distribute must stay open source under the same license.

<sub>Keywords: share mouse and keyboard between Mac and Windows, software KVM switch, Synergy alternative, Barrier alternative, Input Leap alternative, Mouse Without Borders for Mac, ShareMouse alternative, shared clipboard Mac Windows, multi-computer mouse, cross-platform KVM, Rust.</sub>
