#!/usr/bin/env python3
"""Times the client while two great hosts fight in the open.

    cargo build --release -p saladin-client
    python3 scripts/throng.py --out /tmp/throng [--men 750]

Prints frame time, simulation time and the slowest GPU spans as the lines close.
"""

from __future__ import annotations

import argparse
import os
import pathlib
import re
import statistics
import sys
import time

from battle import make_stage, take_up
from devctl import Refused
from playtest import ROOT, Client


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, required=True)
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/release/saladin-client")
    parser.add_argument("--port", type=int, default=7795)
    parser.add_argument("--size", default="2560x1440")
    parser.add_argument("--men", type=int, default=750, help="men a side")
    parser.add_argument("--seconds", type=int, default=40)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    stage = make_stage(args.out, "throng_save", "The plain", "Two hosts", str(args.men))
    os.environ["SALADIN_PERF"] = "1"
    game = Client(args.out, args.binary, args.port, args.size)
    try:
        take_up(game, stage)
        for zoom, name in ((60, "all"), (24, "near")):
            game.shot(name, pos=stage["keep"], zoom=zoom)
            game.query("clock", pause=False)
            from_line = len((args.out / "client.log").read_text().splitlines())
            time.sleep(args.seconds / 2)
            lines = (args.out / "client.log").read_text().splitlines()[from_line:]
            spent = [float(m[1]) for line in lines if (m := re.search(r"\(([\d.]+)ms\)", line))]
            print(f"{name}: {statistics.median(spent):.1f} ms a frame, worst twentieth {sorted(spent)[-len(spent) // 20]:.1f}")
            print("  " + [line for line in lines if line.startswith("PERF")][-1])
            game.shot(f"{name}-after")
    except Refused as why:
        print(f"FAILED: {why}")
        return 1
    finally:
        game.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
