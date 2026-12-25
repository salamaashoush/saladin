# Saladin

A historic real-time strategy game (Crusades era) written in Rust on
[Bevy](https://bevy.org), with deterministic-lockstep multiplayer over TCP.

The repo root is the cargo workspace:

- `crates/sim` — pure deterministic game core (fixed-point math, worldgen,
  pathfinding, combat/economy/AI formulas)
- `crates/protocol` — the simulation as Bevy ECS + lockstep netcode + save/load
- `crates/server` — dedicated relay binary (optional; clients can host)
- `crates/client` — the game: rendering, camera, input, UI

```bash
python3 scripts/prepare_audio.py  # requires FFmpeg and bsdtar; downloads verified CC0 sources
cargo test --workspace
cargo run -p saladin-client --bin saladin-client            # play vs AI
cargo run -p saladin-client --bin saladin-client connect <ip>  # join a LAN game
```

To host a multiplayer game, click **Host Game (LAN)** in the menu; friends
join with `connect <your-ip>`. See `CLAUDE.md` for architecture notes.

The Settlement overview shows idle workers, construction sites and training
orders. Select a worker to inspect their job, or select a building to manage its
production, repairs and upgrades. **Build** opens the construction catalogue;
choosing a structure switches to its placement preview. Research and trade open
from the building that provides them. Escape closes the current panel before
opening the pause menu.

## Procedural assets

Generate the faction models and their UI portraits with Blender:

```bash
blender --background --factory-startup --python-exit-code 1 \
  --python scripts/bake_models/bake.py -- --set all --icons --blend
```

The sources live in `scripts/bake_models`. The bake writes GLB models, transparent
portraits, editable Blender catalogues, and triangle/bounds reports under
`assets/models`. These generated files stay local. `--set buildings`, `--set
units`, and `--set props` select a catalogue; `--only keep_ayyubid,keep_crusader`
limits a bake to named models. `--output` selects a separate output directory.

Buildings use faction-specific masonry and roof forms. Units retain separate
animated limbs, equipment and wheels. Foot soldiers use elbow joints and independent
weapon grips; an archer’s bowstring follows the drawing hand. Mounted rigs
articulate knees and hocks, seat the rider on the saddle, and follow terrain
with their hooves. Unit picking follows the posed model bounds. Stone, timber,
metal, cloth, skin, leather and mail have distinct procedural surface shading;
ownership colors stay on cloth and banners. Shared
meshes and materials keep the models eligible for GPU instancing. A checkout
without baked models uses the built-in procedural fallback meshes.
The title uses [Cinzel](https://github.com/NDISCOVER/Cinzel), distributed with its
[SIL Open Font License](crates/client/assets/fonts/Cinzel-OFL.txt). Interface text
uses Fira Sans.

Asset discovery supports launching outside the repository; `SALADIN_ASSETS_DIR`
selects an explicit asset directory.

The recorded score uses RandomMind's [The Old Tower Inn](https://opengameart.org/content/medieval-the-old-tower-inn)
and Indieteur's [Eye of the Storm](https://opengameart.org/content/eye-of-the-storm-0).
Bow, crossbow, timber and sword sounds use recordings by Ben Jaszczak and Brian
Nelson: [weapon textures](https://opengameart.org/content/medieval-sound-effects-weapon-textures)
and [weapon impacts](https://opengameart.org/content/medieval-sound-effects-weapon-impacts).
These sources are released under CC0. `scripts/audio_sources.json` records their
URLs and checksums. `prepare_audio.py` verifies the originals, balances music
loudness and cuts individual recorded performances into embedded game assets.
The score crossfades when nearby combat begins and holds through brief pauses.

The Blender surface contract uses `UV1.x`: 0 stone, 1 timber, 2 metal, 3 cloth,
4 skin, 5 leather, and 6 mail. Mail’s `UV0` holds circumference and height in
body-height units; the shader filters the ring pattern as its screen size falls.
Pure white vertex colors remain the ownership tint slot throughout AO baking.
Siege wheels advance with travelled distance; ram and mangonel strokes follow
attack cooldowns. Boats keep a single hull mesh with native morph targets for
rowing, sail billow and fishing nets. The GLB loader preserves position and normal
deltas, while each app owns its GPU meshes and morph weights. Conservative bounds
include the animated extremes; picking excludes moving oars outside the hull.
`Launch` child markers locate projectile origins on posed weapons, and
`LaunchSite` markers locate tower and keep firing positions. Fish schools use
surfacing fish and tail motion; an explicit ring appears when selected.

Fortifications have open courtyards, recessed entrances, pierced firing loops,
and distinct tower plans. Ayyubid forms draw on the
[Aga Khan Trust’s Aleppo conservation survey](https://d1zah1nkiby91r.cloudfront.net/s3fs-public/Publications/2008_aktc_aleppo.pdf);
Crusader forms draw on the
[French Ministry of Culture’s Krak archaeological survey](https://archeologie.culture.gouv.fr/crac-chevaliers/en/about-castle).
These are compact game buildings rather than scale replicas. Gate leaves open
for friendly traffic, and knights lower lances through the passage without
changing their movement or combat statistics. `test_fortifications.py` checks
openings, footprints, uncovered courtyards and ram clearance.

The shared Blender geometry tests run with:

```bash
blender --background --factory-startup --python-exit-code 1 \
  --python scripts/bake_models/test_geometry.py
```

During placement, the preview shows the footprint, work or defense coverage,
supply reach, and launch berth. Farm previews report soil quality and harvest
capacity; wall previews report the affordable part of the planned line.

Click a resource in the top bar to inspect its workforce and carried supplies.
Select a gathering crew, field tenders, fishing boats or returning haulers from
that panel, then issue orders directly in the world. Moving and fighting workers
are excluded from the idle-worker shortcut.
Workers can shelter in houses and other garrisonable buildings without dropping
their loads. Hold Ctrl while right-clicking a friendly building to choose shelter
instead of repair. Distant shelter and boarding orders walk to the host first;
their reserved places and approaching passengers appear in the command panel.
Select loaded workers and choose Return goods to bank their cargo and resume
their resource or farm assignment. Right-clicking a healthy, compatible store
issues the same order; Ctrl still chooses shelter.

The perspective camera uses ambient occlusion with temporal antialiasing or
SMAA High. Deterministic screenshot runs use SMAA because temporal jitter continues
between rendered frames even when
the simulation clock is frozen. The screenshot tools render into a fixed
1920 by 1080 target, independent of desktop window tiling. Set
`SALADIN_CAPTURE_SIZE=1500x1650` to check a tall window layout.

A run started by a script (`SALADIN_CAPTURE`, `SALADIN_AUTO` or `SALADIN_DEVCTL`
set) opens no window and no sound device. `SALADIN_NATIVE=1`
gives it a window and `SALADIN_SOUND=1` gives it sound.

New worlds arrange connected land regions, coastlines and gulfs from the seed,
with varied orientations, widths and bends. Tectonics supply the relief; rivers
and lakes have local elevations. Resources follow habitat and exposed geology,
including mineralized bedrock beneath woodland.
Regional uplands feed the erosion and drainage pipeline. Shoreline meshes
separate the riverbed from refracting water; walkers and vegetation follow the
bed while hulls follow the water surface.
Starter resources are placed around actual keep sites. Saved seeds retain their
original terrain, and existing version 4 through 11 saves remain readable. Version 12 saves preserve match totals,
fractional repair and crop growth, boarding approaches, waiting movement orders and versioned world seeds. Older builds refuse state they cannot reconstruct. Multiplayer
requires matching protocol versions, including the revised placement rules.
Starting towns favour connected, buildable ground with room to expand. Nearby
grass, reeds and understory follow the biome and soil; foundations clear that
cover as construction begins.

## The world

Every match is laid from a seed, a theatre and the number of players. The
theatre gives the country: rift valleys and a crusader coast in Outremer, a
river behind a mountain wall in Orontes, high passes and lakes in Taurus, an
island sea in Isles. The seed draws a plan of ranges, rivers, coasts and gates,
seats the players on it at equal distances, and only then raises the ground by
erosion, waters it and plants it. A plan that would favour somebody is thrown
away and the next one is drawn.

Mountains are walls: an army crosses a range at its gates, and each gate can be
shut. Every player finds the same timber, stone, iron, game and fish at the
same walking distance, and the same villages, wells and khans to fight over.
The Holy City lies in the middle of it all. Its walls and houses are solid, its
roads end at its gates, and the level field round it is where it is won.

`cargo run --release -p saladin-sim --example mapsheet -- taurus 1 6 4 out.ppm`
draws six such worlds on one sheet.

## Language models at the table

`saladin-mcp` seats a language model in a match, over the Model Context
Protocol. It plays as a person does: it sees what its side sees, its orders
travel the same way, and each one is answered with what came of it. It can play
against bots, against people, against another model, or as anybody's ally.

```bash
cargo build --release -p saladin-mcp -p saladin-server
claude mcp add saladin -- $PWD/target/release/saladin-mcp
```

Then ask: "play Saladin against an easy bot", or "join the match at
192.168.1.20 as my ally". For a match with people, host one from the game's
menu and give the model the address. Time then runs on while it thinks, and
`delegate` leaves the town, the muster or the battle to a deputy so that it can
keep to the rest. Alone with bots the match stands still between its turns.

`scripts/arena.py` lets models play each other or the bots:

```bash
python3 scripts/arena.py sonnet haiku --seeds 1,2 --minutes 20
python3 scripts/arena.py haiku bot:normal
```

It uses the `claude` command and the quota behind it, stops each player at
`--budget` dollars, and keeps the replays, which the game can show.

## devctl — driving the game from outside

`SALADIN_DEVCTL=<port>` opens a line-delimited JSON socket on
`127.0.0.1:<port>`, so a script or an agent can play the game, read the whole
match back, and assert on the result. Unset, nothing is added: no listener, no
systems, no cost.

```bash
cargo run -p saladin-protocol --bin saladin-headless -- --port 7777 --seed 4
python3 scripts/devctl.py 7777 '{"step": 200}' '{"query": "tick"}'
```

One request per line, one reply per line — `nc` works. An optional `"id"` is
echoed back so a client can multiplex.

| request | answer |
| --- | --- |
| `{"cmd": {"Raise": {"at": 4433, "kind": "SpearGuard", "count": 1}}}` | the tick it will be applied on |
| `{"query": "tick"}` | tick, hash, phase, winner, map, and what this host allows |
| `{"query": "state", "types": ["Company", "Route"], "player": 1}` | the rows of the match by type and id; `ids` narrows further |
| `{"query": "probe", "player": 1, "kind": "Farm", "at": [120, 80]}` | whether this could be built here, and if not why |
| `{"query": "path", "player": 1, "from": [90, 70], "to": [120, 80]}` | whether men can walk there, and the way they would take |
| `{"query": "terrain", "at": [120, 80], "radius": 14}` | the ground around a tile, drawn in characters |
| `{"query": "invariants"}` | every rule of the match that is broken now |
| `{"query": "mind", "player": 2}` | what a bot plans and why |
| `{"query": "hashes"}` | the state hash of each type of row, to find what parted two peers |
| `{"query": "feedback"}` | every refusal since the last call |
| `{"step": 60}` | answers once 60 ticks have run (headless only) |
| `{"screenshot": "/tmp/x.png", "camera": {"pos": [120, 80], "zoom": 6}}` | answers once the PNG is on disk (client only, like all below) |
| `{"query": "render"}` | what is drawn, and what is wrong with it |
| `{"query": "clock", "pause_at": 200}` | stops the world on an exact tick; also `pause` and `speed` |
| `{"query": "client"}` | the screen, the selection, the mode and what the pointer is over |
| `{"query": "panels"}` | every open button, where it is and what it does |
| `{"query": "hand", "do": [{"at": [120, 80]}, {"down": "left"}, {"up": "left"}]}` | moves the game's own pointer and keys |
| `{"query": "speak", "for": 2, "command": "Capitulate"}` | gives an order for the other side of a match on this machine alone |
| `{"query": "memory"}` | what the video memory is spent on |

An error is a value, never a panic: a malformed request answers
`{"ok": false, "error": "..."}` and the game runs on.

**Writes go through `PlayerCommand`.** A request never touches `World`; it
parses into a command and is handed to the lockstep driver beside the local
player's clicks, so an injected order is replicated, ordered and re-simulated
on every peer exactly like a click.
`devctl::a_devctl_driven_peer_stays_hash_identical_to_a_plain_one` runs two
peers in one match, one of them driven over the socket, and compares the state
hash on every one of 1200+ ticks. That test is the whole design.

If a debug action has no `PlayerCommand`, such as "spawn ten knights", append a
new enum variant and bump `PROTOCOL_VERSION`. Bincode encodes variant indices,
so inserting a variant renumbers every later one. Gate the cheat on a flag in
simulation state. An environment variable would let peers disagree about
whether to apply the command and cause a desync. No such variant exists today.

**Reads never mutate.** Every query is a projection taken through
`World::try_query`, which takes `&World` — a read that can mutate is a read
that can desync a peer. The one thing devctl keeps of its own is a mirror of
`CommandFeedback`, because `apply_commands` clears it every tick and a polling
script would otherwise never learn why its order was refused.

**Time.** `step` is headless-only. In a running client time belongs to the
fixed-update clock, and in a match to the lockstep group; `{"query": "tick"}`
reports `may_step` so a script can tell.

### Seeing it

`{"query": "state"}` describes the simulation and can never tell you that a
unit has no mesh, that a razed building left its root behind, or that a hull is
drawn on the beach — which is what a rendering bug looks like from outside.
`{"query": "render"}` answers the other half: one row per drawn thing plus a
`problems` list (orphan roots, rows nothing draws, a model drifted from the row
it draws, a hull off the waterline).

```bash
python3 scripts/visual.py --bless                        # keep what is drawn now
python3 scripts/visual.py                                # shoot again and compare
python3 scripts/visual.py --scenes town --only-shoot     # just the picture
```

`scripts/gallery.py` stands every unit, horse, engine, ship, building, ruin,
prop, plant and effect in front of a close camera and lays the pictures out on
sheets. `--only` takes rooms, `--name` takes parts of a picture's name:

```bash
python3 scripts/gallery.py --out ~/gallery --only units,faces
python3 scripts/gallery.py --out ~/gallery --only states --name keep,wall
```

`SALADIN_FIXED_DT=0.05` gives every frame one tick, and `pause_at` stops the
world on an exact one, so the same build draws the same picture twice. The
pictures to compare with stay on this machine and out of git.

Two scripts play through the interface and photograph every step:
`scripts/playtest.py` builds a town, raises a company and marches it, and
`scripts/battle.py` fights a battle and a siege from the title to the results.

`scripts/soak.py` plays bots against each other over many maps. It asks for
`invariants` every twenty seconds of game time and watches for masons who get
nothing done, towns that stand about and companies that march without moving.
What it finds is printed with its map and tick, and the match's replay is kept.

```bash
cargo build --release -p saladin-protocol --bin saladin-headless
python3 scripts/soak.py --seeds 10 --minutes 30 --theatre Isles
```
