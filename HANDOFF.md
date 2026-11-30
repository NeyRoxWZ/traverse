# Reprise du projet Traverse (sur Mac)

Note pour reprendre le travail avec Claude sur le Mac.

## Récupérer le projet

```bash
gh auth login                      # compte GitHub NeyRoxWZ
gh repo clone NeyRoxWZ/traverse ~/Traverse
cd ~/Traverse
```

## Installer l'appli (version publiée)

```bash
curl -fsSL https://raw.githubusercontent.com/NeyRoxWZ/traverse-releases/main/install.sh | bash
```

Puis Réglages Système › Confidentialité et sécurité › **Accessibilité** : activer Traverse. Accepter « réseau local ».

## État au 30/11/2026

- v0.3.0 : moteur, réseau chiffré, menu, réglages (egui Windows, SwiftUI Mac), mise à jour auto.
- v0.3.1 : temps de poussée libre (0,2–10 s), touche panique personnalisable, erreur rouge si on colle son propre code, textes longs qui passent à la ligne, message d'erreur de mise à jour lisible.
- **Jamais testé en vrai entre deux machines.** Prochaine étape : appairer PC ↔ Mac et tester le passage, le clavier AZERTY, Ctrl ↔ Cmd, la molette, le retour.

## Points à vérifier en priorité sur le Mac

1. La fenêtre « Réglages Traverse » (SwiftUI) s'ouvre depuis l'icône de la barre de menu.
2. La permission Accessibilité reste accordée après une mise à jour (signature par certificat auto-signé stable).
3. L'animation au bord (fenêtre transparente) s'affiche au bon endroit (coordonnées Cocoa vs CG).
4. Le curseur se cache bien pendant le pilotage (`SetsCursorInBackground`).
5. Le sens de la molette (défilement naturel).

## Compiler la version Mac (c'est le Mac qui s'en charge)

GitHub ne compile plus que Windows (ses Mac sont trop souvent saturés). À chaque version :
1. Sur le PC (ou n'importe où) : `.\release.ps1` publie la version Windows.
2. Sur le Mac : `git pull && ./scripts/build-mac.sh --publish` ajoute la version Mac à la même release
   (appli universelle Apple Silicon + Intel, zip pour la mise à jour auto + `Traverse-macos.dmg`).

Les « Command Line Tools » suffisent (pas besoin de Xcode complet), mais ils n'ont pas le plugin
des macros SwiftUI : pas de `@State` dans `mac-settings/Settings.swift` (tout passe par `Model`).

### Certificat de signature (une seule fois)

Pour que macOS garde l'autorisation Accessibilité entre les versions, signer toujours avec le même certificat.
Il est dans le dossier `.signing/` du projet (hors git) : `cert.p12` + `password.txt`. Depuis le 30/11/2026, celui utilisé est celui créé sur le Mac.
Le copier sur le Mac (AirDrop, clé USB) puis :

```bash
security import cert.p12 -k ~/Library/Keychains/login.keychain-db -P "$(cat password.txt)" -T /usr/bin/codesign
```

Sans lui, le script signe en ad-hoc : ça marche, mais il faut ré-autoriser l'Accessibilité après chaque compilation.

### Installer les outils (une seule fois)

```bash
xcode-select --install                                   # outils Apple (swiftc, codesign)
curl https://sh.rustup.rs -sSf | sh -s -- -y && source ~/.cargo/env
./scripts/build-mac.sh            # compile, crée Traverse.app, l'installe dans /Applications
./scripts/build-mac.sh --publish  # idem + publie dans traverse-releases (nécessite gh)
```

Le certificat de signature (`.signing/` sur le PC Windows, et secrets GitHub `MAC_CERT_P12` / `MAC_CERT_PASSWORD`) n'est pas dans git.
Sans lui, le script signe en « ad-hoc » : ça marche, mais il faut ré-autoriser l'Accessibilité après chaque recompilation locale.

## Publier une version

Monter `version` dans `Cargo.toml`, commit, puis `./release.ps1` (PowerShell) — ou sur Mac : `git tag vX.Y.Z && git push origin main vX.Y.Z`,
attendre la CI, puis `gh release download vX.Y.Z -R NeyRoxWZ/traverse -D dist && gh release create vX.Y.Z dist/* -R NeyRoxWZ/traverse-releases`.
