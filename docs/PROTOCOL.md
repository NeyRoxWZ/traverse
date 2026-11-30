# Network protocol

Everything happens on **port 24842**, UDP for discovery and input, TCP for bulk transfers. All multi-byte integers are little-endian. Source of truth: [`src/proto.rs`](../src/proto.rs), [`src/net.rs`](../src/net.rs), [`src/bulk.rs`](../src/bulk.rs).

## Packet header

```
"TRV1" (4 bytes) | kind (u8) | sender id (u64)
```

| kind | name | encrypted | transport |
|---|---|---|---|
| 0 | Beacon | no | UDP broadcast + direct |
| 1 | Data (input & control messages) | yes | UDP |
| 2 | Bulk frame | yes | TCP |
| 3 | Pair request | no (key exchange) | UDP |
| 4 | Pair reply | partly (code encrypted) | UDP |

## Beacon (kind 0)

Sent every second to `255.255.255.255:24842`, plus directly to known computers and to a manually configured IP.

```
version u16 | os u8 (1 Windows, 2 Mac) | edge u8 | code tag [8] | name (UTF-8, ≤ 64 bytes)
```

The **code tag** is the first 8 bytes of `SHA-256("traverse/v1/tag/" + code)`: it lets paired computers recognise each other without revealing the code.

## Encryption

Each computer has an 8-character pairing code (`ABCD-EFGH`, 31-symbol alphabet without ambiguous characters, about 40 bits). The key is `SHA-256("traverse/v1/key/" + code)`, used with **ChaCha20-Poly1305**. A message to computer *B* is encrypted with *B*'s code if we know it, otherwise with our own (which *B* knows). The packet header is authenticated as associated data.

## Data (kind 1)

```
salt [4] | counter u64 | ChaCha20-Poly1305(message)        nonce = salt ‖ counter
```

`salt` is random per session, `counter` increases with every packet. The receiver keeps a sliding window of the last 4096 counters per sender: replays and duplicates are dropped, slightly reordered packets are accepted. Every message except mouse motion is sent twice.

| tag | message | content |
|---|---|---|
| 1 | Enter | exit edge u8, position along the edge f32 |
| 2 | Leave | position f32 |
| 3 | Abort | (panic key / disconnect) |
| 4 | Motion | dx i16, dy i16 |
| 5 | Button | button u8, down u8 |
| 6 | Wheel | dx i16, dy i16 (1/120 notch) |
| 7 | Key | USB HID usage u16, down u8 |
| 8 | Clipboard (legacy text) | UTF-8 |
| 9 | Lock | |
| 10 | Sleep | |
| 11 | Enabled | u8 |
| 12 | OpenUrl | UTF-8 (`http://` or `https://` only) |
| 13 | Introduce | edge u8 (bit 7 = update), code length u8, code, name |

## Pairing without a code (kinds 3 and 4)

```mermaid
sequenceDiagram
    participant A as Computer A
    participant B as Computer B
    A->>B: Pair request: A's X25519 public key, A's name
    Note over B: "A wants to connect. Accept?"
    B->>A: Pair reply: accepted, B's X25519 public key,<br/>B's code encrypted with SHA-256("traverse/v1/pair/" ‖ shared secret)
    Note over A: A stores B's code and B's edge
    A->>B: Introduce (encrypted with B's code): A's code, B's place
    Note over B: B stores A's code and the opposite edge
```

Both sides use fresh ephemeral X25519 keys. A passive listener on the network learns nothing. As with any unauthenticated key exchange, the confirmation dialog is what protects against an active attacker: only accept requests you started yourself.

## Bulk transfers (TCP, kind 2)

A connection is a series of `[length u32][frame]`, each frame encrypted with a random 96-bit nonce. Inside a frame: `sequence u32 | type u8 | data`. The first frame must be `HELLO` with a timestamp less than 10 minutes old, and sequence numbers must follow each other.

| type | meaning |
|---|---|
| 1 HELLO | timestamp u64 |
| 2 TEXT | UTF-8 |
| 3 IMAGE | PNG |
| 4 FILES | purpose u8 (0 clipboard, 1 drag & drop) |
| 5 DIR | relative path (`/` separators) |
| 6 FILE | size u64, relative path, followed by CHUNK frames |
| 7 CHUNK | up to 1 MB of the current file |
| 8 END | |

Received paths are sanitised (no absolute paths, no `..`, no drive letters) and name clashes become `name (2).ext`.
