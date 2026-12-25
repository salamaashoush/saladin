#!/usr/bin/env python3
"""Fights a battle and a siege in the real client, from the title and back to
it, and photographs each turn of it.

    cargo build -p saladin-client
    python3 scripts/battle.py --out /tmp/war

The match is a saved game made by the `castle_save` example and taken up from
the Chronicles page. The player's host is led with the script's own pointer and
keys, the way a player leads it. The other lord has no bot yet, so his orders are
put in through `speak`, which only a match on one machine allows. The script
exits nonzero at the first turn that does not come about.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import pathlib
import struct
import subprocess
import sys
import time

from devctl import Refused
from playtest import ROOT, Client, own, sound, xy

FOE = 2


class War:
    def __init__(self, game: Client, stage: dict) -> None:
        self.game = game
        self.stage = stage
        self.keep = stage["keep"]
        self.host: dict[str, list[int]] = {}
        for kind, company in stage["host"]:
            self.host.setdefault(kind, []).append(company)
        self.army: dict[str, list[int]] = {}
        for kind, company in stage["army"]:
            self.army.setdefault(kind, []).append(company)

    def at(self, x: float, y: float) -> list[float]:
        """Tiles from the Keep, the field lying towards +y."""
        return [self.keep[0] + x, self.keep[1] + y]

    def look(self, name: str, at: list[float], zoom: float) -> None:
        self.game.query("clock", pause=True)
        self.game.ask(screenshot=str(self.game.out / ".aim.png"), camera={"pos": at, "zoom": zoom})
        time.sleep(0.5)
        self.game.shot(name)
        self.game.query("clock", pause=False)
        self.game.hears()

    def aim(self, at: list[float], zoom: float) -> None:
        self.game.ask(screenshot=str(self.game.out / ".aim.png"), camera={"pos": at, "zoom": zoom})
        time.sleep(0.2)

    def take(self, companies: list[int]) -> bool:
        """Clicks one man of each, with shift from the second on. False when
        nobody of them can be pointed at."""
        game = self.game
        game.query("clock", pause=True)
        time.sleep(0.2)
        companies = [c for c in companies if self.men(c)]
        taken: list[int] = []
        for company in companies:
            men = self.men(company)
            self.aim(middle(men), 18)
            for man in men:
                game.hand({"at": man}, {"wait": 3})
                if game.query("client")["hover"]["company"] == company and not self.covered():
                    break
            else:
                print(f"  left {company} behind: no man of it can be pointed at")
                continue
            click = [{"down": "left"}, {"wait": 1}, {"up": "left"}, {"wait": 1}]
            game.hand(*([{"hold": "shift"}] + click + [{"release": "shift"}] if taken else click))
            taken.append(company)
        held = sorted(game.query("client")["selection"]["companies"])
        game.query("clock", pause=False)
        if taken and held != sorted(taken):
            raise Refused(f"asked for {taken} and hold {held}")
        return bool(taken)

    def covered(self) -> bool:
        return self.game.query("client")["panels_hold"]["pointer"]

    def front(self, left: list[float], right: list[float], key: str | None = None) -> None:
        """Draws the line they are to stand on."""
        self.aim([(left[0] + right[0]) / 2, (left[1] + right[1]) / 2 + 2], 22)
        button = self.verb(key)
        self.game.hand({"at": left}, {"down": button}, {"wait": 1}, {"at": right}, {"wait": 2}, {"up": button}, {"wait": 1})

    def send(self, at: list[float], key: str | None = None) -> None:
        self.aim([at[0], at[1] + 3], 18)
        button = self.verb(key)
        self.game.hand({"at": at}, {"wait": 3}, {"down": button}, {"wait": 1}, {"up": button}, {"wait": 1})

    def verb(self, key: str | None) -> str:
        """Takes up a verb by its key. Its place is then shown with the left
        button; without one the right button orders at once."""
        if key:
            self.game.hand({"key": key}, {"wait": 2})
        return "left" if key else "right"

    def foe(self, companies: list[int], task: str, at: list[float] | None = None, subject: int = 0) -> None:
        intent = {"task": task, "subject": subject}
        if at:
            intent["at"] = {"x": at[0], "y": at[1]}
        self.tell({"Order": {"companies": companies, "intent": intent}})

    def tell(self, command: dict | str) -> None:
        self.game.query("speak", **{"for": FOE, "command": command})

    def men(self, company: int, rows: dict | None = None) -> list[tuple[float, float]]:
        rows = rows or self.game.rows()
        return [xy(rows["Body"][k]["pos"]) for k, of in rows["Member"].items() if of == company]

    def heart(self, company: int) -> dict | None:
        return self.game.rows()["Company"].get(str(company))

    def standing(self, piece: int) -> bool:
        b = self.game.rows()["Building"].get(str(piece))
        return bool(b) and b["state"] == "Standing"

    def report(self, what: str) -> None:
        rows = self.game.rows()
        mine = sum(o == 1 for k, o in rows["Owner"].items() if k in rows["Member"])
        his = sum(o == FOE for k, o in rows["Owner"].items() if k in rows["Member"])
        print(f"  tick {self.game.query('tick')['tick']}: {what} ({mine} men against {his})")


def middle(men: list[tuple[float, float]]) -> list[float]:
    return [sum(m[0] for m in men) / len(men), sum(m[1] for m in men) / len(men)]


def take_up(game: Client, stage: dict) -> None:
    game.until("the title", lambda: game.button("Page(Replays)"), 60)
    time.sleep(1.0)
    game.click("Page(Replays)")
    time.sleep(0.5)
    game.shot("00-chronicles")
    game.click("Open(")
    game.until("the match on the screen", lambda: (c := game.query("client"))["screen"] == "Playing" and c["ready"], 120)
    if game.button("EndLessons"):
        game.click("EndLessons")


def battle(war: War) -> None:
    game, field = war.game, war.stage["field"]
    print("the field")
    war.look("01-drawn-up", war.at(0, field + 1), 22)
    spears, bows, horse = war.host["SpearGuard"][:3], war.host["Archers"], war.host["Mamluks"]
    war.take(spears)
    war.front(war.at(-9, field + 3), war.at(9, field + 3), "z")
    war.take(bows)
    war.front(war.at(-6, field + 7), war.at(6, field + 7))
    war.foe(war.army["Sergeants"] + war.army["Crossbows"], "Advance", war.at(0, field + 3))
    war.look("02-orders", war.at(0, field + 1), 20)

    foot = war.army["Sergeants"]

    def met():
        rows = game.rows()
        his = [m for c in foot for m in war.men(c, rows)]
        return any(math.dist(a, b) < 1.6 for c in spears for a in war.men(c, rows) for b in his)

    game.until("the two lines meet", met, 60)
    time.sleep(1.5)
    war.report("the lines meet")
    war.look("03-lines-meet", war.at(0, field + 2), 13)
    sound(game)

    war.foe(war.army["Knights"], "Attack", subject=spears[-1])
    war.take(horse)
    war.send(middle(war.men(foot[0])))
    game.hand({"key": "c"})
    rows = game.rows()
    print("  charge:", [(rows["Orders"][str(c)]["now"]["task"], rows["Company"][str(c)]) for c in horse])
    for n in range(3):
        time.sleep(0.8)
        war.look(f"04-charge-{n}", middle([m for c in horse for m in war.men(c)]), 12)
    war.report("the horse goes in")


def rout(war: War) -> None:
    game = war.game
    foes = [c for group in war.army.values() for c in group]

    def broken():
        nerve = game.rows()["Nerve"]
        return next((c for c in foes if nerve.get(str(c), {}).get("broken") and war.men(c)), None)

    ran = game.until("a company of the enemy breaks", broken, 90)
    time.sleep(1.2)
    war.report(f"{war.heart(ran)['kind']} break and run")
    war.look("05-broken", middle(war.men(ran)), 13)
    war.take(war.host["SpearGuard"][:5] + war.host["Archers"][:2])
    game.speed(3)
    end = time.time() + 60
    while sum(len(war.men(c)) for c in foes) > 9 and time.time() < end:
        marks = [c for c in foes if war.men(c)]
        near = min((m for c in marks for m in war.men(c)), key=lambda m: m[1] * -1)
        war.send(list(near), "z")
        time.sleep(3)
    game.speed(1)
    war.foe([c for c in foes if war.men(c)], "March", war.at(0, 5))
    war.tell({"SetGate": {"building": war.stage["gate"], "stance": "Shut"}})
    war.tell({"Alarm": {"on": True}})
    war.look("06-field-won", war.at(0, war.stage["field"]), 20)
    war.report("the field is won")


def siege(war: War) -> None:
    game, half = war.game, war.stage["half"]
    gate, wall = war.stage["gate"], dict(war.stage["wall"])
    print("the siege")
    spears = [c for c in war.host["SpearGuard"] if war.men(c)]
    fresh, worn = spears[-4:], spears[:-4]
    bows, tools = war.host["Archers"], war.host["Ram"] + war.host["Mangonel"]
    war.take(fresh + worn)
    war.front(war.at(-12, half + 13), war.at(10, half + 13))
    war.take(tools + war.host["Naffatun"] + bows + war.host["Mamluks"])
    war.front(war.at(-11, half + 17), war.at(11, half + 17))
    game.speed(4)

    def drawn_up():
        route = game.rows()["Route"]
        return all(route[str(c)]["arrived"] for c in fresh + tools if war.men(c))

    game.until("the host before the walls", drawn_up, 120)
    game.speed(1)
    war.report("the host stands before the walls")
    here = own(game.rows(), "Building").values()
    home = next(b["at"] for b in here if b["kind"] == "Keep")
    home = [home["tx"] + 1.5, home["ty"] + 1.5]
    war.aim(home, 12)
    game.hand({"key": "n"})
    time.sleep(4)
    war.look("06-the-bell", home, 14)
    game.until("everybody under a roof", lambda: len(game.rows()["Housed"]) > 5, 60)
    war.report("the townsfolk have taken shelter")
    game.hand({"key": "n"})
    war.look("07-before-the-walls", war.at(0, half + 5), 22)
    war.look("08-sheltering", war.at(0, half - 6), 13)

    war.take(tools)
    war.send(war.at(1, half + 0.6))
    war.take(bows)
    war.send(war.at(6.5, half + 0.5))
    war.take(fresh)
    war.send(war.at(-6.5, half + 0.5))
    orders = game.rows()["Orders"]
    for c in [c for c in tools + bows + fresh if war.men(c)]:
        now = orders[str(c)]["now"]
        print(f"  {war.heart(c)['kind']}: {now['task']} {now['subject']}")
    sound(game)
    game.speed(2)
    game.until("a ladder against the wall", lambda: any(l["up"] for l in game.rows()["Ladder"].values()), 120)
    game.speed(1)
    war.look("09-ladders", war.at(-6, half + 1), 12)
    war.look("09-ladders-close", war.at(-6.5, half + 0.5), 5)

    def climbed():
        rows = game.rows()
        up = [k for k, of in rows["Member"].items() if of in fresh and rows["Body"][k]["layer"] != "Ground"]
        return len(up) > 2

    game.until("men on the wall", climbed, 60)
    time.sleep(3)
    war.report("men are on the wall")
    war.look("10-on-the-wall", war.at(-6, half), 6)
    game.speed(8)
    game.until("the gate falls", lambda: not war.standing(gate), 240)
    game.speed(1)
    war.report("the gate is down")
    war.look("11-gate-down", war.at(1, half + 1), 13)

    ram = [c for c in war.host["Ram"] if war.men(c)]
    if ram:
        # It stands in the way of everybody who is to go in.
        war.take(ram)
        war.send(war.at(9, half + 9))
        time.sleep(4)
    # One after another, each to its own ground inside: a line drawn for all of
    # them would reach past the walls on both sides.
    everybody = [c for c in fresh + worn + war.host["Mamluks"] if war.men(c)]
    for n, company in enumerate(everybody):
        if war.take([company]):
            war.send(war.at((n % 3 - 1) * 4, half - 5 - n // 3 * 2), "z")

    def inside():
        rows = game.rows()
        men = [m for c in everybody for m in war.men(c, rows)]
        return sum(m[1] < war.keep[1] + half - 1 and abs(m[0] - war.keep[0]) < half for m in men) > 8

    game.until("men through the breach", inside, 120)
    war.look("12-breach", war.at(1, half - 2), 14)
    time.sleep(4)
    war.report("fighting in the town")
    war.look("13-in-the-town", war.at(1, half - 6), 15)
    sound(game)


def results(war: War) -> None:
    game = war.game
    print("the end")
    war.tell("Capitulate")
    game.until("the results", lambda: game.button("Leave"), 30)
    time.sleep(2)
    game.shot("14-results")
    game.click("Leave")
    game.until("the title", lambda: game.button("Page(Skirmish)"), 30)
    time.sleep(1.5)
    game.shot("15-title")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, required=True, help="folder for the pictures and the log")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/saladin-client")
    parser.add_argument("--port", type=int, default=7790)
    parser.add_argument("--size", default="1600x900")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    stage = make_stage(args.out)
    game = Client(args.out, args.binary, args.port, args.size)
    try:
        take_up(game, stage)
        war = War(game, stage)
        battle(war)
        rout(war)
        siege(war)
        results(war)
        print("done")
    except Refused as why:
        print(f"FAILED: {why}")
        game.shot("failed")
        return 1
    finally:
        game.close()
    return 0


def make_stage(out: pathlib.Path, example: str = "castle_save", title: str = "The castle on the shore", detail: str = "Salama against the Castellan", *more: str) -> dict:
    """A saved game on the shelf, with its cover, as the client would bind it."""
    raw = out / "stage.bin"
    make = ["cargo", "run", "-q", "--release", "-p", "saladin-protocol", "--example", example, "--", str(raw), *more]
    told = subprocess.run(make, cwd=ROOT, check=True, capture_output=True, text=True).stdout
    stage = json.loads(next(line for line in told.splitlines() if line.startswith("{")))
    cover = json.dumps({"title": title, "detail": detail}).encode()
    shelf = out / "data/saladin/saves"
    shelf.mkdir(parents=True, exist_ok=True)
    (shelf / "1.war").write_bytes(b"SLDC" + struct.pack("<I", len(cover)) + cover + raw.read_bytes())
    return stage


if __name__ == "__main__":
    sys.exit(main())
