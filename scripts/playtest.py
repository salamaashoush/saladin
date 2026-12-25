#!/usr/bin/env python3
"""Plays a skirmish in the real client, from the title and back to it, and
photographs each step.

    cargo build -p saladin-client
    python3 scripts/playtest.py --out /tmp/play

The client runs without a window. Orders are given with its own pointer and
keys, held by the script, so this takes the road a player's hand takes: a match
is set up, a town is laid out from the build menu, a wall is drawn, a company is
raised, clicked, and marched to a front drawn on the ground, and the match is
saved, played to its end and left. Every step is checked against the simulation's rows; the
script exits nonzero at the first that fails.
"""

from __future__ import annotations

import argparse
import math
import os
import pathlib
import subprocess
import sys
import time
import tomllib

from devctl import Line, Refused, stop

ROOT = pathlib.Path(__file__).resolve().parent.parent
ME = 1


class Client(Line):
    """A client of our own, run without a window."""

    def __init__(self, out: pathlib.Path, binary: pathlib.Path, port: int, size: str, **more: str) -> None:
        self.out = out
        out.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ)
        env.update(
            SALADIN_DEVCTL=str(port),
            SALADIN_CAPTURE="1",
            SALADIN_CAPTURE_SIZE=size,
            XDG_CONFIG_HOME=str(out / "config"),
            XDG_DATA_HOME=str(out / "data"),
            **more,
        )
        self.log = open(out / "client.log", "w")
        self.process = subprocess.Popen([binary], cwd=ROOT, env=env, stdout=self.log, stderr=self.log)
        super().__init__(port, self.process)

    def act(self, name: str, **request) -> None:
        self.query("act", name=name, **request)

    def hand(self, *steps: dict) -> None:
        self.query("hand", do=list(steps))
        while self.query("client")["script_left"]:
            time.sleep(0.01)
        time.sleep(0.1)

    def button(self, does: str) -> dict | None:
        """The open button whose action starts like this."""
        found = [b for b in self.query("panels")["buttons"] if not b["shut"] and (b["does"] or "").startswith(does)]
        return found[0] if found else None

    def click(self, does: str, seconds: float = 10.0, button: str = "left") -> None:
        at = self.until(f"a button for {does}", lambda: self.button(does), seconds)["at"]
        self.hand({"screen": at}, {"wait": 2}, {"down": button}, {"wait": 1}, {"up": button}, {"wait": 3})

    def shot(self, name: str, **camera) -> None:
        request = {"screenshot": str(self.out / f"{name}.png")}
        if camera:
            request["camera"] = camera
        self.ask(**request)
        print(f"  shot {name}.png")

    def hears(self) -> None:
        """Says what would be playing, were the run not silent."""
        audio = self.query("render")["audio"]
        beds = {bed: round(loud, 2) for bed, loud in audio["beds"].items()}
        print(f"  hears {audio['mood']} {[p['piece'] for p in audio['music']]} {beds}")

    def rows(self) -> dict:
        return self.query("state")

    def until(self, what: str, test, seconds: float = 90.0):
        end = time.time() + seconds
        while time.time() < end:
            found = test()
            if found:
                return found
            time.sleep(0.1)
        raise Refused(f"never happened: {what}")

    def speed(self, times: float) -> None:
        self.query("clock", speed=times)

    def close(self) -> None:
        stop(self.process)
        self.log.close()


def xy(v: dict) -> tuple[float, float]:
    return v["x"], v["y"]


def own(rows: dict, table: str) -> dict[int, dict]:
    """Rows of a table that belong to the player."""
    mine = {k for k, owner in rows["Owner"].items() if owner == ME}
    return {int(k): row for k, row in rows[table].items() if k in mine}


def buildings(rows: dict, kind: str) -> dict[int, dict]:
    return {k: b for k, b in own(rows, "Building").items() if b["kind"] == kind}


SCALE = tomllib.loads((ROOT / "crates" / "sim" / "src" / "scale.toml").read_text())


def tiles(ground: str) -> tuple[int, int]:
    wide, deep = SCALE["ground"][ground]
    return round(wide / SCALE["world"]["tile"]), round(deep / SCALE["world"]["tile"])


SIZES = {"House": tiles("house"), "Store": tiles("house"), "Farm": tiles("field"), "Barracks": tiles("barracks")}


def site(game: Client, kind: str, near: tuple[float, float], taken: set, reach: int = 14) -> tuple[int, int]:
    """The nearest corner tile where the rules allow this building, a lane apart
    from everything placed before."""
    wide, deep = SIZES[kind]
    spots = [(dx, dy) for dx in range(-reach, reach + 1) for dy in range(-reach, reach + 1)]
    for dx, dy in sorted(spots, key=lambda s: s[0] ** 2 + s[1] ** 2):
        x, y = int(near[0]) + dx, int(near[1]) + dy
        ground = {(x + i, y + j) for i in range(-1, wide + 1) for j in range(-1, deep + 1)}
        if ground & taken:
            continue
        if game.query("probe", player=ME, kind=kind, at=[x, y])["fits"]:
            taken |= ground
            return x, y
    raise Refused(f"no room for a {kind}")


TABS = {"House": "Hearth", "Farm": "Food", "Barracks": "War", "Palisade": "Castle", "Wall": "Castle", "Tower": "Castle", "Gatehouse": "Castle", "Stair": "Castle"}


def pick_up(game: Client, kind: str) -> None:
    game.click(f"BuildTab({TABS[kind]})")
    game.click(f"Mode(Build(Plan {{ kind: {kind},")


def lay_out(game: Client, kind: str, corner: tuple[int, int], shot: str | None = None) -> None:
    wide, deep = SIZES[kind]
    middle = [corner[0] + wide / 2, corner[1] + deep / 2]
    pick_up(game, kind)
    game.hand({"at": middle}, {"wait": 3})
    hint = game.query("client")["hint"]
    if hint["fault"]:
        raise Refused(f"{kind} at {corner}: {hint['fault']}")
    if shot:
        game.shot(shot)
    game.hand({"down": "left"}, {"up": "left"})
    game.until(f"a blueprint of a {kind}", lambda: buildings(game.rows(), kind), 10)
    print(f"  {kind} laid out at {corner}")


def standing(game: Client, kind: str, seconds: float = 120.0) -> int:
    def up():
        done = [k for k, b in buildings(game.rows(), kind).items() if b["state"] == "Standing"]
        return done and done[0]

    found = game.until(f"a standing {kind}", up, seconds)
    print(f"  {kind} stands at tick {game.query('tick')['tick']}")
    return found


def sound(game: Client) -> None:
    broken = game.query("invariants")["broken"]
    if broken:
        raise Refused(f"the simulation is broken: {broken[:3]}")
    drawn = game.query("render")
    if drawn["problems"]:
        raise Refused(f"the picture is wrong: {drawn['problems'][:3]}")
    # A shader that does not compile leaves its things out of the picture silently.
    said = (game.out / "client.log").read_text(errors="replace")
    if "failed to process shader" in said:
        raise Refused(f"a shader does not compile, see {game.out / 'client.log'}")


THEATRES = ["Outremer", "Orontes", "Taurus", "Isles"]


def set_up(game: Client, seed: int, theatre: int) -> None:
    game.until("the title", lambda: game.button("Page(Skirmish)"), 60)
    time.sleep(1.0)
    game.shot("0-title")
    game.click("Page(Skirmish)")
    game.click(f"Draft(Theatre({THEATRES[theatre]}))")
    roll = game.until("the map number", lambda: game.button("Draft(Roll)"), 10)
    field = [roll["at"][0] - roll["size"][0] * 1.6, roll["at"][1]]
    game.hand({"screen": field}, {"wait": 2}, {"down": "left"}, {"up": "left"}, {"wait": 2})
    game.hand({"hold": "ctrl"}, {"key": "a"}, {"release": "ctrl"}, {"type": str(seed)}, {"key": "enter"}, {"wait": 3})
    time.sleep(4.0)
    game.shot("0-setup")
    game.click("BeginSkirmish")


def play(game: Client, seed: int, theatre: int) -> None:
    print("skirmish")
    set_up(game, seed, theatre)
    game.until("a match on the screen", lambda: (c := game.query("client"))["screen"] == "Playing" and c["ready"], 120)
    time.sleep(1.0)
    here = game.query("tick")["map"]
    if (here["seed"], here["theatre"]) != (seed, THEATRES[theatre]):
        raise Refused(f"asked for map {seed} of {THEATRES[theatre]} and got {here}")
    rows = game.rows()
    keep = next(iter(buildings(rows, "Keep").values()))["at"]
    home = keep["tx"] + 1.5, keep["ty"] + 1.5
    game.shot("1-start", pos=list(home), zoom=16)
    sound(game)

    print("town")
    taken = {(keep["tx"] + x, keep["ty"] + y) for x in range(-3, 6) for y in range(-3, 6)}
    barracks = site(game, "Barracks", (home[0] + 6, home[1] + 3), taken)
    house = site(game, "House", (home[0] + 1, home[1] + 7), taken)
    farm = site(game, "Farm", (home[0] - 8, home[1] + 2), taken)
    lay_out(game, "Barracks", barracks, "2-plan")
    lay_out(game, "House", house)
    lay_out(game, "Farm", farm)
    game.shot("3-blueprints")
    game.speed(6)
    game.until("a barracks half built", lambda: own(game.rows(), "Raising"), 60)
    time.sleep(3)
    game.shot("4-building")
    hall = standing(game, "Barracks")
    standing(game, "House")
    standing(game, "Farm")
    game.speed(1)
    sound(game)
    game.shot("5-town")

    print("wall")
    pick_up(game, "Palisade")
    y = home[1] + 11
    game.hand({"at": [home[0] - 5, y]}, {"down": "left"}, {"at": [home[0] + 6, y]}, {"wait": 3})
    print("  ", game.query("client")["hint"])
    game.shot("6-wall-plan")
    game.hand({"up": "left"}, {"key": "escape"})
    line = game.until("a line of palisade", lambda: buildings(game.rows(), "Palisade"), 10)
    print(f"  {len(line)} pieces laid out")

    print("company")
    before = set(own(game.rows(), "Company"))
    middle = barracks[0] + 1.5, barracks[1] + 1.5
    game.hand({"at": middle}, {"wait": 3}, {"down": "left"}, {"up": "left"})
    held = game.query("client")["selection"]["building"]
    if held != hall:
        raise Refused(f"a click on the barracks took {held}, not {hall}")
    game.speed(6)

    def can_pay():
        wood, food, gold = (game.rows()["Treasury"][str(ME)][i] for i in (0, 6, 3))
        return wood >= 40 and food >= 100 and gold >= 20

    game.until("the price of a company", can_pay, 180)
    game.shot("7-yard")

    def ordered():
        # The masons draw on the same wood and may be quicker.
        if can_pay():
            game.click(f"Command(Raise {{ at: {hall}, kind: SpearGuard")
            time.sleep(0.3)
        return game.rows()["Yard"][str(hall)]["queue"]

    game.until("the order in the yard's book", ordered, 120)
    fresh = game.until("a new company", lambda: set(own(game.rows(), "Company")) - before, 120).pop()
    print(f"  company {fresh} begins to form at tick {game.query('tick')['tick']}")

    def men(rows: dict) -> list[tuple[float, float]]:
        return [xy(rows["Body"][k]["pos"]) for k, of in rows["Member"].items() if of == fresh]

    def formed():
        rows = game.rows()
        return not rows["Yard"][str(hall)]["queue"] and rows["Route"][str(fresh)]["arrived"]

    game.until("the whole company at its flag", formed, 240)
    game.speed(1)
    time.sleep(1.5)
    ranks = men(game.rows())
    print(f"  {len(ranks)} men formed at tick {game.query('tick')['tick']}")
    first = ranks[0]
    game.shot("7-raised", pos=list(first), zoom=12)
    game.hand({"at": first}, {"wait": 3}, {"down": "left"}, {"up": "left"})
    held = game.query("client")["selection"]["companies"]
    if held != [fresh]:
        raise Refused(f"a click on one of its men took {held}, not [{fresh}]")

    # The middle of the marks is on the small map wherever the places lie.
    marks = [b["at"] for b in game.query("panels")["buttons"] if (b["does"] or "").startswith("LookAt")]
    marks.remove(min(marks, key=lambda m: m[1]))  # the City's badge at the top of the screen
    on_map = [sum(m[k] for m in marks) / len(marks) for k in (0, 1)]
    game.hand({"screen": on_map}, {"wait": 2}, {"down": "left"}, {"wait": 1}, {"up": "left"})
    held = game.query("client")["selection"]["companies"]
    if held != [fresh]:
        raise Refused(f"a click on a panel fell through to the field and took {held}")

    print("march")
    rows = game.rows()
    anchor = xy(rows["Route"][str(fresh)]["anchor"])
    goal = open_ground(game, anchor, 13)
    middle = [(anchor[0] + goal[0]) / 2, (anchor[1] + goal[1]) / 2]
    game.shot("8-selected", pos=middle, zoom=14)
    ahead = goal[0] - anchor[0], goal[1] - anchor[1]
    far = math.hypot(*ahead)
    wing = [goal[0] - ahead[1] / far * 3.2, goal[1] + ahead[0] / far * 3.2]
    game.hand({"at": goal}, {"down": "right"}, {"at": wing}, {"wait": 3})
    game.shot("9-front")
    game.hand({"up": "right"})
    order = game.until("an order", lambda: (o := game.rows()["Orders"][str(fresh)]["now"])["task"] == "March" and o, 5)
    print(f"  marching to {xy(order['at'])}, facing {order['facing']}, {order['files']} abreast")
    time.sleep(2.0)
    game.shot("10-marching")

    def arrived():
        rows = game.rows()
        there = xy(rows["Orders"][str(fresh)]["now"]["at"])
        return all(math.dist(man, there) < 5.0 for man in men(rows))

    game.until("the company on its ground", arrived, 60)
    time.sleep(1.5)
    game.shot("11-arrived")
    sound(game)

    print("save and take up again")
    game.hand({"key": "escape"}, {"wait": 3}, {"key": "escape"}, {"wait": 3})
    game.click("Save")
    was = game.query("tick")
    game.click("Load")
    game.until("the saved match", lambda: (c := game.query("client"))["screen"] == "Playing" and c["ready"], 120)
    now = game.query("tick")
    if was["phase"] == "Paused" and now["tick"] < was["tick"] - 1:
        raise Refused(f"the save goes back from tick {was['tick']} to {now['tick']}")
    game.shot("12-taken-up")
    print(f"  taken up at tick {now['tick']}")


def finish(game: Client, minutes: float) -> None:
    print("to the end")
    game.speed(16)
    game.until("the end of the match", lambda: game.query("tick")["winner"] is not None, minutes * 60)
    game.speed(1)
    time.sleep(1.5)
    print(f"  over at tick {game.query('tick')['tick']}")
    game.shot("13-results")
    game.click("Leave")
    game.until("the title", lambda: game.button("Page(Replays)"), 30)
    time.sleep(1.5)
    game.click("Page(Replays)")
    time.sleep(1.0)
    game.shot("14-chronicles")
    game.click("Back")
    game.until("the title", lambda: game.button("Page(Skirmish)"), 10)


def open_ground(game: Client, start: tuple[float, float], far: float) -> list[float]:
    """Somewhere this far off that men can walk to."""
    for turn in range(16):
        angle = turn * math.tau / 16
        goal = [start[0] + math.cos(angle) * far, start[1] + math.sin(angle) * far]
        way = game.query("path", **{"from": list(start), "to": goal, "player": ME})
        points = [list(start)] + [list(xy(p)) for p in way["points"]]
        if way["reaches"] and sum(math.dist(a, b) for a, b in zip(points, points[1:])) < far * 1.2:
            return goal
    raise Refused("nowhere to march")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, required=True, help="folder for the pictures and the log")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/saladin-client")
    parser.add_argument("--port", type=int, default=7790)
    parser.add_argument("--seed", type=int, default=3)
    parser.add_argument("--theatre", type=int, default=0)
    parser.add_argument("--finish", type=float, default=0, metavar="MINUTES", help="also play to the end, this long at most")
    parser.add_argument("--size", default="1600x900")
    args = parser.parse_args()
    game = Client(args.out, args.binary, args.port, args.size)
    try:
        play(game, args.seed, args.theatre)
        if args.finish:
            finish(game, args.finish)
        print("done")
    except Refused as why:
        print(f"FAILED: {why}")
        return 1
    finally:
        game.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
