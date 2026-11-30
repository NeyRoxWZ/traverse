# Traverse

Une souris + un clavier pour plusieurs ordinateurs (Windows ↔ Mac, Windows ↔ Windows, Mac ↔ Mac).
On pousse la souris contre un bord → animation → elle passe sur l'autre machine du réseau local.

- Code : ce dépôt (privé). Versions à installer : [NeyRoxWZ/traverse-releases](https://github.com/NeyRoxWZ/traverse-releases) (public, utilisé par la mise à jour auto).
- Plan : [PLAN.md](PLAN.md)

## Fonctionnement (v0.2)

- Découverte automatique en UDP broadcast (port 24842) sur le réseau local.
- Inactif tant qu'aucun appareil **appairé** n'est connecté (même code d'appairage).
- Messages chiffrés ChaCha20-Poly1305 (clé dérivée du code), anti-rejeu.
- Touches transmises en position physique (HID) : la disposition de la machine cible s'applique. Ctrl ↔ Cmd entre Windows et Mac.
- Retour : pousser le bord opposé sur l'autre machine. Touche panique : Ctrl+Alt+Échap.
- Presse-papier partagé : texte, images et fichiers copiés sur une machine se collent sur l'autre (canal TCP chiffré, même port 24842). Désactivable.
- Glisser-déposer : glisser des fichiers jusqu'au bord et passer → ils arrivent dans Téléchargements sur l'autre machine.
- Verrouillage et veille synchronisés (seulement quand c'est l'utilisateur qui verrouille, pas l'inactivité). Désactivable.
- Icône : pastille verte = tu pilotes l'autre machine, orange = cette machine est pilotée.
- Applis exclues (aucun passage quand elles sont au premier plan) et adresse IP manuelle si la découverte ne marche pas.
- Mise à jour auto : vérifie les releases publiques 20 s après le lancement puis toutes les 6 h, vérifie le SHA-256, remplace l'appli et relance (jamais pendant un pilotage).

## Développer

```powershell
cargo test
cargo build --release
cargo check --target aarch64-apple-darwin   # vérifie le code Mac depuis Windows
```

## Publier une version

1. Monter `version` dans `Cargo.toml`, commit.
2. `.\release.ps1` : tag, build CI (Windows + Mac signé), release publique.

Le certificat de signature Mac est dans `.signing/` (hors git) et dans les secrets GitHub `MAC_CERT_P12` / `MAC_CERT_PASSWORD`. **Ne pas le perdre** : un nouveau certificat obligerait à ré-autoriser l'Accessibilité sur le Mac.
