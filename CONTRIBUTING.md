# Contributing to Traverse

Thanks for your interest! Bug reports, ideas and pull requests are welcome.

## Project layout

| Path | What |
|---|---|
| `src/engine.rs` | Platform-independent logic: edge pushing, sending/receiving modes, panic key |
| `src/net.rs`, `src/proto.rs` | UDP discovery + encrypted input messages (port 24842), pairing |
| `src/bulk.rs` | Encrypted TCP channel for clipboard (text, images, files) and drag-and-drop |
| `src/app.rs` | Glue: clipboard sync, lock/sleep sync, pause switch, settings commands |
| `src/platform/win.rs` | Windows: hooks, SendInput, overlay, OLE drop target, installer |
| `src/platform/mac.rs` | macOS: CGEventTap, CGEventPost, overlay, pasteboard |
| `src/settings.rs` | Windows settings window (egui) |
| `mac-settings/Settings.swift` | macOS settings window (SwiftUI) |
| `src/overlay.rs` | Edge animation (software rendered) |
| `src/shortcuts.rs` | Windows ↔ Mac shortcut translation |
| `src/i18n.rs` | Translations (`i18n/strings.tsv`) |

More details in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/PROTOCOL.md](docs/PROTOCOL.md).

The background app and the settings window talk over `127.0.0.1:24843` (see `src/ctl.rs`).

## Build

```bash
cargo test
cargo build --release                               # Windows
cargo check --target x86_64-pc-windows-msvc         # type-check Windows code from a Mac
./scripts/build-mac.sh                              # macOS universal .app + .dmg, installs to /Applications
```

macOS: the Xcode **Command Line Tools** are enough (no full Xcode), but they lack the SwiftUI macro plugin, so don't use `@State` in `Settings.swift` (keep state in `Model`).

## Releases

1. Bump `version` in `Cargo.toml`, commit.
2. Push a tag `vX.Y.Z`: GitHub Actions builds Windows and attaches it to the release.
3. On a Mac: `./scripts/build-mac.sh --publish` attaches the Mac `.zip` (used by auto-update) and `.dmg`.

## Translations

All texts live in [`i18n/strings.tsv`](i18n/strings.tsv): one line per text, columns `fr en es de pt it` separated by tabs, French being the key. Both the Rust app and the SwiftUI settings read this file. To fix or add a translation, edit the matching column. `{}` placeholders must stay. `cargo test` checks the file is well formed.

## Guidelines

- Mac and Windows only: we don't ship what we can't test.
- Keep it light: no background work when no paired computer is connected.
- Every feature must have an off switch in the settings.
