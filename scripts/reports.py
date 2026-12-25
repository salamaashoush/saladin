#!/usr/bin/env python3
"""Reports sent from the running game with its inspector (F12).

    python3 scripts/reports.py list
    python3 scripts/reports.py wait                      # take the next one nobody has
    python3 scripts/reports.py show <id>
    python3 scripts/reports.py reply <id> taken "I have it in hand"
    python3 scripts/reports.py reply <id> answered "The wall was drawn one tile off; fixed"
    python3 scripts/reports.py open <id> --shot out.png  # the same moment, in a game of our own

`wait` gives every report to one reader only, however many wait: the oldest
unclaimed one first. A reply shows in the game at the place the report is
about. An id may be cut short as long as it names one report, and `last` is the
newest.

`open` runs the built game without a window, loads the match of the report,
stands the camera where it stood and holds the clock. With --shot it takes the
picture and ends; without, it goes on listening on --port for scripts/devctl.py
until it is interrupted.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time

from devctl import Line, Refused, stop

ROOT = pathlib.Path(__file__).resolve().parent.parent
CLAIM = "claim.json"
REPLY = "reply.json"
SEAL = ".saladin-report"


def shelf() -> pathlib.Path:
    data = os.environ.get("XDG_DATA_HOME")
    return (pathlib.Path(data) if data else pathlib.Path.home() / ".local/share") / "saladin/reports"


def reports() -> list[pathlib.Path]:
    """Whole reports, oldest first."""
    if not shelf().is_dir():
        return []
    whole = [f for f in shelf().iterdir() if not f.name.endswith(".part") and (f / SEAL).is_file() and (f / "report.md").is_file()]
    return sorted(whole, key=lambda f: f.name)


def find(name: str) -> pathlib.Path:
    known = reports()
    if name == "last" and known:
        return known[-1]
    exact = [f for f in known if f.name == name]
    found = exact or [f for f in known if f.name.startswith(name)]
    if len(found) != 1:
        raise Refused(f"{'no report is' if not found else f'{len(found)} reports are'} called {name}")
    return found[0]


def read(path: pathlib.Path) -> dict:
    try:
        value = json.loads(path.read_text())
    except (OSError, ValueError):
        return {}
    return value if isinstance(value, dict) else {}


def standing(folder: pathlib.Path) -> str:
    said = read(folder / REPLY).get("standing")
    return said or ("taken" if (folder / CLAIM).exists() else "new")


def title(folder: pathlib.Path) -> str:
    with open(folder / "report.md") as page:
        return page.readline().lstrip("# ").strip()


def note(folder: pathlib.Path) -> str:
    lines = (folder / "report.md").read_text().splitlines()
    return "\n".join(line[1:].strip() for line in lines if line.startswith(">"))


def write_reply(folder: pathlib.Path, what: str, text: str) -> None:
    """Swapped in whole, for the game may be reading."""
    with tempfile.NamedTemporaryFile("w", dir=folder, prefix=".reply", delete=False) as draft:
        json.dump({"standing": what, "text": text}, draft)
    os.replace(draft.name, folder / REPLY)


def claim(folder: pathlib.Path) -> bool:
    """True for the one reader who gets it."""
    try:
        with open(folder / CLAIM, "x") as mine:
            json.dump({"pid": os.getpid(), "at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}, mine)
    except (FileExistsError, FileNotFoundError):
        return False
    if not (folder / REPLY).exists():
        write_reply(folder, "taken", "")
    return True


def wait(seconds: float | None) -> int:
    end = None if seconds is None else time.monotonic() + seconds
    while True:
        for folder in reports():
            if standing(folder) == "new" and claim(folder):
                print(folder)
                print(title(folder))
                print(note(folder) or "(no note)")
                print(f"Read {folder / 'report.md'} next.")
                return 0
        if end is not None and time.monotonic() >= end:
            print("no report came", file=sys.stderr)
            return 1
        time.sleep(0.5)


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def program(wanted: pathlib.Path | None) -> pathlib.Path:
    """The newest build, unless one is named."""
    built = [wanted] if wanted else [ROOT / f"target/{kind}/saladin-client" for kind in ("debug", "release")]
    built = [path for path in built if path.is_file()]
    if not built:
        raise Refused("the game is not built: cargo build -p saladin-client")
    return max(built, key=lambda path: path.stat().st_mtime)


def picture_size(folder: pathlib.Path) -> str | None:
    """Width and height as the PNG says them."""
    try:
        head = (folder / "clean.png").read_bytes()[:24]
    except OSError:
        return None
    wide, high = int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")
    return f"{wide}x{high}" if head[:4] == b"\x89PNG" and wide and high else None


def open_report(folder: pathlib.Path, shot: pathlib.Path | None, binary: pathlib.Path | None, port: int | None) -> int:
    crashed = not (folder / "match.war").exists()
    if crashed and not (folder / "match.replay").exists():
        raise Refused("no match was running when this was reported")
    port = port or free_port()
    home = pathlib.Path(tempfile.mkdtemp(prefix="open-", dir=scratch()))
    env = dict(os.environ, SALADIN_DEVCTL=str(port), XDG_CONFIG_HOME=str(home / "config"), XDG_DATA_HOME=str(home / "data"))
    env["SALADIN_REPORT"] = str(folder.resolve())
    env.pop("SALADIN_SOUND", None)
    if size := picture_size(folder):
        env["SALADIN_CAPTURE_SIZE"] = size
    if quality := read(folder / "build.json").get("quality"):
        env["SALADIN_QUALITY"] = quality
    log = home / "client.log"
    with open(log, "w") as said:
        game = subprocess.Popen([program(binary)], cwd=ROOT, env=env, stdout=said, stderr=said)
    try:
        line = Line(port, game)
        end = time.monotonic() + 240
        while True:
            now = line.query("client")
            if now["screen"] == "Playing" and now["ready"] and not line.query("reports")["opening"]:
                break
            if time.monotonic() > end or "was not opened" in log.read_text():
                raise Refused(f"the report did not open, see {log}")
            time.sleep(0.2)
        at = line.query("tick")
        want = read(folder / "state.json")
        if want and int(want["hash"], 16) != at["hash"]:
            raise Refused(f"the match stands at tick {at['tick']} in another state than was reported")
        print(f"tick {at['tick']}, " + ("the last seconds before the crash" if crashed else "the state is the one that was reported"))
        if shot:
            shot = shot.resolve()
            line.ask(screenshot=str(shot))
            print(shot)
            return 0
        print(f"python3 scripts/devctl.py {port} '{{\"query\": \"clock\", \"pause\": false}}'  lets it run on; Ctrl-C ends it", flush=True)
        game.wait()
        return 0
    except KeyboardInterrupt:
        return 0
    finally:
        stop(game)


def scratch() -> pathlib.Path:
    base = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "saladin"
    base.mkdir(parents=True, exist_ok=True)
    return base


def main() -> int:
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    verbs = ask.add_subparsers(dest="verb", required=True)
    verbs.add_parser("list")
    verbs.add_parser("show").add_argument("id")
    waits = verbs.add_parser("wait")
    waits.add_argument("--seconds", type=float, help="give up after this long, with exit code 1")
    reply = verbs.add_parser("reply")
    reply.add_argument("id")
    reply.add_argument("standing", choices=["taken", "answered"])
    reply.add_argument("text", nargs="?", default="")
    opens = verbs.add_parser("open")
    opens.add_argument("id")
    opens.add_argument("--shot", type=pathlib.Path)
    opens.add_argument("--binary", type=pathlib.Path)
    opens.add_argument("--port", type=int)
    args = ask.parse_args()
    try:
        match args.verb:
            case "list":
                for folder in reports():
                    print(f"{folder.name}  {standing(folder):8}  {title(folder)}")
            case "show":
                folder = find(args.id)
                print(folder)
                print((folder / "report.md").read_text())
                if said := read(folder / REPLY):
                    print(f"Reply, {said.get('standing')}: {said.get('text')}")
            case "wait":
                return wait(args.seconds)
            case "reply":
                write_reply(find(args.id), args.standing, args.text)
            case "open":
                return open_report(find(args.id), args.shot, args.binary, args.port)
    except Refused as why:
        print(why, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
