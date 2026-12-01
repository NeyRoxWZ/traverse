#!/bin/bash
# Publie une version déjà compilée et poussée (tag vX.Y.Z), dans le bon ordre :
#   1. attend que GitHub ait compilé la version Windows (brouillon créé par la CI) ;
#   2. ajoute les fichiers Mac (dist/, compilés avec build-mac.sh --no-install) ;
#   3. publie (expérimentale par défaut, --stable pour la marquer stable) ;
#   4. seulement alors, installe la version sur ce Mac : PC et Mac peuvent se mettre à jour
#      ensemble, ils ont toujours la même version.
# Usage : scripts/publish.sh vX.Y.Z notes.md [--stable]
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.local/bin:$PATH"
TAG="$1"; NOTES="$2"; STABLE="${3:-}"
VERSION="${TAG#v}"

built=$(defaults read "$PWD/dist/Traverse.app/Contents/Info.plist" CFBundleShortVersionString)
[ "$built" = "$VERSION" ] || { echo "dist/ contient $built, pas $VERSION"; exit 1; }

echo "Attente de la compilation Windows ($TAG)…"
for _ in $(seq 1 90); do
  s=$(gh run list -L 5 --json status,conclusion,headBranch -q ".[] | select(.headBranch==\"$TAG\") | \"\(.status) \(.conclusion)\"" | head -1)
  case "$s" in
    "completed success") break ;;
    "completed "*) echo "Compilation Windows échouée : $s"; exit 1 ;;
  esac
  sleep 10
done

gh release upload "$TAG" dist/Traverse-macos-arm64.zip dist/Traverse-macos-arm64.zip.sha256 dist/Traverse-macos.dmg --clobber
if [ "$STABLE" = "--stable" ]; then
  gh release edit "$TAG" --draft=false --prerelease=false --latest --title "Traverse $TAG (stable)" --notes-file "$NOTES"
else
  gh release edit "$TAG" --draft=false --prerelease --title "Traverse $TAG (expérimentale)" --notes-file "$NOTES"
fi
gh release view "$TAG" --json isPrerelease,assets -q '[.isPrerelease,[.assets[].name]]'

# Windows est disponible : ce Mac passe à la même version maintenant.
pkill -x traverse 2>/dev/null || true
rm -rf /Applications/Traverse.app
cp -R dist/Traverse.app /Applications/Traverse.app
open /Applications/Traverse.app
echo "Publié, et installé sur ce Mac : $TAG."
