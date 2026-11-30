# Traverse — partage souris/clavier entre PC (plan v0)

## Décisions (30/11/2026)
- Nom : **Traverse**
- Réseau : même box (Wi-Fi/câble) → UDP local + mDNS
- Durée de poussée par défaut : **1 s** (réglable 0,5–10 s)
- v1 inclut : presse-papier partagé, `Ctrl ↔ Cmd` auto, raccourci clavier de passage, glisser-déposer de fichiers

## Idée
Une souris + un clavier pour plusieurs machines (Windows ↔ Mac, Win ↔ Win, Mac ↔ Mac, Linux plus tard).
On pousse la souris contre un bord choisi pendant X secondes → animation "ça force" → la souris passe sur l'autre machine.
Pendant ce temps : la machine source ne réagit plus (souris cachée, clavier avalé), tout est envoyé à la machine cible.
Retour : pousser contre le bord opposé sur la cible.

## Projets existants (référence, pas de copie de code)
- **Deskflow** (ex-Synergy, C++/Qt) — le plus maintenu, Win/Mac/Linux, TLS. Lourd, passage immédiat au bord (pas de "forçage").
- **Input Leap / Barrier** — forks de Synergy, peu ou plus maintenus.
- **Lan Mouse** (Rust, GPL-3) — moderne, léger, chiffrement DTLS. Le plus proche de ce qu'on veut techniquement.
- **Mouse Without Borders** (Microsoft PowerToys) — Windows seulement.
- **Mousehop** — fork de Lan Mouse (2026).

Ce qui nous différencie : passage **intentionnel** (pression + durée réglable + animation), safe pour les jeux, appli minuscule.

## Choix techniques
| Sujet | Choix | Pourquoi |
|---|---|---|
| Langage | **Rust** | binaire natif, ~5-10 Mo RAM, 0 % CPU au repos, multi-OS |
| Réseau | **UDP en LAN** (Wi-Fi ou câble), même réseau | latence ~1 ms. Bluetooth écarté : latence + complexe + pas utile |
| Découverte | **mDNS** (les PC se trouvent seuls) + IP manuelle en secours | zéro config |
| Sécurité | appairage par **code à 6 chiffres** + chiffrement (Noise/ChaCha20) | sinon n'importe qui sur le Wi-Fi tape sur ton clavier |
| Capture Windows | hooks bas niveau `WH_MOUSE_LL` / `WH_KEYBOARD_LL` + Raw Input (deltas) | intercepter et "avaler" les entrées |
| Injection Windows | `SendInput` | standard |
| Capture/injection Mac | `CGEventTap` / `CGEventPost` | demande la permission **Accessibilité** une fois |
| Interface | **icône dans la barre des tâches / barre de menu** + petite fenêtre réglages | sobre |
| Animation | fenêtre overlay transparente, click-through, au bord de l'écran | |

## Détection du "forçage" (anti-bug en jeu)
Passage seulement si TOUT est vrai :
1. curseur collé au bord choisi,
2. la souris continue de pousser dans cette direction (somme des deltas bruts > seuil),
3. pendant la durée réglée (0,5 s → 10 s),
4. curseur **visible** et **pas bloqué** par le jeu (`ClipCursor`, curseur caché = jeu en cours → désactivé),
5. option : liste d'applis/jeux exclus + raccourci clavier de secours (ex. `Ctrl+Alt+→`).
Relâcher avant la fin = annulé, la jauge se vide.

## Animation
- Pendant la poussée : curseur figé au bord, halo/vague élastique qui grossit avec la progression.
- Passage : "pop", le curseur entre côté cible avec un petit glissement.
- Côté source : curseur caché, écran inchangé.

## Clavier
- Touches envoyées en codes physiques (scancodes) → la disposition AZERTY de la cible s'applique.
- Mapping Win → Mac : `Ctrl` ↔ `Cmd` (option), `Win` → `Option`.
- Touche panique : `Ctrl+Alt+Échap` = retour forcé sur la machine locale.

## Étapes
1. **POC Windows** : détection du forçage + overlay d'animation (local, sans réseau).
2. **Réseau** : 2 instances Windows, envoi souris/clavier en UDP.
3. **Mac** : capture/injection + permission Accessibilité.
4. **Appairage + chiffrement + mDNS**.
5. **UI tray** : choix du bord, durée, machine voisine, démarrage auto.
6. **Packaging** : `.exe` installeur (Windows), `.app`/`.dmg` (Mac, Apple Silicon + Intel).
7. Bonus : presse-papier partagé, glisser-déposer fichiers, Linux.

## Limites connues
- Mac : il faudra cliquer "Autoriser" dans Réglages > Confidentialité > Accessibilité.
- Jeux avec anti-cheat (kernel) : on ne touche à rien côté jeu, le hook est standard, mais le passage est désactivé quand le jeu capture la souris.
- Écran de connexion Windows / UAC : l'injection est bloquée par Windows (normal).
- Mac non signé : premier lancement via clic droit > Ouvrir.
