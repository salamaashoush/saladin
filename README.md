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
Build before running `shot.sh`; it executes the existing binary without rebuilding.
Prefix the command with `SALADIN_NATIVE=1` to capture the native window and its
configured antialiasing, or `SALADIN_BIN=target/release/saladin-client` to use a release build.

A run started by a script (`SALADIN_CAPTURE`, `SALADIN_AUTO`, `SALADIN_SHOT_PATH`
or `SALADIN_DEVCTL` set) opens no window and no sound device. `SALADIN_NATIVE=1`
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

Every match is generated from one seed, in three layers. Drifting tectonic
plates decide where land is and where mountains chain along their seams. A
climate model — latitude, an elevation lapse rate, and a moisture parcel that
recharges over water and rains out on uplift — decides how warm and how wet
each tile is, with real rain shadows behind the ranges. Biomes then fall out of
a Whittaker lookup on temperature against precipitation, refined for the arid
cases: sand seas need flat ground and a dry fetch, stone pavement takes the
slopes, closed basins hold lakes where it rains and evaporate into salt pans
where it does not.

Each seed also draws one of eight climate archetypes, modelled on real theatres
of the Crusades — Levantine Coast, Fertile Crescent, Arabian Frontier,
Anatolian Upland, River of Egypt, Maghreb Shore, Aegean Reach, Northern
Marches. The map preset picks the geography; the seed picks the weather, and
the weather is most of why one map is a cedar upland and the next a sand sea.
The menu names it before you commit.

That world is not scenery. Gold sits in mineralized rock and in the channel
gravel below it; herds follow the grazing; a shore's fishery depends on whether
it faces open sea, a lake or a river. Farms only take on soil the drainage
actually enriched, so floodplains and oases are worth holding — and marsh drags
at an army that tries to cross it.

## devctl — driving the game from outside

`SALADIN_DEVCTL=<port>` opens a line-delimited JSON socket on
`127.0.0.1:<port>`, so a script or an agent can play the game, read the whole
match back, and assert on the result. Unset, nothing is added: no listener, no
systems, no cost.

```bash
cargo run -p saladin-protocol --bin saladin-headless -- --port 7777 --seed 4
python3 scripts/playtest.py --port 7777 --record /tmp/repro.jsonl

SALADIN_DEVCTL=7777 cargo run -p saladin-client --bin saladin-client   # windowed
```

One request per line, one reply per line — `nc` works. An optional `"id"` is
echoed back so a client can multiplex.

| request | answer |
| --- | --- |
| `{"cmd": {"Train": {"player_id": 1, "kind": "Spearman"}}}` | `{"ok": true, "applied_tick": 4822}` |
| `{"query": "tick"}` | tick, hash, seed, paused, and what this host allows |
| `{"query": "state", "kinds": ["units"], "player": 1, "near": {"pos": [120, 80], "radius": 30}}` | the match as JSON |
| `{"query": "probe", "player": 1, "kind": "Farm", "near": [120, 80], "radius": 6}` | would this placement be accepted, and if not why — a dry run, no tick and no cost |
| `{"query": "probe", "player": 1, "kind": "Wall", "tiles": [[120, 80], [121, 80]]}` | preview an ordered wall line, including spending and access changes from each accepted segment |
| `{"query": "path", "unit": 7, "to": [120, 80]}` | can this unit walk there, by the closure `movement` itself builds |
| `{"query": "terrain", "near": [120, 80], "radius": 14, "player": 1}` | the ground as the sim sees it, drawn, with that player's builder reach overlaid |
| `{"query": "invariants"}` | everything that must never be true, checked in one pass |
| `{"query": "planner", "player": 1000}` | what that bot's brain SAW on its last beat and what it concluded |
| `{"query": "gather", "unit": 7}` | why this hand is not gathering: every node with the gate that refused it |
| `{"query": "render"}` | what the RENDERER thinks it is drawing, and what is wrong with it (client only) |
| `{"query": "clock", "pause_at": 200}` | stop the world at an exact tick, so a frame can be compared (client only) |
| `{"step": 60}` | replies once the 60 ticks have run (headless only) |
| `{"feedback": true}` | every refusal since the last call, with its `PlaceError` |
| `{"screenshot": "/tmp/x.png", "camera": {"pos": [120, 80], "zoom": 6, "yaw": 2}}` | replies once the PNG is on disk |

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
reports `may_step` so a script can tell. There is no `wait` verb — poll with
`step` plus a query, which is what `Devctl.advance()` in the driver does.

### Seeing it

`{"query": "state"}` describes the simulation and can never tell you that a
unit has no mesh, that a razed building left its root behind, or that a hull is
drawn on the beach — which is what a rendering bug looks like from outside.
`{"query": "render"}` answers the other half: one row per drawn thing plus a
`problems` list (orphan roots, rows nothing draws, a model drifted from the row
it draws, a hull off the waterline).

```bash
python3 scripts/visual.py --bless      # record baselines for the scenes
python3 scripts/visual.py              # shoot them again and diff
```

Every pose in the renderer is a function of wall time, so two shots of one
unchanged world are never the same image. `SALADIN_FIXED_DT=0.05` makes the
whole app a function of FRAME COUNT — the sim runs exactly one 20 Hz tick per
frame — and `{"clock": {"pause_at": N}}` stops it on the tick itself rather than
whenever a request happens to arrive. With both, a rerun is bit-identical and a
pixel diff means something. Baselines are LOCAL and gitignored: 16 MB of PNGs
would outweigh the rest of a repo that bakes every pixel of its art
procedurally.

`scripts/soak.py` runs bot matches across seeds and presets and asks
`invariants` after every chunk, plus the things only a watcher can see — a
foundation with a crew that banks no work, a town standing idle. A finding must
survive a second look twenty ticks later before it is printed: the sim is a
state machine mid-stride, and a checker that cries wolf gets ignored.

```bash
python3 scripts/soak.py --seeds 10 --minutes 12            # Continental
python3 scripts/soak.py --seeds 6 --minutes 12 --preset 3  # Archipelago
```

`scripts/devctl.py` is the driver: typed command builders, attribute access
over the capture, reconnect on a dropped socket, and `record()`/`replay()` —
a recording re-runs against a fresh match on the same seed and compares the
hash at every step, so a bug repro is also a regression test.

```python
from devctl import Devctl, Build, Train

with Devctl(port=7777) as g:
    g.cmd(Build(player_id=1, kind="Farm", pos=(12, 30), builders=[peasant]))
    g.step(600)
    farm = g.state(kinds=["buildings"]).buildings_of(1, "Farm")[0]
    assert farm.complete, g.feedback()
    g.screenshot("/tmp/farm.png", camera={"pos": farm.pos, "zoom": 6})
```
