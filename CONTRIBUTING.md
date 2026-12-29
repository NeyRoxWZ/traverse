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
| `src/i18n.rs` | Translations (`i18n/langs.tsv` + `i18n/<code>.tsv`) |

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

Languages are listed in [`i18n/langs.tsv`](i18n/langs.tsv) (`code<TAB>display name` per line, e.g. `fr<TAB>Français`, `zh-Hans<TAB>简体中文`). Each language has its own file [`i18n/<code>.tsv`](i18n) with header `en<TAB><name>` and rows `English text<TAB>translation` separated by a tab. **The English text is the key**, used in the code as `tr("English text")` / `trf("Hello {}", &[name])` (`T("…")` in the SwiftUI settings). Both the Rust app and the SwiftUI settings read the same files (the SwiftUI helper gets `i18n/*.tsv` copied into `Contents/Resources/i18n/`). Keep `{}` placeholders unchanged; write newlines as literal `\n`. Missing or empty translations fall back to the English key. To add a language: add a `code<TAB>name` line to `i18n/langs.tsv` and create `i18n/<code>.tsv`. The `site/` static site has its own per-language files in `site/i18n/<code>.js` and its language list in `site/langue.js`. `cargo test` checks the files.

## Guidelines

- Mac and Windows only: we don't ship what we can't test.
- Keep it light: no background work when no paired computer is connected.
- Every feature must have an off switch in the settings.
