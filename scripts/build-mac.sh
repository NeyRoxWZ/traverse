#!/bin/bash
# Compile Traverse (universel : Apple Silicon + Intel), crée Traverse.app, le .dmg, et l'installe.
#   ./scripts/build-mac.sh            → installe dans /Applications
#   ./scripts/build-mac.sh --no-install → compile seulement (publication : le Mac se met à jour avec le PC)
#   ./scripts/build-mac.sh --publish  → installe + publie la version (Mac + Windows ensemble) dans NeyRoxWZ/traverse
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
echo "Traverse v$VERSION"

rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

rm -rf dist && mkdir -p dist
APP=dist/Traverse.app
mkdir -p "$APP/Contents/MacOS"
lipo -create target/aarch64-apple-darwin/release/traverse target/x86_64-apple-darwin/release/traverse \
  -output "$APP/Contents/MacOS/traverse"
sed "s/__VERSION__/$VERSION/g" packaging/Info.plist > "$APP/Contents/Info.plist"

HELPER="$APP/Contents/Helpers/TraverseSettings.app"
mkdir -p "$HELPER/Contents/MacOS"
mkdir -p build
swiftc -O -parse-as-library -target arm64-apple-macos13.0 mac-settings/Settings.swift -o build/Settings-arm64
swiftc -O -parse-as-library -target x86_64-apple-macos13.0 mac-settings/Settings.swift -o build/Settings-x86_64
lipo -create build/Settings-arm64 build/Settings-x86_64 -output "$HELPER/Contents/MacOS/TraverseSettings"
sed "s/__VERSION__/$VERSION/g" packaging/Settings-Info.plist > "$HELPER/Contents/Info.plist"

ICONSET=build/Traverse.iconset; mkdir -p "$ICONSET" "$APP/Contents/Resources" "$HELPER/Contents/Resources"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/app-mac-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/app-mac-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o build/Traverse.icns
cp build/Traverse.icns "$APP/Contents/Resources/"; cp build/Traverse.icns "$HELPER/Contents/Resources/"
# Traductions (mêmes fichiers que l'appli Rust : langs.tsv + un fichier par langue).
mkdir -p "$HELPER/Contents/Resources/i18n"
cp i18n/*.tsv "$HELPER/Contents/Resources/i18n/"

# Micro virtuel « Traverse Micro » (pilote audio, installé à la demande depuis les réglages).
DRV="$APP/Contents/Resources/TraverseMicro.driver"
mkdir -p "$DRV/Contents/MacOS"
cp mac-driver/Info.plist "$DRV/Contents/Info.plist"
clang -O2 -bundle -arch arm64 -arch x86_64 -mmacosx-version-min=11.0 -Wno-format-extra-args \
  -DkDriver_Name='"Traverse Micro"' -DkPlugIn_BundleID='"app.traverse.TraverseMicro"' -DkManufacturer_Name='"Traverse"' \
  -DkHas_Driver_Name_Format=false -DkNumber_Of_Channels=2 -DkCanBeDefaultDevice=false -DkCanBeDefaultSystemDevice=false \
  -DkPlugIn_Icon='""' mac-driver/BlackHole.c -framework CoreAudio -framework CoreFoundation -framework Accelerate \
  -o "$DRV/Contents/MacOS/TraverseMicro"
codesign --force --sign - "$DRV"

# Certificat stable si présent dans le trousseau, sinon ad-hoc.
ID=$(security find-identity -p codesigning 2>/dev/null | awk '/Traverse Self-Signed/ {print $2; exit}')
codesign --force --deep -s "${ID:--}" -i app.traverse.Traverse "$APP"

# Le zip garde son nom "arm64" : c'est celui que cherche la mise à jour auto (il est universel).
(cd dist && ditto -c -k --keepParent Traverse.app Traverse-macos-arm64.zip \
  && shasum -a 256 Traverse-macos-arm64.zip > Traverse-macos-arm64.zip.sha256)

# Image disque pour une première installation : glisser Traverse dans Applications.
# Fenêtre soignée (fond, icônes placées) avec dmgbuild ; sinon image disque simple.
mkdir -p build
if swiftc -O scripts/dmg-background.swift -o build/dmg-background 2>/dev/null \
  && build/dmg-background build/dmg-bg.png 1 && build/dmg-background build/dmg-bg@2x.png 2 \
  && tiffutil -cathidpicheck build/dmg-bg.png build/dmg-bg@2x.png -out build/dmg-bg.tiff >/dev/null 2>&1 \
  && python3 -c "import dmgbuild" 2>/dev/null; then
  rm -f dist/Traverse-macos.dmg
  python3 -m dmgbuild -s scripts/dmg-settings.py -D app="$APP" -D bg=build/dmg-bg.tiff "Traverse" dist/Traverse-macos.dmg
else
  echo "dmgbuild absent (python3 -m pip install --user dmgbuild) : image disque simple."
  DMG_SRC=build/dmg; rm -rf "$DMG_SRC"; mkdir -p "$DMG_SRC"
  cp -R "$APP" "$DMG_SRC/"; ln -s /Applications "$DMG_SRC/Applications"
  hdiutil create -quiet -volname "Traverse" -srcfolder "$DMG_SRC" -ov -format UDZO dist/Traverse-macos.dmg
fi

# --no-install : on ne touche pas au Traverse installé (il recevra la version par la mise à
# jour automatique, en même temps que Windows : sinon les deux ordinateurs n'ont plus la même).
if [[ " $* " != *" --no-install "* ]]; then
  pkill -x traverse 2>/dev/null || true
  rm -rf /Applications/Traverse.app
  cp -R "$APP" /Applications/Traverse.app
  open /Applications/Traverse.app
  echo "Installé dans /Applications."
fi

if [[ " $* " == *" --publish "* ]]; then
  TAG="v$VERSION"
  REPO=NeyRoxWZ/traverse
  # Brouillon tant que Windows n'est pas là : Mac et Windows sortent ensemble.
  gh release view "$TAG" -R "$REPO" >/dev/null 2>&1 \
    || gh release create "$TAG" -R "$REPO" --title "Traverse $TAG" --notes "Traverse $TAG" --draft
  gh release upload "$TAG" dist/Traverse-macos-arm64.zip dist/Traverse-macos-arm64.zip.sha256 dist/Traverse-macos.dmg -R "$REPO" --clobber
  if gh release view "$TAG" -R "$REPO" --json assets --jq '.assets[].name' | grep -q Traverse-windows-x64.exe; then
    gh release edit "$TAG" -R "$REPO" --draft=false --latest
    echo "Publié (Mac + Windows) : $TAG"
  else
    echo "Mac envoyé. La version sera publiée dès que Windows sera prêt (brouillon $TAG)."
  fi
fi
