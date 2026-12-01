<p align="center">
  <img src="assets/logo-color.png" width="112" alt="Logo Traverse">
</p>

<h1 align="center">Traverse</h1>

<p align="center">
  <b>Une seule souris et un seul clavier pour tous tes ordinateurs : Windows ⇄ Mac, Windows ⇄ Windows, Mac ⇄ Mac.</b><br>
  Pousse le curseur contre le bord de l'écran : il passe sur l'ordinateur d'à côté, avec ton clavier, ton presse-papier et tes fichiers.
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/NeyRoxWZ/traverse?label=t%C3%A9l%C3%A9charger&color=0a84ff"></a>
  <img alt="Systèmes" src="https://img.shields.io/badge/syst%C3%A8mes-macOS%20%7C%20Windows-lightgrey">
  <a href="LICENSE"><img alt="Licence GPL-3.0" src="https://img.shields.io/badge/licence-GPL--3.0-blue"></a>
</p>

<p align="center">
  <a href="https://github.com/NeyRoxWZ/traverse/releases/latest"><b>⬇ Télécharger</b></a> ·
  <a href="https://neyroxwz.github.io/traverse/"><b>🌐 Site et démo</b></a> ·
  <a href="#fonctions">Fonctions</a> ·
  <a href="#installer">Installer</a> ·
  <a href="#questions-fréquentes">FAQ</a> ·
  <a href="README.md">🇬🇧 English</a>
</p>

<p align="center">
  <img src="assets/how-it-works.svg" width="820" alt="On pousse la souris contre le bord de l'écran du PC, elle apparaît sur le Mac">
</p>

---

## Pourquoi Traverse ?

Tu as un PC Windows et un Mac sur ton bureau, deux portables, ou trois ordinateurs. Tu veux **une seule** souris et **un seul** clavier pour tous, copier sur l'un et coller sur l'autre, sans câble, sans compte, sans abonnement.

Traverse est une petite appli native (quelques Mo, ~0 % de processeur au repos) qui fait exactement ça sur ton réseau local. Ce qui la rend différente :

- **Passage volontaire** : le curseur ne change d'ordinateur que si tu *forces* un instant contre le bord. Il ne saute jamais par accident.
- **Pensée pour les jeux** : aucun passage quand un jeu ou une vidéo est en plein écran, quand une appli cache ou bloque la souris, ou quand une appli de ta liste d'exclusion est au premier plan.
- **Dans tous les sens** : Windows ↔ Mac, Windows ↔ Windows, Mac ↔ Mac.
- **Mac ↔ Windows bien fait** : AZERTY, QWERTZ et QWERTY marchent. Ctrl ↔ Cmd est inversé et les raccourcis courants sont traduits (Alt+Tab → Cmd+Tab, Alt+F4 → Cmd+Q, Win+Maj+S → Cmd+Maj+4…).
- **Privé** : tout reste sur ton réseau, tout est chiffré. Pas de compte, pas de serveur, aucun suivi.

## Fonctions

| | |
|---|---|
| 🖱️ **Souris et clavier partagés** | Jusqu'à **4 ordinateurs**, un par côté de l'écran, dans n'importe quel mélange : Windows ⇄ Mac, Windows ⇄ Windows, Mac ⇄ Mac. |
| 📋 **Presse-papier partagé** | Texte, images (captures comprises), fichiers et dossiers. |
| 📁 **Glisser-déposer** | Un fichier glissé contre le bord arrive sur l'autre ordinateur, dans le dossier de ton choix. |
| 📤 **Envoyer des fichiers, façon LocalSend** | *Envoyer des fichiers…* depuis l'icône, ou clic droit › *Envoyer vers › Traverse* dans l'Explorateur. N'importe quel fichier, plusieurs à la fois. |
| 🔗 **Glisser un lien** | Un lien (ou le cadenas de la barre d'adresse) s'ouvre dans le navigateur de l'autre ordinateur. |
| ⌨️ **Raccourcis traduits** | Les raccourcis Windows et Mac font la même chose de l'autre côté. |
| 🔒 **Verrouillage et veille synchronisés** | Jamais transmis quand c'est l'inactivité qui verrouille. |
| ⏸️ **Pause en un clic** | Depuis l'icône, sur tous les ordinateurs à la fois. |
| 🟢 **Pastille sur l'icône** | Verte : tu pilotes un autre ordinateur. Orange : celui-ci est piloté. |
| 🤝 **Appairage en un clic** | Clique sur **Connecter**, accepte sur l'autre ordinateur. Sans code. |
| 🚨 **Touche panique** | Ctrl+Alt+Échap : chaque ordinateur reprend sa souris. |
| 🌍 **6 langues** | Français, English, Español, Deutsch, Português, Italiano. |
| ☕ **Jamais en veille** | En option : l'ordinateur ne se met plus en veille et l'écran reste allumé. |
| 🔄 **Mises à jour automatiques** | Vérifiées (SHA-256), jamais pendant un pilotage. |

Chaque fonction a son interrupteur dans les réglages.

## Installer

Télécharge la dernière version dans **[Releases](https://github.com/NeyRoxWZ/traverse/releases/latest)** :

| Système | Fichier | Comment |
|---|---|---|
| **Windows 10 / 11** | `Traverse-windows-x64.exe` | Lance-le : Traverse s'installe tout seul (menu Démarrer, Bureau, Applications installées) et démarre avec Windows. |
| **macOS 13+** (Apple Silicon et Intel) | `Traverse-macos.dmg` | Ouvre-le et glisse **Traverse** dans **Applications**. |

Au premier lancement, un petit **assistant** te guide : langue → autorisations (Mac) → trouver ton autre ordinateur → sa place. Installe Traverse sur chaque ordinateur, sur le même Wi-Fi ou la même box. **Tous doivent avoir la même version** : si l'un est en retard, Traverse te dit lequel mettre à jour.

## Questions fréquentes

**C'est vraiment gratuit ?** Oui, gratuit et open source (GPL-3.0). Sans compte, sans cloud, sans suivi.

**Ça marche par Internet ?** Non, seulement sur ton réseau local. C'est ce qui le rend rapide (environ 1 ms) et privé.

**Et avec les jeux ?** Traverse ne change jamais d'ordinateur quand une appli est en plein écran ou quand un jeu cache la souris. Pour un jeu en fenêtre avec un curseur visible, ajoute-le dans *Réglages › Passage › Applis exclues*.

**Les ordinateurs ne se voient pas.** Vérifie qu'ils sont sur le même réseau et que le pare-feu autorise Traverse (Windows le demande au premier lancement). Tu peux aussi taper l'adresse IP de l'autre dans *Réglages › Appareils*.

**Mes données sont-elles en sécurité ?** Rien ne quitte ton réseau, et tout est chiffré avec une clé que seuls tes ordinateurs appairés connaissent. Voir [SECURITY.md](SECURITY.md).

## Pour les curieux

- [Architecture](docs/ARCHITECTURE.md) : comment fonctionne Traverse.
- [Protocole réseau](docs/PROTOCOL.md) : chaque paquet, détaillé.
- [Contribuer](CONTRIBUTING.md) : compiler, traduire, proposer des changements.
- [Historique des versions](CHANGELOG.md).

## Licence

[GPL-3.0](LICENSE) © NeyRox.
