#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy", "scipy", "soundfile"]
# ///
"""Makes everything the game plays into `assets/audio`: the score, the sounds
of single blows, and the beds of a battle, a town and the sea that loop.

    uv run scripts/prepare_audio.py [--only score|sounds]

Recordings are CC0 and listed with their authors in `audio_sources.json`. The
Ayyubid half of the score is played by `scripts/score/compose.py`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import soundfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/score"))

import compose  # noqa: E402
from players import RATE, band, load  # noqa: E402

SOURCES = json.loads((ROOT / "scripts/audio_sources.json").read_text())
OUT = ROOT / "assets/audio"


# --- fetching ---


def fetch(url: str, path: pathlib.Path, sha: str | None = None) -> None:
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_name(path.name + ".part")
        ask = urllib.request.Request(url, headers={"User-Agent": "curl/8"})
        with urllib.request.urlopen(ask, timeout=120) as reply:
            part.write_bytes(reply.read())
        part.rename(path)
    if sha and hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        raise ValueError(f"{path}: not the file that was chosen")


def gather(cache: pathlib.Path) -> pathlib.Path:
    """Fetches and unpacks all that is missing; returns the samples' folder."""
    with ThreadPoolExecutor(6) as pool:
        jobs = []
        for name, spec in SOURCES["files"].items():
            ending = pathlib.PurePosixPath(urllib.parse.urlparse(spec["url"]).path).suffix
            jobs.append(pool.submit(fetch, spec["url"], cache / "files" / (name + ending), spec["sha256"]))
        vcsl = SOURCES["samples"]["vcsl"]
        tree = cache / f"vcsl-{vcsl['commit'][:12]}.json"
        fetch(f"https://api.github.com/repos/sgossner/VCSL/git/trees/{vcsl['commit']}?recursive=1", tree)
        for row in json.loads(tree.read_text())["tree"]:
            within = "/".join(row["path"].split("/")[2:])
            if row["path"].endswith(".wav") and any(within.startswith(f + "/") for f in vcsl["folders"]):
                url = f"https://raw.githubusercontent.com/sgossner/VCSL/{vcsl['commit']}/{urllib.parse.quote(row['path'])}"
                jobs.append(pool.submit(fetch, url, cache / "vcsl" / within))
        for job in jobs:
            job.result()
    for pack in (cache / "files").iterdir():
        into = cache / "packs" / pack.stem
        if pack.suffix in (".7z", ".zip") and not into.exists():
            into.mkdir(parents=True)
            subprocess.run(["bsdtar", "-xf", str(pack), "-C", str(into)], check=True)
    return cache / "vcsl"


class Shelf:
    def __init__(self, cache: pathlib.Path) -> None:
        self.cache = cache

    def file(self, name: str) -> pathlib.Path:
        return next((self.cache / "files").glob(name + ".*"))

    def one(self, name: str) -> np.ndarray:
        return load(self.file(name))

    def pack(self, name: str, pattern: str) -> list[np.ndarray]:
        paths = sorted(p for p in (self.cache / "packs" / name).rglob("*") if re.fullmatch(pattern, p.name))
        if not paths:
            raise ValueError(f"{name}: nothing like {pattern}")
        return [load(p) for p in paths]


# --- shaping ---


def pitched(x: np.ndarray, by: float) -> np.ndarray:
    """Slower and lower below one, like a tape."""
    return np.interp(np.arange(0, len(x) - 1, by), np.arange(len(x)), x)


def trimmed(x: np.ndarray, longest: float, lead: float = 0.004) -> np.ndarray:
    """From just before the blow to where it is over."""
    level = np.abs(x)
    begin = max(0, int(np.argmax(level > 0.12 * level.max())) - int(lead * RATE))
    x = x[begin : begin + int(longest * RATE)]
    quiet = np.nonzero(np.abs(x) > 0.004 * level.max())[0]
    x = x[: quiet[-1] + 1].copy()
    fade = min(len(x) // 3, int(0.06 * RATE))
    x[-fade:] *= np.linspace(1, 0, fade)
    x[:44] *= np.linspace(0, 1, 44)
    return x


def levelled(x: np.ndarray, loud: float) -> np.ndarray:
    """To one loudness over the loudest tenth of a second, so that takes from
    different rooms sit together."""
    width = min(len(x), RATE // 10)
    power = np.sqrt(np.max(np.convolve(x**2, np.ones(width) / width, "same")))
    return np.tanh(x / (power + 1e-9) * loud)


def layered(*parts: tuple[np.ndarray, float, float]) -> np.ndarray:
    """(sound, seconds from the start, loudness)."""
    out = np.zeros(max(len(x) + int(at * RATE) for x, at, _ in parts))
    for x, at, loud in parts:
        begin = int(at * RATE)
        out[begin : begin + len(x)] += x / (np.abs(x).max() + 1e-9) * loud
    return out


def thump(hz: float, seconds: float) -> np.ndarray:
    t = np.arange(int(seconds * RATE)) / RATE
    return np.sin(2 * np.pi * (hz * t + 1.2 * (1 - np.exp(-24 * t)))) * np.exp(-5 * t / seconds)


def looped(x: np.ndarray, seconds: float, join: float = 1.5) -> np.ndarray:
    """A bed whose end runs into its beginning."""
    count, over = int(seconds * RATE), int(join * RATE)
    x = x[: count + over]
    if len(x) < count + over:
        raise ValueError(f"needs {seconds + join} s and has {len(x) / RATE:.1f}")
    ramp = np.sqrt(np.linspace(0, 1, over))
    out = x[:count].copy()
    out[:over] = out[:over] * ramp + x[count:] * ramp[::-1]
    return out


def even(x: np.ndarray, loud: float) -> np.ndarray:
    return np.tanh(x / np.sqrt(np.mean(x**2)) * loud)


class Bed:
    """A ring of time that sounds are laid round, so it has no seam."""

    def __init__(self, seconds: float, seed: int) -> None:
        self.x = np.zeros(int(seconds * RATE))
        self.seconds = seconds
        self.rng = np.random.default_rng(seed)

    def lay(self, x: np.ndarray, at: float, loud: float) -> None:
        where = (int(at * RATE) + np.arange(len(x))) % len(self.x)
        np.add.at(self.x, where, x / (np.abs(x).max() + 1e-9) * loud)

    def scatter(self, takes: list[np.ndarray], a_second: float, loud: tuple[float, float], pitch: tuple[float, float]) -> None:
        for _ in range(int(a_second * self.seconds)):
            x = takes[int(self.rng.integers(len(takes)))]
            self.lay(pitched(x, self.rng.uniform(*pitch)), self.rng.uniform(0, self.seconds), self.rng.uniform(*loud))


def write(name: str, x: np.ndarray, quality: float = 0.5) -> None:
    path = OUT / f"{name}.ogg"
    path.parent.mkdir(parents=True, exist_ok=True)
    x = np.clip(x, -0.98, 0.98).astype(np.float32)
    with soundfile.SoundFile(path, "w", RATE, 1 if x.ndim == 1 else 2, format="OGG", subtype="VORBIS", compression_level=1 - quality) as out:
        for begin in range(0, len(x), RATE):
            out.write(x[begin : begin + RATE])


# --- what is made ---


def score(shelf: Shelf, samples: pathlib.Path) -> None:
    recorded = ["exploration", "harvest", "bard", "inn", "market", "minstrel", "feast", "battle", "storm", "victory", "defeat"]

    def bring(name: str) -> None:
        # Everything at one loudness, the composed pieces included.
        target = OUT / "score" / f"{name}.ogg"
        target.parent.mkdir(parents=True, exist_ok=True)
        source = shelf.cache / "composed" / f"{name}.wav" if name in compose.PIECES else shelf.file(name)
        shape = "loudnorm=I=-18:TP=-2:LRA=11"
        run = ["ffmpeg", "-v", "error", "-y", "-i", str(source), "-map_metadata", "-1", "-af", shape, "-ar", str(RATE)]
        subprocess.run([*run, "-ac", "2", "-c:a", "libvorbis", "-q:a", "4", str(target)], check=True)

    script = [sys.executable, str(ROOT / "scripts/score/compose.py"), "--samples", str(samples), "--out", str(shelf.cache / "composed")]
    with ThreadPoolExecutor(6) as pool:
        list(pool.map(lambda piece: subprocess.run([*script, piece], check=True), compose.PIECES))
        list(pool.map(bring, [*recorded, *compose.PIECES]))


def cuts(x: np.ndarray, count: int) -> list[np.ndarray]:
    """The single performances in one long recording."""
    block = RATE // 200
    level = np.abs(x[: len(x) // block * block]).reshape(-1, block).max(axis=1)
    loud = np.nonzero(level > 0.035 * level.max())[0]
    groups: list[list[int]] = []
    for at in loud:
        if groups and (at - groups[-1][1]) * block < 0.15 * RATE:
            groups[-1][1] = int(at)
        else:
            groups.append([int(at), int(at)])
    parts = [x[max(0, a * block - 300) : (b + 1) * block + int(0.16 * RATE)] for a, b in groups if 1 < b - a < 200]
    if len(parts) < count:
        raise ValueError(f"expected {count} performances and found {len(parts)}")
    return parts[:count]


def takes(shelf: Shelf, samples: pathlib.Path) -> dict[str, list[np.ndarray]]:
    tools, more, rpg = (lambda p, n=name: shelf.pack(n, p) for name in ("tools", "more", "rpg"))
    anvil = [load(p) for p in sorted((samples / "Anvil").glob("*_v[23]_*.wav"))]
    stones = rpg(r"stones_0[1-4]\.ogg") + more(r".*stones_0\d\.ogg")
    crack, crash = shelf.pack("timber", r"crack\d+.*"), shelf.pack("timber", r"impactwood\d+.*")
    creak, slam = tools(r"wood_squeak.*"), tools(r"wood_slam.*")
    knock = tools(r"wood_hit_0[13468]\.ogg") + more(r".*wood_hit_03\.ogg")
    hammer, nail = tools(r"hammer_0[1-4]\.ogg"), tools(r"wood_hammer_0\d\.ogg")
    thuds = shelf.pack("thuds", r"impact.*\.ogg")
    splashes = shelf.pack("splashes", r"splash_(01|03|05|07|08|11|12|13|14)\.ogg")
    flame = shelf.one("flame")
    n = lambda xs, k: xs[k % len(xs)]
    return {
        # name: takes, longest, loudness
        "bow": [levelled(trimmed(x, 0.6), 0.30) for x in cuts(load(next((shelf.cache / "packs/weapons").rglob("English Longbow Shoot.wav"))), 3)],
        "crossbow": [levelled(trimmed(x, 0.6), 0.32) for x in cuts(load(next((shelf.cache / "packs/weapons").rglob("Crossbow Shoot.wav"))), 3)],
        "clash": [levelled(trimmed(x, 0.8), 0.30) for x in cuts(load(next((shelf.cache / "packs/impacts").rglob("Sabre Norse Sword Blade on Blade.wav"))), 4)]
        + [levelled(trimmed(band(pitched(x, 0.8), None, 7500, 1), 0.7), 0.26) for x in shelf.pack("clashes", r"sword_clash\.[1-8]\.ogg")],
        "haft": [levelled(trimmed(x, 0.5), 0.30) for x in cuts(load(next((shelf.cache / "packs/impacts").rglob("Axe Spear Haft on Haft.wav"))), 3)],
        "thud": [levelled(trimmed(x, 0.4), 0.30) for x in thuds],
        "cry": [levelled(trimmed(pitched(x, 0.80 + 0.04 * (k % 4)), 0.8), 0.26) for k, x in enumerate(shelf.pack("cries", r".*\.flac"))],
        "axe": [levelled(trimmed(x, 0.35), 0.32) for x in knock],
        "pick": [levelled(trimmed(layered((n(hammer, k), 0, 0.5), (x, 0.015, 0.7)), 0.7), 0.28) for k, x in enumerate(stones[:6])],
        "nail": [levelled(trimmed(x, 0.35), 0.30) for x in nail + hammer[1:3]],
        "anvil": [levelled(trimmed(x, 1.3), 0.24) for x in anvil],
        "launch": [
            levelled(layered((pitched(n(creak, k), 0.55), 0, 0.5), (pitched(n(slam, k), 0.6), 0.35, 1.0), (thump(52, 0.5), 0.36, 0.7)), 0.42)
            for k in range(3)
        ],
        "stone": [levelled(trimmed(layered((pitched(x, 0.6), 0, 0.8), (thump(46, 0.6), 0, 1.0), (n(stones, k + 2), 0.12, 0.4)), 1.6), 0.5) for k, x in enumerate(stones[:4])],
        "timber": [levelled(trimmed(x, 1.4), 0.36) for x in crack[:6]],
        "ram": [levelled(trimmed(layered((pitched(n(slam, k), 0.5), 0, 1.0), (thump(48, 0.5), 0, 0.9), (n(crack, k), 0.03, 0.25)), 1.2), 0.5) for k in range(3)],
        "fall": [
            levelled(
                trimmed(layered((pitched(n(crash, k), 0.7), 0, 1.0), (pitched(n(stones, k), 0.5), 0.3, 0.7), (pitched(n(stones, k + 3), 0.45), 0.8, 0.6), (thump(38, 1.4), 0.1, 1.0)), 4.0),
                0.5,
            )
            for k in (1, 2, 4)
        ],
        "splash": [levelled(trimmed(x, 1.2), 0.28) for x in splashes],
        "ignite": [levelled(trimmed(layered((pitched(flame, 0.6 + 0.12 * k), 0, 1.0), (band(thump(60, 0.4), None, 200, 1), 0, 0.5)), 1.0), 0.34) for k in range(3)],
        "gull": [levelled(trimmed(shelf.one(f"gull{k}"), 1.6, 0.05), 0.18) for k in (2, 4, 5, 6)],
    }


def crickets(seconds: float) -> np.ndarray:
    """A few of them, each at his own pitch and pace."""
    bed = Bed(seconds, 5)
    for pitch, every, pulses, loud in ((4150, 0.62, 3, 0.5), (4480, 0.87, 4, 0.35), (3890, 1.31, 2, 0.4), (5200, 0.43, 2, 0.16)):
        t = np.arange(int(0.021 * RATE)) / RATE
        chirp = np.zeros(int((pulses * 0.034 + 0.03) * RATE))
        for k in range(pulses):
            begin = int(k * 0.034 * RATE)
            chirp[begin : begin + len(t)] += np.sin(2 * np.pi * pitch * t) * np.sin(np.pi * t / t[-1]) ** 2
        turns = round(seconds / every)
        for k in range(turns):
            if bed.rng.random() < 0.93:
                bed.lay(chirp, k * seconds / turns + bed.rng.normal(0, 0.01), loud * bed.rng.uniform(0.6, 1.0))
    return bed.x


def beds(shelf: Shelf, made: dict[str, list[np.ndarray]]) -> dict[str, np.ndarray]:
    crowd = shelf.one("crowd")
    trot = shelf.one("trot")

    # A melee is heard as many blows at once with men shouting over them.
    melee = Bed(18, 1)
    melee.scatter(made["clash"], 7, (0.10, 0.5), (0.85, 1.12))
    melee.scatter(made["thud"], 6, (0.10, 0.45), (0.8, 1.1))
    melee.scatter(made["haft"], 3, (0.10, 0.35), (0.8, 1.1))
    melee.scatter(made["cry"], 2.2, (0.08, 0.3), (0.85, 1.05))
    shout = looped(pitched(crowd, 0.92), 18) + looped(pitched(crowd[RATE * 3 :], 0.8), 18)
    melee.x = melee.x + even(band(shout, 140, 4200, 1), 0.1)

    murmur = looped(pitched(crowd, 0.88), 20) + 0.7 * looped(pitched(np.roll(crowd, RATE * 9), 1.06)[: 22 * RATE], 20)
    murmur = band(band(murmur, 160, 900, 1), None, 1100, 1)

    # Sixteen men in step, none of them quite.
    march = Bed(9.6, 2)
    steps = shelf.pack("more", r".*footstep_0[12]\.ogg") + shelf.pack("more", r".*footstep_wet_01\.ogg")
    for k in range(16):
        for _ in range(14):
            x = pitched(steps[int(march.rng.integers(len(steps)))], march.rng.uniform(0.7, 0.95))
            march.lay(band(x, 90, 3800, 1), k * 0.6 + march.rng.normal(0, 0.028), march.rng.uniform(0.2, 0.8))
        march.lay(thump(70, 0.12), k * 0.6, 0.5)
    march.scatter([band(x, 2500, None, 1) for x in made["anvil"][:2]], 2.0, (0.02, 0.05), (1.3, 1.9))

    hooves = Bed(12, 3)
    for k in range(5):
        x = pitched(trot, 1.05 + 0.05 * k)
        hooves.lay(x[: 11 * RATE], k * 2.1, 1.0)
    hooves.x = hooves.x + 0.35 * band(hooves.x, None, 130, 1)

    shore = Bed(24, 4)
    waves = [shelf.one(f"wave{k}") for k in range(1, 5)]
    for k in range(10):
        x = pitched(waves[k % 4], shore.rng.uniform(0.6, 0.85))
        lap = np.hanning(len(x)) ** 0.6
        shore.lay(x * lap, k * 2.4 + shore.rng.normal(0, 0.25), shore.rng.uniform(0.6, 1.0))

    oars = Bed(8.8, 6)
    creaks = shelf.pack("tools", r"wood_squeak.*")
    for k in range(4):
        begin = k * 2.2
        for _ in range(5):
            x = pitched(made["splash"][int(oars.rng.integers(len(made["splash"])))], oars.rng.uniform(0.7, 1.0))
            oars.lay(band(x, 200, 5000, 1), begin + oars.rng.normal(0, 0.04), oars.rng.uniform(0.15, 0.4))
        oars.lay(band(pitched(creaks[k % len(creaks)], 0.5), None, 1800, 1), begin + 0.9, 0.35)
        oars.lay(thump(82, 0.25), begin + 1.15, 0.22)

    fire = Bed(12, 7)
    crackle = shelf.one("fire")
    for k in range(10):
        x = pitched(crackle, fire.rng.uniform(0.7, 1.0))
        fire.lay(x * np.hanning(len(x)) ** 0.4, k * 1.2 + fire.rng.normal(0, 0.2), 1.0)

    return {
        "melee": even(melee.x, 0.16),
        "murmur": even(murmur, 0.12),
        "march": even(march.x, 0.12),
        "hooves": even(hooves.x, 0.14),
        "shore": even(shore.x, 0.12),
        "oars": even(oars.x, 0.10),
        "fire": even(fire.x, 0.12),
        "river": even(looped(band(shelf.one("river"), 120, None, 1)[RATE * 20 :], 24), 0.09),
        "wind": even(looped(band(shelf.one("wind"), None, 2400, 1), 36, 3), 0.10),
        "birds": even(looped(band(shelf.one("birds"), 900, None, 1), 26, 2), 0.07),
        "night": even(crickets(16), 0.05),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--cache", type=pathlib.Path, default=pathlib.Path.home() / ".cache/saladin-audio-sources")
    parser.add_argument("--only", choices=["score", "sounds"])
    args = parser.parse_args()
    samples = gather(args.cache)
    shelf = Shelf(args.cache)
    if args.only != "sounds":
        score(shelf, samples)
    if args.only != "score":
        made = takes(shelf, samples)
        for name, each in made.items():
            for k, x in enumerate(each):
                write(f"takes/{name}-{k}", x)
        for name, x in beds(shelf, made).items():
            write(f"beds/{name}", x, 0.4)
        print({name: len(each) for name, each in made.items()})


if __name__ == "__main__":
    main()
