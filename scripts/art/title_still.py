"""Takes the still that stands in front of the title until its scene is drawn.

    cargo build -p saladin-client && python3 scripts/art/title_still.py

Run it again when the land, the art or the light behind the title has changed.
"""

import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from playtest import Client

OUT = ROOT / "crates/client/src/title_still.jpg"
SIZE = "2560x1440"

with tempfile.TemporaryDirectory() as folder:
    game = Client(Path(folder), ROOT / "target/debug/saladin-client", 7839, SIZE, SALADIN_TITLE_STILL="1", SALADIN_QUALITY="ultra")
    try:
        # A shot waits until everything has come; the shadows and the haze still
        # settle for some frames after that.
        game.shot("first")
        time.sleep(4)
        game.shot("still")
        subprocess.run(["magick", f"{folder}/still.png", "-sampling-factor", "4:2:0", "-quality", "88", str(OUT)], check=True)
    finally:
        game.close()
print(f"{OUT} {OUT.stat().st_size // 1024} KB")
