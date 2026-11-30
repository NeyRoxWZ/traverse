<p align="center">
  <img src="assets/logo-color.png" width="120" alt="Traverse logo">
</p>

<h1 align="center">Traverse</h1>

<p align="center">
  <b>One mouse and one keyboard for your Mac and your Windows PC.</b><br>
  Free and open-source software KVM: share mouse, keyboard, clipboard and files between computers over your local network.
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><b>⬇ Download</b></a> ·
  <a href="README.fr.md">🇫🇷 Français</a> ·
  <a href="#features">Features</a> ·
  <a href="#install">Install</a> ·
  <a href="#faq">FAQ</a>
</p>

---

Push your mouse against the edge of the screen for a moment, the screen bends, and the cursor **traverses** to the other computer. Your keyboard follows it. Copy on one, paste on the other. Drag a file across the edge and it lands on the other machine.

Traverse is a lightweight, free alternative to **Synergy**, **Barrier**, **Input Leap**, **ShareMouse** and **Mouse Without Borders**, built in Rust for **macOS ↔ Windows**, **Windows ↔ Windows** and **Mac ↔ Mac**.

## Features

- 🖱️ **Mouse and keyboard sharing**: push against the edge you chose (left, right, top or bottom) and the cursor moves to the other computer, with a smooth "screen distortion" animation.
- 🎯 **Intentional crossing**: you have to push for a moment (0.2 s – 10 s, adjustable), so you never switch computers by accident.
- 🎮 **Game-friendly**: no crossing while a game or video is fullscreen, or while an app hides or locks the cursor. You can also exclude any app by name.
- ⌨️ **Any keyboard layout**: keys are sent by physical position, so AZERTY, QWERTZ and QWERTY all just work. **Ctrl ↔ Cmd** is swapped automatically between Windows and Mac.
- 📋 **Shared clipboard**: text, images (screenshots included) and files or folders. Copy on one computer, paste on the other.
- 📁 **Drag and drop files** across the edge. They arrive in the other computer's Downloads folder.
- 🔗 **Drag a link** (or the padlock in the address bar) across the edge to open the page in the other computer's default browser.
- 🔒 **Synced lock and sleep**: lock or sleep one computer and the other follows. Automatic idle locks are never forwarded.
- ⏸️ **One-click pause**, synced on both computers, from the settings or the menu-bar/tray icon.
- 🟢 **Status at a glance**: a green dot on the icon means you're controlling the other computer, an orange dot means this one is being controlled.
- 🤝 **Easy pairing**: click "Connect" on a computer found on your network and accept on the other one. No code to type (pairing codes still work too).
- 🔐 **Encrypted**: everything (input, clipboard, files) is encrypted with ChaCha20-Poly1305. Pairing uses an X25519 key exchange. Nothing goes through the internet.
- 🚨 **Panic key** (Ctrl+Alt+Esc by default): every computer gets its own mouse back instantly.
- 🔄 **Automatic updates**, SHA-256 checked, never while you are controlling the other computer.
- 🪶 **Tiny**: a few MB, near-zero CPU when idle, and inactive until a paired computer is connected.

## Install

Download the latest version from **[Releases](https://github.com/NeyRoxWZ/traverse/releases/latest)**:

| System | File | How |
|---|---|---|
| **Windows 10/11** | `Traverse-windows-x64.exe` | Run it. Traverse installs itself (Start menu, desktop shortcut, *Installed apps* entry) and starts with Windows. |
| **macOS 13+** (Apple Silicon & Intel) | `Traverse-macos.dmg` | Open it and drag **Traverse** into **Applications**. |

> The interface is in French for now. English and other languages are coming soon.

On first launch, macOS asks for two permissions in **System Settings › Privacy & Security**:
- **Accessibility**: required to move the mouse and type.
- **Screen Recording**: optional, only for the distortion animation (otherwise a simple glow is shown).

Then put both computers on the same network (same Wi-Fi or router), open **Settings › Devices** on one of them, click **Connect** next to the other computer, and accept on the other one. Done.

## FAQ

**Is it free?** Yes, free and open source (GPL-3.0). No account, no cloud, no telemetry.

**Does it work over the internet?** No, only on your local network (same Wi-Fi or router). That keeps it fast (about 1 ms) and private.

**Does it work with games?** Traverse never switches computers while a fullscreen app is in front, or while a game hides or locks the cursor. For a game that keeps a visible cursor in a window, add it to *Excluded apps*.

**The two computers don't see each other.** Check that they are on the same network and that the firewall allows Traverse (Windows asks on first launch). You can also type the other computer's IP address in *Settings › Devices*.

**Linux?** Not supported for now: we only ship what we can test.

## Build from source

```bash
cargo test
cargo build --release              # Windows
./scripts/build-mac.sh             # macOS: universal .app + .dmg (needs Xcode Command Line Tools)
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the project layout and how releases are made.

## License

[GPL-3.0](LICENSE) © NeyRox. You can use, study, modify and share Traverse. Modified versions you distribute must stay open source under the same license.

<sub>Keywords: share mouse and keyboard between Mac and Windows, software KVM switch, Synergy alternative, Barrier alternative, Input Leap alternative, Mouse Without Borders for Mac, ShareMouse alternative, shared clipboard Mac Windows, multi-computer mouse, cross-platform KVM, Rust.</sub>
