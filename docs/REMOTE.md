# Reaching Sortlens on your computer from the phone

The phone can run its whole shell on the library of a computer you own (`docs/MOBILE_PLAN.md`,
"Library sources (SL-J11)"). That computer is yours: there is no account, no relay and no cloud
in the middle. The phone reads it over the same pinned-TLS pairing that sends photographs to it,
and it reads its last copy when the computer is away.

This guide covers the part the screens cannot: putting the two machines on a network and proving
the wire before a pairing code is spent. It says what is safe, what is never supported, and what
the phone will say when it cannot reach the computer.

## What runs where

- The computer runs `sortlens-server --library DIR`. That process owns the library and answers
  a restricted allow-list of command-registry reads and writes (`docs/ARCHITECTURE.md` §10);
  the phone sends `POST /api` with a scoped bearer token.
- The phone's **Settings → Library source** names that computer. Pairing is one six-digit code
  and leaves a token on the phone; it is not an account.
- The phone's shell does not know which library it is reading. A source chip above the canvas
  names the active one and its connection state.

## 1. Put the two machines on one network

Two shapes are supported, and only these two:

- **The same local network.** The phone and the computer are on one Wi-Fi or Ethernet network.
  This is the simplest shape and the one `--announce` exists for.
- **A private network you already run.** WireGuard, Tailscale or any other VPN or overlay that
  connects the two machines works exactly as a LAN does once it is up: give the phone the
  address the overlay assigns to the computer, and pin the certificate it prints. Sortlens
  neither bundles nor configures a VPN, and it never claims the library is reachable "from
  anywhere": how far the wire reaches is what the network you already own gives it.

Nothing else is a supported network. There is no public relay, no rendezvous server and no port
mapping in this product, and the guide below never asks you to create one.

## 2. Start the server where the phone can reach it

```
sortlens-server --library DIR --bind lan
```

- Without a flag the server binds loopback only and prints `deployment loopback only; nothing on
  the network can reach this library`. That default is deliberate: a server nobody asked to
  expose is not exposed.
- `--bind lan` serves the port on every interface, over a self-signed TLS identity it mints
  beside the library. The start prints `tls fingerprint sha256:…`; the phone pins exactly that
  value and refuses any other identity at that address, so a machine that answered instead of
  yours cannot collect the token.
- `--announce` (which needs `--bind lan`) also beacons the computer's name over UDP, so the
  phone's **Find** lists it on the local network. The beacon carries the name and the printed
  fingerprint, never the code.
- `--allow-plaintext-lan` is the one way back to plain HTTP. It exists for a private network
  someone deliberately accepts: the pairing code and bearer tokens then cross the network
  unencrypted, no `sortlens://pair` link is printed, and the phone refuses a plain link to any
  address that is not the machine it runs on. Do not use it over a network you do not control.

A VPN or overlay start uses the same command if the overlay reaches the machine's interfaces;
the address to give the phone is the overlay's, not the LAN's.

## 3. Open the pairing link

The start prints the pairing code and, below it, one line holding the same four fields:

```
pairing-link sortlens://pair?host=192.168.1.20&port=52114&code=448821&fingerprint=sha256:…
```

Opening that line hands it to Sortlens on either phone: the form is filled with the address, the
port, the pinned certificate and the code, and the connect page opens. Filling is not pairing —
**Test** and **Pair** are still your taps, and a phone that already has a computer is not
re-pointed by a link it opens.

The iPhone registers the scheme in its bundle and its scene delegate forwards the URL. Android
declares the same scheme on a small activity that draws nothing and finishes at once; `cargo
xtask android` writes that activity's Java and the manifest beside it. Android starts an app for
*any* `sortlens:` link, so a mistyped or stale one is read and refused rather than filled in: the
form is left exactly as it was and the app says so. Nothing about a bad link can close it.

When the start's output is a terminal, the same link is painted under that line as a QR code —
black modules on white with the margin a scanner needs — so the iPhone's camera can open the link
without anything being typed. It is the very same `sortlens://pair` string, not a second payload.
A start whose output is redirected to a file prints only the `pairing-link` line, with no escape
codes, because that is the line a script reads.

The code lives ten minutes. When it expires the server prints a new `pairing` code and a new
`pairing-link`; the certificate fingerprint does not change, so a typed address usually needs
only the new code.

## 4. Test, then pair

**Test** asks `GET /health` over the same pinned wire the library will use, so a success is
evidence the phone can read this computer rather than a guess. **Pair** spends the code on
`POST /pair` and stores the returned token in the phone's secret store.

The token's reach is the scope the server granted at pairing time: reading and browsing a
library, sending photographs to it, annotations and culls, and — only when the server was
started with `--allow delete` — moving originals to the computer's Trash. A pairing never
grants deleting originals.

## When the computer does not answer

The source chip and Settings report what the last wire answer said:

- **not checked yet** — a pairing exists but nothing has been asked this launch.
- **reachable** — the computer answered. Settings dates the copy: `Last synced …`.
- **away** — the last read was refused. The shell paints the last copy with its age rather
  than an empty grid, and the host asks again after five seconds, ten, twenty, forty and then
  a minute, starting over when a read lands.

If it stays away, check in this order: the server is running; both machines are on the same
network (an overlay's address is not the LAN's); the address in Settings is the one the server
printed; and the fingerprint matches the server's start line. A wrong fingerprint is refused
before the code is sent.

## Giving the pairing back

The phone's Send section offers **Revoke on the desktop** beside **Forget**. Revoke asks the
computer to remove the row of exactly the token it presented — the API's one route outside the
allow-list, because it asks for no library command — and the phone forgets the pairing only
after the computer says the row is gone. **Forget** on its own drops the phone's copy; if the
phone is lost or wiped, revoke from another paired device or delete the row from
`remote-tokens.json` on the computer. **Clear local data** removes this phone's caches, the
mirror and the pairing.

## What this does not do, yet

- No public access, no port-forwarding and no public relay. The server is for your own network,
  and the port must never be forwarded from a router to the Internet.
- Android keeps its token and the pinned fingerprint sealed together into one `0600` document
  beside its catalogue (`secrets.sealed`), under an AES-256-GCM key the AndroidKeyStore makes and
  never hands out; the plaintext file an earlier build wrote is read once and drained. Where a
  phone's key store refuses to make the key it keeps its token in a `0600` file beside its
  catalogue instead of losing the pairing, and only then is the token readable by anything that
  can read the app's storage. When a key store refuses to replace a sealed document, that
  document is retired and the secrets it held move into the `0600` file with the newer one, so a
  re-pair's token is the one read back rather than the sealed token it replaced. Forgetting is the
  same rule in reverse: when the key store will not replace a document for a revocation, that
  document is retired and the secrets it still held move into the `0600` file, so a forgotten token
  is read back from neither copy. The framework calls are not yet exercised on a device (this
  project has no Android device).
- Both libraries configured does not mean one merged timeline by default; each keeps its own
  identity and cache, one is active at a time, and the merged view is an owner opt-in.

## The facts this guide is held to

`cargo xtask docs` fails when this file stops naming the pairing link (`sortlens://pair`), the
flag that serves another machine (`--bind lan`) or the plaintext route it refuses
(`--allow-plaintext-lan`), because a rename in the server that this guide did not follow would
leave a person following instructions that no longer work.
