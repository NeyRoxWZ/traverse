# Security

Traverse controls your mouse and keyboard, so security matters. Here is what it does, and what it doesn't.

## What Traverse does

- **Local network only.** Traverse never contacts a server, except GitHub to check for updates. No account, no cloud, no telemetry.
- **Pairing required.** A computer can only send input to yours after pairing: either you accepted its request, or you typed its code.
- **Everything encrypted.** Mouse, keyboard, clipboard and files are encrypted and authenticated with ChaCha20-Poly1305. Pairing uses an ephemeral X25519 key exchange, so the pairing code never travels in clear text.
- **Replay protection.** Captured packets can't be replayed (per-session counters with a sliding window, timestamped TCP sessions).
- **Safe file transfers.** Received file paths are sanitised: nothing can be written outside the destination folder.
- **Signed updates.** Updates come from this repository's Releases and are checked against their SHA-256 before installation.
- **Panic key.** Ctrl+Alt+Esc (customizable) gives every computer its own mouse back, from any keyboard.

## Limits to be aware of

- The pairing code has about 40 bits of entropy. That's plenty against someone guessing it over the network, but don't share it publicly.
- Pairing confirmations protect you against an active attacker on your network: only accept a "wants to connect" request you started yourself.
- Anyone who can read your settings file (`config.txt`) can read your pairing codes. It is stored in your user folder with normal user permissions.

## Reporting a vulnerability

Please **don't** open a public issue. Use GitHub's private reporting instead: **Security › Report a vulnerability** on this repository. We'll answer as quickly as we can.
