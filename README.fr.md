<p align="center">
  <img src="assets/logo-color.png" width="120" alt="Logo Traverse">
</p>

<h1 align="center">Traverse</h1>

<p align="center">
  <b>Une seule souris et un seul clavier pour ton Mac et ton PC Windows.</b><br>
  KVM logiciel gratuit et open source : partage la souris, le clavier, le presse-papier et les fichiers entre ordinateurs sur ton réseau local.
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><b>⬇ Télécharger</b></a> ·
  <a href="README.md">🇬🇧 English</a>
</p>

---

Tu pousses la souris contre le bord de l'écran, l'écran se déforme, et le curseur **traverse** vers l'autre ordinateur. Le clavier suit. Tu copies sur l'un, tu colles sur l'autre. Tu glisses un fichier contre le bord : il arrive sur l'autre machine.

Traverse est une alternative légère et gratuite à **Synergy**, **Barrier**, **Input Leap**, **ShareMouse** et **Mouse Without Borders**. Il est écrit en Rust, pour **Mac ↔ Windows**, **Windows ↔ Windows** et **Mac ↔ Mac**.

## Fonctions

- 🖱️ **Souris et clavier partagés** : tu pousses contre le bord choisi (gauche, droite, haut ou bas) et le curseur passe sur l'autre ordinateur, avec une animation de déformation de l'écran.
- 🎯 **Passage volontaire** : il faut forcer un instant (de 0,2 à 10 s, réglable), donc jamais de changement par accident.
- 🎮 **Compatible jeux** : aucun passage quand un jeu ou une vidéo est en plein écran, ou quand une appli cache ou bloque la souris. Tu peux aussi exclure des applis par leur nom.
- ⌨️ **Toutes les dispositions de clavier** : AZERTY, QWERTY et QWERTZ fonctionnent. **Ctrl ↔ Cmd** est inversé automatiquement entre Windows et Mac.
- 📋 **Presse-papier partagé** : texte, images (captures d'écran comprises) et fichiers ou dossiers.
- 📁 **Glisser-déposer de fichiers** contre le bord : ils arrivent dans Téléchargements sur l'autre ordinateur.
- 🔗 **Glisser un lien** (ou le cadenas de la barre d'adresse) contre le bord : la page s'ouvre dans le navigateur de l'autre ordinateur.
- 🔒 **Verrouillage et veille synchronisés** : jamais transmis quand c'est l'inactivité qui verrouille.
- ⏸️ **Pause en un clic**, synchronisée sur les deux ordinateurs.
- 🟢 **Pastille sur l'icône** : verte quand tu pilotes l'autre ordinateur, orange quand celui-ci est piloté.
- 🤝 **Appairage simple** : tu cliques sur « Connecter » à côté d'un ordinateur trouvé sur le réseau, puis tu acceptes sur l'autre. Sans code à taper.
- 🔐 **Tout est chiffré** (ChaCha20-Poly1305, échange de clés X25519). Rien ne passe par Internet.
- 🚨 **Touche panique** (Ctrl+Alt+Échap) : chaque ordinateur reprend sa souris.
- 🔄 **Mises à jour automatiques**, vérifiées par SHA-256.

## Installer

Télécharge la dernière version dans **[Releases](https://github.com/NeyRoxWZ/traverse/releases/latest)** :

| Système | Fichier | Comment |
|---|---|---|
| **Windows 10/11** | `Traverse-windows-x64.exe` | Lance-le. Traverse s'installe tout seul (menu Démarrer, raccourci Bureau, « Applications installées ») et démarre avec Windows. |
| **macOS 13+** (Apple Silicon et Intel) | `Traverse-macos.dmg` | Ouvre-le et glisse **Traverse** dans **Applications**. |

Sur Mac, active Traverse dans **Réglages Système › Confidentialité et sécurité** :
- **Accessibilité** : obligatoire.
- **Enregistrement de l'écran** : facultatif, seulement pour l'animation de déformation.

Ensuite, mets les deux ordinateurs sur le même réseau. Sur l'un d'eux, ouvre **Réglages › Appareils**, clique sur **Connecter** à côté de l'autre, et accepte sur l'autre. C'est fini.

## Licence

[GPL-3.0](LICENSE) © NeyRox.
