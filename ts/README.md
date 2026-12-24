# Saladin TypeScript rewrite

This directory is an incomplete port of the current Rust game. It is not a
playable replacement. The Rust game remains the reference for mechanics,
presentation and performance; the deleted historical TypeScript game is not used.

The implementation currently covers signed 32.32 arithmetic, movement math,
random streams, farming and supply formulas, and entity storage with typed
component columns. `tests/oracle.ts` is compared byte for byte with an executable
that calls the Rust implementations. It covers boundary arithmetic and hashes
after each movement step, not complete game-state hashes.

From the repository root, run `npm install --ignore-scripts` and
`npm run build:math` before the checks. The local `@tsllvm/math` dependency
provides the shared exact BigInt integer square root. Node uses its generated
JavaScript; tsllvm compiles the same TypeScript source for desktop and browser.

Run `python3 ts/ready.py`. It type-checks the TypeScript, compares Node, native
tsllvm and browser WebAssembly results, runs the Rust simulation tests, and
compares identical fixed-point workloads with Rust. A slower tsllvm result fails
the command. `--correctness-only` is a diagnostic, not performance acceptance.
Each run retains its output under `target/ts/ready-*`. `TSLLVM` can name another
compiler binary; the default is `../tsllvm/target/release/tsllvm`.

`python3 ts/math_bench.py --cpu 0` compares variable multiplication and division,
square roots, movement vectors, RNG and FNV hashing against the Rust game code.
Each case first checks identical results in Rust, Node, native tsllvm and browser
WebAssembly, then interleaves native timing samples. Results are kept under
`target/ts/math-*`; any slower case fails performance acceptance.
Both native performance gates use the same CPU target and full LTO for Rust and
tsllvm. The default on x86-64 is `x86-64-v2`; `--target-cpu` changes both builds.
Rust benchmark artifacts use a separate target directory under `target/ts/rust`.

`python3 ts/math_bench.py --suite operators --cpu 0` measures signed and unsigned
64-bit arithmetic, division, remainder, bitwise combinations, variable shifts and
comparisons. `--suite numbers` measures 32-bit multiplication, division and
remainder, plus finite floating-point arithmetic, square roots, rounding and
min/max. Floating-point checks compare the exact result bits; no tolerance is
used. These suites retain the same cross-engine correctness checks and strict
native timing gate. They do not yet cover every math API or special floating-point
value.

Entity storage uses monotonically allocated 64-bit game IDs, dense typed columns
and a sparse ID index. Removal marks rows; compaction preserves ID order and
updates every column together. Slots are transient and must never cross a tick
barrier or become entity references. `length` includes marked rows until
compaction; `isAlive` distinguishes them. Capacity growth and compaction happen
at schedule barriers, outside systems iterating the columns. This is storage
infrastructure, not yet a complete ECS or scheduler.

## Architecture and acceptance

One TypeScript simulation must run in the native server and both clients.
Player commands are its only mutation surface, applied in a deterministic
schedule at the existing 20 Hz cadence. Rendering consumes snapshots and uses
interpolation without writing simulation state. Land and sea remain separate
movement domains. Fixed-point values and IDs retain all 64 bits in storage,
hashes, saves and network messages.

The server owns connection identity, rooms, lobby permissions and canonical
command ordering. Browser and desktop clients use the same WebSocket protocol.
Submissions need bounded sizes, bounded future ticks, explicit duplicate handling,
and deterministic disconnect boundaries. Clients must submit each future batch
once, preserving input gathered while a current tick stalls. Before finalizing
the protocol, port the complete command surface and test real socket sessions,
spoofed identities, delayed input, disconnects, replay and per-tick hash equality.
The new protocol must reject incompatible simulation builds.

Desktop and browser presentation must preserve the existing procedural 3D terrain,
unit rigs, buildings, animation, audio, camera controls, menus, HUD and tooling,
then improve them. Missing rendering capabilities belong in tsllvm's graphics
packages, with native and browser checks. A reduced renderer does not establish
visual parity. Server and graphical clients have not been implemented yet.

Remaining simulation work includes the full roster and stat tables, worldgen,
terrain caches, land and sea pathfinding, formations, combat, morale, construction,
gathering, seasonal crop state, supply state, research, trade, naval cargo, AI,
victory conditions, snapshots, replay and devctl. Existing Rust behavior tests
must be represented by executable cross-target tests before replacement.

Performance acceptance requires matching or beating Rust on equivalent workloads
and equivalent outputs: arithmetic, worldgen, pathfinding, ECS access and structural
changes, complete simulation ticks, networking, rendering, frame-time tails and
memory. Native and browser results must be reported separately. Graphics comparisons
must hold scene content, camera, resolution and quality constant. Microbenchmarks
do not establish whole-game parity.

Compiler improvements must apply generally to tsllvm programs and preserve its
compatibility contract. Saladin-specific branches, hard-coded gameplay constants,
reduced precision and benchmark-only implementations are not acceptable. BigInt
optimization must cover general arithmetic across sizes and signs, not create a
separate fixed-point backend for this game.
