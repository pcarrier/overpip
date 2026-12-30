# Overpip

Overpip is an online card game for two to four players. Offer a game in the lobby, join an open game, or choose **Find a game** to join the oldest open game of the chosen size (or offer one if there is none). Open a finished game to replay it. A game page shows who is on it and offers voice chat to everyone there. To share one screen, choose **Play locally**. In a game for two, three, or four players, use any seat’s robot button in setup or beside the board to hand it to the computer. Choose a difficulty for each seat, enable every seat to watch a game, or adjust the delay and auto-restart. The browser runs both the rules and the bots. Guests can choose a nickname, play immediately, and create a passkey later while keeping the same player identity and games.

## Nicknames and passkeys

Guests can share an unreserved nickname. Creating a passkey reserves the nickname in Overpip, including other capitalizations. Overpip trims surrounding whitespace and compares lowercase names. Guests already using a newly reserved name appear under a generated name while it is reserved. Signing out keeps the reservation. Saving a new nickname moves the reservation immediately and releases the previous name.

Existing passkey accounts keep their names on upgrade. If several already use the same name, the lowest account ID keeps it. The others receive available `Player …` names and can rename themselves. The first account mutation saves these assignments together. Account IDs, passkeys and games stay intact.

An operator can revoke a lost passkey with `bin/admin drop-passkey 'Mira'` on a local Flower instance or `bin/admin --cluster drop-passkey 'Mira'` on K3s. This removes every passkey and session for the current owner, assigns the old account a generated name and releases the nickname. Anyone claiming it gets no access to the former owner's games. The command needs Flower administrator access and is unavailable through the public gateway.

## Rules

- There are 72 cards: four colors, two copies of each value from 1 to 9. Cards show their value as pips. The colors are Ember, Gold, Azure, and Violet, and each color has its own pip shape (circle, square, diamond, ring). With three players, Violet is neutral. With two players, each plays two full colors. With three, each plays one color plus six cards of the fourth, neutral color, which never counts for lines. With four, each plays one color.
- The player who offered the game starts. On your turn, reveal the top card of your deck and play it. The first card of a round goes in the center. Later cards must touch a card by an edge or corner, or cover a card of strictly lower value, whatever its color. The layout must fit within a 6×6 square.
- Line up four cards of one of your colors (five with two players) horizontally, vertically, or diagonally to win the round. The winner sets aside the highest card of that line for the rest of the game. All other cards, covered ones included, return to their owners, who shuffle them into their decks. With three players, played neutral cards are shared out equally and any remainder is discarded. The round winner starts the next round.
- If the next player cannot place their card, the round ends. The player with the most lines of three (four with two players) wins it, and a tie goes to the lowest total of those lines. The winner sets aside the highest card from those lines. If players are still tied, nobody wins the round.
- The first player to win two rounds wins the game.

## Run locally

From the repository root, run:

```sh
nix develop --command process-compose up
```

Process Compose builds the Flower CLI, starts Flower, builds and deploys the game module, builds the browser app with Trunk, and starts the gateway. Everything is Rust; the Nix shell supplies the toolchain, Trunk, wasm-bindgen and binaryen. The first run takes a few minutes. Use `process-compose up -t=false` inside the Nix shell to run without the terminal UI.

Open [http://localhost:4280](http://localhost:4280) and choose local or online play. Local games stay on the device. The online lobby shows active seats under **Your games**, including guest seats moved to your account when you sign in. Use that hostname for passkeys and separate browser profiles to play as different guests. For frontend hot reload, run `trunk serve --proxy-backend http://127.0.0.1:4280/api` from `web` while the stack runs, and set `PUBLIC_ORIGIN` to Trunk's URL when deploying the module if you want passkeys there.

If another local Flower instance is running, set `FLOWER_HTTP_PORT`, `FLOWER_RAFT_PORT`, and `FLOWER_DATA_DIR` to separate values before starting Process Compose. Set `FLOWER_CLI` to an existing `cargo-flower` built from the same Flower revision to skip building it.

`cargo test -p overpip-core` plays thousands of random games against the rules' invariants.

## Upgrading Flower

This checkout uses [Flower v0.0.20261227](https://github.com/ipsomachina/flower/tree/v0.0.20261227) (`wire11-state17-snapshot1-value4`). For a fresh local database, run `export FLOWER_DATA_DIR="$PWD/.local/flower/wire11"` before starting Process Compose. Keep the old directory if you need its data.

`bin/deploy` checks every existing voter before a rolling update. Moving from wire 10 to wire 11 requires a [coordinated restart](https://github.com/ipsomachina/flower/blob/v0.0.20261227/web/docs/guides/operations.html#L139). Verify that each voter has a checksummed `FLRSNP03` snapshot or no snapshot. Drain writes, check `cargo flower transactions` and wait for every voter to apply the full log. Stop the followers before the leader to avoid a leadership transfer during shutdown. Save a copy of each stopped data directory, including the published web files. Start all voters together on the existing directories with the new image. Check membership and game history before reopening traffic. For rollback, use the saved copies. Never start wire 10 on upgraded files.

Older wire7/state12 databases require a [full backup with the old build](https://github.com/ipsomachina/flower/blob/37f277024773516c77ba53eed184735073e016fa/web/docs/guides/backups.html#L61). Stop the old cluster and restore the same manifest into a fresh directory on each voter with the new build. Keep the original data and published web files. Bootstrap only the founding voter with all three Raft addresses, then check membership, database revisions and game history before reopening traffic.

## Deploy to xmit K3s

In the `cc.me` DNS zone, set `overpip` to a **CNAME** for `k8s.xmit.dev.`. That target resolves to the three Kubernetes ingress addresses: `5.9.17.230`, `5.9.17.77`, and `5.9.17.76`.

The target is the K3s fleet in `xmit-dev/sys`. It needs the public Traefik Gateway, the `letsencrypt` issuer, and the `local-path` storage class. Use SSH as `deploy` on all three nodes. Run the command from `nix develop`, which provides its tools. On x86-64 Linux the command uses the local Nix installation. Elsewhere it builds over SSH on i2.

```sh
nix develop --command ./bin/deploy
```

The command uses K3s kubectl over SSH to i0 by default. Pass `--context <xmit-kube-context>` to use a local kubeconfig instead. It builds the OCI image with Nix, uploads and imports it on nodes that need it, deploys Overpip with its Flower module, and waits for HTTPS at [overpip.cc.me](https://overpip.cc.me). Build just the image on an x86-64 Linux Nix builder with `nix build .#oci`.

Voice chat relays through the xmit-dev/sys coturn servers when direct connections fail. Their TURN credentials derive from the secret those relays share (`/var/lib/xmit-turn/auth-secret` on each host). Set `TURN_SECRET`, or save it in `.local/turn-secret`, and the deploy stores it in the `turn` Kubernetes secret. Without that secret, voice chat uses STUN only, and a deploy without either source keeps the existing secret.

The Flower StatefulSet runs one Raft voter and one gateway per node. Each voter has its own 5 GiB `local-path` claim. Flower replicates writes across the cluster and needs two voters for quorum, so the other two nodes can serve requests during a node outage. Kubernetes updates one pod at a time and the disruption budget requires two available pods for voluntary evictions. Local volumes stay on their original nodes.

During a rollout, gateways keep serving the published HTML. The deploy stages the new assets on each volume, deploys the Flower module, then publishes the new HTML. Older hashed assets stay available for tabs already open.


## Architecture

- `core/` holds the rules and the wire types. The Flower module enforces the rules with it, and the browser uses the same code to highlight legal squares and rebuild boards for replay.
- `app/` is the Flower module, the authoritative server. It owns accounts, sessions, passkeys and games. Each browser holds a bearer token, stored only as its hash; the module’s authorization hook turns it into the caller. Moves, joins and passkey ceremonies are single Flower mutations, so concurrent calls cannot take the same seat or play out of turn. Shuffles draw host entropy. A game’s view shows the next card only to the player about to play it, and the move list only once the game is over. Presence is a heartbeat that lapses after 50 seconds unless renewed. Voice chat signaling (offers, answers and ICE candidates) waits in each recipient’s inbox until acknowledged.
- `web/` is the browser app, written with Leptos and compiled to WebAssembly by Trunk. It watches `me`, `lobby`, `history`, `game`, `presence` and `inbox`: Flower pushes a new value whenever anything a query read changes, so moves, joins and nickname changes appear at once. Tabs share the session token through local storage and follow each other’s sign-ins and sign-outs. Passkeys use the browser’s WebAuthn JSON helpers; sign-in on a new device uses a discoverable passkey. A game page sends `here` every 20 seconds and `leave` when it closes. Voice chat is a WebRTC mesh in which the player with the smaller account ID makes the offer. Adding `#voice` to a game’s address joins the voice chat on arrival.
- `gateway/` serves the browser app and forwards `POST /api/{query|mutate|watch}/{method}` to the `app` module of one Flower database, streaming watches back as server-sent events. It holds no Flower credentials. `GET /api/turn` returns the ICE servers for voice chat, with TURN credentials that expire after a day.

The OCI build uses `https://overpip.cc.me` as its passkey origin. For a different deployment, set `OVERPIP_ORIGIN` to the gateway’s HTTPS origin when building the module. `HOST` and `PORT` select the gateway’s listen address, `FLOWER_ENDPOINT` the Flower node, `FLOWER_DATABASE` the database (`overpip` by default), and `OVERPIP_DIST` the built app (`web/dist`). `TURN_SECRET` enables TURN credentials. `TURN_URLS` and `STUN_URLS` override the comma-separated relay and STUN server lists. Keep Flower’s HTTP API reachable only from the gateway.
