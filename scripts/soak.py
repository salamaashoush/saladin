#!/usr/bin/env python3
"""Plays bots against each other over many maps and reports what goes wrong.

    cargo build --release -p saladin-protocol --bin saladin-headless
    python3 scripts/soak.py --seeds 10 --minutes 30
    python3 scripts/soak.py --seeds 7,31 --theatre Isles --out ~/soak

After every twenty seconds of game time each match is asked for what must never
be true, and watched for what only a watcher sees: a site whose masons get
nothing done, a town standing about, a company that marches without moving. A
finding has to last. It is printed with its map and tick, and the replay of its
match is kept.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import pathlib
import subprocess
import sys
import time

from devctl import Line, Refused, stop

ROOT = pathlib.Path(__file__).resolve().parent.parent
BINARY = ROOT / "target/release/saladin-headless"
CHUNK = 400
# Chunks a thing has to stay wrong for: a minute of game time.
PATIENCE = 3
ROWS = ["Housed", "Member", "Raising", "Settler", "Realm", "Route", "Orders", "Company", "Contact", "Owner", "Mind"]


def broken(line: Line) -> dict[tuple, str]:
    """Rules broken now and still broken a second later. Between two beats a
    hand may hold on to something that has just gone."""
    first = line.query("invariants")["broken"]
    if not first:
        return {}
    line.ask(step=20)
    again = line.query("invariants")["broken"]
    return {("rule broken", str(b)): "" for b in first if b in again}


def standstills(rows: dict, last: dict) -> dict[tuple, str]:
    """What has not moved since the last look, though somebody is at it."""
    out = {}
    before = last.get("Raising", {})
    for site, row in rows["Raising"].items():
        crew = [k for k, s in rows["Settler"].items() if s["work"] == int(site) and s["errand"] == "Working" and s["calling"] == "Building"]
        # Whoever waits for a load that somebody is bringing is not stuck.
        coming = any(s["work"] == int(site) and isinstance(s["errand"], dict) and s["errand"].keys() & {"Fetching", "Hauling"} for s in rows["Settler"].values())
        if crew and not coming and site in before and row["done"] <= before[site]["done"]:
            out["masons get nothing done", site] = f"{len(crew)} at work, {row['done']:.2f} done"
    for player in rows["Mind"]:
        town = [s for k, s in rows["Settler"].items() if rows["Owner"][k] == int(player)]
        # Whoever hides from an enemy at the gate does so by order.
        idle = [s for s in town if s["errand"] == "Idle" and s.get("wait") != "Enemy"]
        if len(town) >= 4 and len(idle) * 2 > len(town):
            out["a town stands about", player] = f"{len(idle)} of {len(town)} idle"
    routes = last.get("Route", {})
    hosts: dict[str, set] = {}
    for man, inside in rows["Housed"].items():
        hosts.setdefault(str(rows["Member"].get(man)), set()).add(inside["host"])
    for company, row in rows["Company"].items():
        route, was = rows["Route"][company], routes.get(company)
        indoors = rows["Orders"][company]["now"]["subject"] in hosts.get(company, ())
        marching = not route["arrived"] and not rows["Contact"][company]["locked"] and not indoors
        if marching and was and not was["arrived"] and route["anchor"] == was["anchor"]:
            task = rows["Orders"][company]["now"]["task"]
            out["a company marches without moving", company] = f"{row['kind']}, {task}, at {route['anchor']}"
    return out


def soak(seed: int, port: int, args: argparse.Namespace) -> tuple[list[str], str]:
    replay = args.out / f"{args.theatre.lower()}-{seed}.replay"
    command = [args.binary, "--port", str(port), "--seed", str(seed), "--theatre", args.theatre]
    command += ["--bots", str(args.bots), "--difficulty", args.difficulty, "--replay", str(replay)]
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    found: dict[str, str] = {}
    tick, end = 0, "still at war"
    try:
        line = Line(port, process)
        last: dict = {}
        runs: dict[tuple, int] = {}
        while tick < args.minutes * 60 * 20:
            tick = line.ask(step=CHUNK)["tick"]
            for (rule, what), detail in broken(line).items():
                found.setdefault(rule, f"tick {tick}: {rule}: {what} {detail}")
            rows = line.query("state", types=ROWS)
            now = standstills(rows, last)
            runs = {key: runs.get(key, 0) + 1 for key in now}
            for (rule, what), run in runs.items():
                if run >= PATIENCE:
                    found.setdefault(rule, f"tick {tick}: {rule}: {what}, {now[rule, what]}")
            last = rows
            winner = line.query("tick")["winner"]
            if winner is not None:
                end = f"team {winner} won at {tick / 1200:.0f} min"
                break
    except Refused as why:
        found["gone"] = f"tick {tick}: {why}"
    finally:
        stop(process)
        said = process.stderr.read().decode().strip()
    if said:
        found["said"] = said[-600:]
    if not found:
        replay.unlink(missing_ok=True)
    return list(found.values()), end


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--seeds", default="6", help="how many, or a comma list of them")
    parser.add_argument("--minutes", type=float, default=20.0, help="game time for each")
    parser.add_argument("--theatre", default="Outremer")
    parser.add_argument("--bots", type=int, default=3)
    parser.add_argument("--difficulty", default="Hard")
    parser.add_argument("--jobs", type=int, default=6, help="matches at once")
    parser.add_argument("--port", type=int, default=7900, help="the first of as many ports as there are maps")
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / "target/soak", help="where replays of bad matches go")
    parser.add_argument("--binary", type=pathlib.Path, default=BINARY)
    args = parser.parse_args()
    seeds = [int(s) for s in args.seeds.split(",")] if "," in args.seeds else list(range(1, int(args.seeds) + 1))
    args.out = args.out.expanduser().resolve()
    args.out.mkdir(parents=True, exist_ok=True)
    began, bad = time.time(), 0
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        matches = {seed: pool.submit(soak, seed, args.port + i, args) for i, seed in enumerate(seeds)}
        for seed, match in matches.items():
            found, end = match.result()
            print(f"map {seed}: {end}, {len(found) or 'nothing'} wrong", flush=True)
            for finding in found:
                print(f"    {finding}", flush=True)
            bad += bool(found)
    print(f"{bad} of {len(seeds)} matches with something wrong, {time.time() - began:.0f} s")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
