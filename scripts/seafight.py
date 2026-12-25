#!/usr/bin/env python3
"""Fights at sea in the real client and photographs it: the fleets in line, the
ram, the boarding, the fire, and a harbour shut.

    cargo build -p saladin-client
    python3 scripts/seafight.py --out DIR

The match is a saved game made by the `sea_save` example. Orders on both sides
are put in through `speak`. Exits nonzero at the first thing that does not come
about.
"""

from __future__ import annotations

import argparse
import pathlib
import sys
import time

from battle import make_stage, take_up
from devctl import Refused
from playtest import ROOT, Client


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, required=True, help="folder for the pictures and the log")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/saladin-client")
    parser.add_argument("--port", type=int, default=7792)
    parser.add_argument("--size", default="1600x900")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    stage = make_stage(args.out, "sea_save", "The roadstead", "Salama against the Emir")
    game = Client(args.out, args.binary, args.port, args.size)
    owner = lambda ship: game.rows()["Owner"].get(str(ship))

    def order(player: int, ship: int, task: str, subject: int = 0, at: list[float] | None = None) -> None:
        intent = {"task": task, "subject": subject}
        if at:
            intent["at"] = {"x": at[0], "y": at[1]}
        command = {"Order": {"companies": [ship], "intent": intent}}
        if player == 1:
            game.ask(cmd=command)
        else:
            game.query("speak", **{"for": player, "command": command})

    def look(name: str, at: list[float], zoom: float) -> None:
        game.query("clock", pause=True)
        game.ask(screenshot=str(args.out / ".aim.png"), camera={"pos": at, "zoom": zoom})
        time.sleep(0.5)
        game.shot(name)
        game.query("clock", pause=False)
        game.hears()

    def place(ship: int) -> list[float]:
        rows = game.rows()
        man = next(k for k, of in rows["Member"].items() if of == ship)
        at = rows["Body"][man]["pos"]
        return [at["x"], at["y"]]

    try:
        take_up(game, stage)
        ours, theirs = ([s[1] for s in stage[side]] for side in ("ours", "theirs"))
        middle, quay = stage["middle"], stage["quay"]
        look("01-in-line", middle, 26)
        look("02-ours", place(ours[1]), 11)
        look("03-theirs", place(theirs[1]), 11)
        for n in (0, 1, 2):
            order(1, ours[n], "Attack", theirs[n], place(theirs[n]))
            order(2, theirs[n], "Attack", ours[n], place(ours[n]))
        time.sleep(3)
        look("04-closing", middle, 20)
        game.until("a deck being fought over", lambda: game.rows().get("Boarded"), 60)
        look("05-boarding", place(int(next(iter(game.rows()["Boarded"])))), 10)
        game.until("a ship sunk or taken", lambda: any(owner(s) != 2 for s in theirs[:3]) or any(owner(s) != 1 for s in ours[:3]), 120)
        look("06-taken", middle, 22)
        for ship in ours:
            if owner(ship) == 1:
                order(1, ship, "Attack", theirs[3], place(theirs[3]) if owner(theirs[3]) else quay)
        game.speed(4)
        game.until("the harbour shut", lambda: str(stage["harbour"]) in game.rows().get("Blockaded", {}), 120)
        game.speed(1)
        look("07-harbour-shut", quay, 20)
        print("done")
    except Refused as why:
        print(f"FAILED: {why}")
        game.shot("failed")
        return 1
    finally:
        game.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
