#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy", "scipy", "soundfile"]
# ///
"""Writes the Ayyubid score. Everybody plays the same tune in his own way, over
an iqa' on the drums, as an ensemble of the time would.

    uv run scripts/score/compose.py --samples DIR --out DIR [piece ...]

DIR holds the folders of the Versilian Community Sample Library that `players`
names. Pieces come out as 44.1 kHz stereo WAV.
"""

from __future__ import annotations

import argparse
import pathlib
import re
from dataclasses import dataclass, field

import numpy as np
import soundfile

from players import RATE, Sampled, band, echo, hall, load, oud_string, reed

BAYATI = (0, 150, 300, 500, 700, 800, 1000)
RAST = (0, 200, 350, 500, 700, 900, 1050)
HIJAZ = (0, 100, 400, 500, 700, 800, 1000)
NIKRIZ = (0, 200, 300, 600, 700, 900, 1000)
SABA = (0, 150, 300, 400, 700, 800, 1000)
AJAM = (0, 200, 400, 500, 700, 900, 1100)
D3, C3 = 146.83, 130.81


@dataclass
class Note:
    at: float
    long: float
    cents: float


def tune(text: str, maqam: tuple[int, ...]) -> list[Note]:
    """Reads `degree+cents:length`. Degree 8 is the octave, 0 the note under
    the tonic, `r` a rest; lengths are in beats of the drum."""
    notes, at = [], 0.0
    for word in text.replace("|", " ").split():
        degree, shift, long = re.fullmatch(r"(r|-?\d+)([+-]\d+)?(?::([\d.]+))?", word).groups()
        length = float(long or 1)
        if degree != "r":
            octave, step = divmod(int(degree) - 1, 7)
            notes.append(Note(at, length, 1200 * octave + maqam[step] + int(shift or 0)))
        at += length
    return notes


def beats(text: str) -> float:
    return sum(float(w.partition(":")[2] or 1) for w in text.replace("|", " ").split())


def even(takes: list[np.ndarray]) -> list[np.ndarray]:
    """Drums were recorded at any level; what stays is how a take was struck."""
    return [x / np.abs(x).max() * 0.7 for x in takes]


@dataclass
class Band:
    """The players, and the drums sorted by how they sound."""

    samples: pathlib.Path
    tools: dict = field(default_factory=dict)

    def __getattr__(self, name: str):
        if name.startswith("_") or name in ("samples", "tools"):
            raise AttributeError(name)
        if name not in self.tools:
            self.tools[name] = self.fetch(name)
        return self.tools[name]

    def fetch(self, name: str):
        s = self.samples
        match name:
            case "qanun":
                return Sampled(s / "Dan Tranh/Normal", r"^([A-Ga-g]#?\d)_f_")
            case "ney":
                return Sampled(s / "Baroque Tenor Recorder/Sustain", r"_Sus_([A-G]#?\d)_")
            case "low_ney":
                return Sampled(s / "Baroque Bass Recorder/Sustain", r"_Sus_([A-G]#?\d)_")
            case "rebab":
                return Sampled(s / "Psaltery, Bowed and Plucked/LongBow", r"_([A-G]#?\d)_Main")
            case "darbuka":
                return self.drums(s / "Darbuka", "Darbuka_{}_hit_vl{}_rr*.wav")
        raise KeyError(name)

    def drums(self, folder: pathlib.Path, pattern: str) -> dict[str, list[np.ndarray]]:
        """Strokes by brightness: the dullest is the doum, the sharpest the tek."""
        kinds = []
        for n in range(1, 6):
            takes = even([load(p) for v in (1, 2) for p in sorted(folder.glob(pattern.format(n, v)))])
            power = np.abs(np.fft.rfft(takes[-1], 1 << 16))
            hz = np.fft.rfftfreq(1 << 16, 1 / RATE)
            kinds.append(((power * hz).sum() / power.sum(), takes))
        kinds.sort(key=lambda k: k[0])
        return {"D": kinds[0][1], "k": kinds[-2][1], "T": kinds[-1][1]}

    def stroke(self, kind: str) -> list[np.ndarray]:
        if kind not in self.tools:
            s = self.samples
            files = {
                "daff": (s / "Frame Drum", "HDrumL_Hit_v[23]*"),
                "daff_dry": (s / "Frame Drum", "HDrumL_HitMuted_v[23]*"),
                "small": (s / "Frame Drum", "HDrumS_Hit_v[23]*"),
                "small_dry": (s / "Frame Drum", "HDrumS_HitMuted_v[23]*"),
                "riq": (s / "Tambourine 1", "Tamb1_Hit*"),
                "shake": (s / "Tambourine 1", "Tamb1_Shake*"),
                "sagat": (s / "Finger Cymbals", "*"),
                "kus": (s / "Bass Drum 2", "bassdrum_hit_f*"),
                "kus_soft": (s / "Bass Drum 2", "bassdrum_hit_m*"),
            }[kind]
            self.tools[kind] = even([load(p) for p in sorted(files[0].glob(files[1] + ".wav"))])
        return self.tools[kind]


class Piece:
    def __init__(self, band: Band, tonic: float, beat: float, seed: int) -> None:
        """`beat` is the length in seconds of one beat of the drum."""
        self.band, self.tonic, self.beat = band, tonic, beat
        self.rng = np.random.default_rng(seed)
        self.buses: dict[str, np.ndarray] = {}
        self.now = 0.0

    def put(self, bus: str, x: np.ndarray, at: float, loud: float, pan: float = 0.0) -> None:
        begin = max(0, int(at * RATE))
        need = begin + len(x)
        have = self.buses.get(bus, np.zeros((0, 2)))
        if len(have) < need:
            have = np.vstack([have, np.zeros((need + RATE * 4 - len(have), 2))])
        turn = (pan + 1) * np.pi / 4
        have[begin:need] += x[:, None] * loud * np.array([np.cos(turn), np.sin(turn)]) * 1.414
        self.buses[bus] = have

    def hz(self, cents: float) -> float:
        return self.tonic * 2 ** (cents / 1200)

    def swing(self, spread: float = 0.006) -> float:
        return float(self.rng.normal(0, spread))

    # --- the players ---

    def oud(self, notes: list[Note], loud: float = 0.5, octave: int = 0, busy: float = 0.6, pan: float = -0.25) -> None:
        for n in notes:
            t = self.now + n.at * self.beat
            seconds = n.long * self.beat
            strokes = [(0.0, 1.0)]
            step = 1.0 if self.beat < 0.32 else 0.5
            if n.long >= 2 and self.rng.random() < busy:
                strokes += [(k * step, 0.55 + 0.2 * (k * step % 1 == 0)) for k in range(1, int(n.long / step)) if self.rng.random() < 0.72]
            elif n.long == 1 and self.rng.random() < busy * 0.3 and self.beat > 0.24:
                strokes.append((0.5, 0.6))
            pitch = self.hz(n.cents + 1200 * octave)
            if n.long >= 2 and self.rng.random() < 0.35:
                # A touch of the note above, let go at once.
                grace = oud_string(round(pitch * 2 ** (150 / 1200), 1), 0.3, 0.5)
                self.put("strings", grace, t - 0.07, loud * 0.5, pan)
            for k, (off, hard) in enumerate(strokes):
                at = t + off * self.beat + self.swing()
                rings = min(2.6, max(0.5, seconds - off * self.beat + 0.5))
                x = oud_string(round(pitch, 1), round(rings, 1), 0.7 if hard > 0.9 else 0.4)
                self.put("strings", x, at, loud * hard * self.rng.uniform(0.85, 1.05), pan)
                if k == 0 and n.at % 4 == 0:
                    self.put("strings", oud_string(round(pitch / 2, 1), 2.0, 0.5), at + 0.012, loud * 0.5, pan)

    def bass(self, cents: list[float], every: float, loud: float = 0.4) -> None:
        """The open strings under the tune."""
        for k, c in enumerate(cents):
            x = oud_string(round(self.hz(c) / 2, 1), 2.6, 0.4)
            self.put("strings", x, self.now + k * every * self.beat + self.swing(), loud, 0.1)

    def qanun(self, notes: list[Note], loud: float = 0.3, octave: int = 1, busy: float = 0.7, pan: float = 0.35) -> None:
        for n in notes:
            plucks = [(0.0, 0, 1.0)]
            if n.long >= 2 and self.rng.random() < busy:
                step = 0.5 if self.beat > 0.24 else 1.0
                plucks += [(k * step, -1 if k % 2 else 0, 0.55) for k in range(1, int(n.long / step))]
            if n.long >= 3 and self.rng.random() < 0.4:
                run = [(-0.045 * k, 0, 0.4) for k in range(3, 0, -1)]
                for j, (off, _, hard) in enumerate(run):
                    self.pluck(n.cents + 1200 * octave - 200 * (3 - j), n.at * self.beat + off, 0.4, loud * hard, pan)
            for off, up, hard in plucks:
                at = (n.at + off) * self.beat + self.swing(0.005)
                self.pluck(n.cents + 1200 * (octave + up), at, max(0.9, n.long * self.beat), loud * hard * self.rng.uniform(0.85, 1.05), pan)

    def pluck(self, cents: float, at: float, seconds: float, loud: float, pan: float) -> None:
        count = int((seconds + 0.6) * RATE)
        x = self.band.qanun.play(np.full(count, self.hz(cents)))
        self.put("strings", x * np.minimum(1, (count - np.arange(count)) / (0.35 * RATE)), self.now + at, loud, pan)

    def line(self, notes: list[Note], who: str, loud: float, octave: int, pan: float, bus: str = "wind", slides: float = 90, breath: float = 0.0) -> None:
        """A voice that holds and joins its notes: a ney, a bow or a reed."""
        for k, n in enumerate(notes):
            joined = k > 0 and abs(notes[k - 1].at + notes[k - 1].long - n.at) < 0.01
            follows = k + 1 < len(notes) and abs(n.at + n.long - notes[k + 1].at) < 0.01
            seconds = n.long * self.beat + (0.05 if follows else 0.12)
            count = int(seconds * RATE)
            t = np.arange(count) / RATE
            bend = np.zeros(count)
            if joined:
                come = np.clip((notes[k - 1].cents - n.cents), -slides, slides)
                bend += come * np.exp(-t / 0.028)
            else:
                bend -= slides * 0.7 * np.exp(-t / 0.05)
            if n.long * self.beat > 0.55:
                # The shake comes in once the note has settled.
                grown = np.clip((t - 0.25) / 0.5, 0, 1)
                bend += 17 * grown * np.sin(2 * np.pi * (4.9 * t + self.rng.random()))
            if n.long * self.beat > 0.35 and self.rng.random() < 0.4:
                begin = 0.07 if joined else 0.12
                bend += np.where((t > begin) & (t < begin + 0.075), 170, 0)
            bend = np.convolve(bend, np.ones(300) / 300, "same") if count > 600 else bend
            hz = self.hz(n.cents + 1200 * octave) * 2 ** (bend / 1200)
            x = reed(hz, self.rng) if who == "reed" else getattr(self.band, who).play(hz, 0.03 if joined else 0.0)
            rise, fall = (0.02 if joined else 0.05), 0.06
            shape = np.minimum(1, t / rise) * np.minimum(1, (seconds - t) / fall)
            swell = 0.82 + 0.18 * np.sin(np.pi * np.clip(t / seconds, 0, 1))
            if breath:
                air = band(self.rng.normal(0, 1, count), 1800, 5200, 1) * (0.35 + 0.65 * np.exp(-t / 0.09))
                x = x + air * breath
            self.put(bus, x * shape * swell, self.now + n.at * self.beat + self.swing(0.008), loud, pan)

    def drums(self, iqa: str, bars: int, loud: float, kit: str = "darbuka", fill: float = 0.3, pan: float = 0.0, half: bool = True) -> None:
        """An iqa' written in half beats: D doum, T tek, k ka, - nothing."""
        step = self.beat * (0.5 if half else 1.0)
        for bar in range(bars):
            last = bar % 4 == 3
            for k, stroke in enumerate(iqa):
                quiet = 1.0
                if stroke == "-":
                    if self.rng.random() > (fill * 1.7 if last and k > len(iqa) // 2 else fill):
                        continue
                    stroke, quiet = "k", 0.32
                at = self.now + (bar * len(iqa) + k) * step + self.swing(0.004)
                hard = quiet * loud * self.rng.uniform(0.82, 1.0) * (1.1 if k == 0 else 1.0)
                if kit == "darbuka":
                    takes = self.band.darbuka[stroke]
                else:
                    takes = self.band.stroke({"D": kit, "T": kit + "_dry", "k": kit + "_dry"}[stroke])
                self.put("drums", takes[int(self.rng.integers(len(takes)))], at, hard, pan)

    def strike(self, kind: str, every: list[float], cycle: float, times: int, loud: float, pan: float = 0.0) -> None:
        for turn in range(times):
            for k in every:
                takes = self.band.stroke(kind)
                at = self.now + (turn * cycle + k) * self.beat + self.swing(0.004)
                self.put("drums", takes[int(self.rng.integers(len(takes)))], at, loud * self.rng.uniform(0.8, 1.0), pan)

    def go(self, count: float) -> None:
        self.now += count * self.beat

    def finish(self, room: np.ndarray, wet: dict[str, float], loud: float) -> np.ndarray:
        longest = max(len(b) for b in self.buses.values())
        out = np.zeros((longest + len(room), 2))
        for name, bus in sorted(self.buses.items()):
            out[: len(bus)] += bus
            back = echo(bus, room) * wet.get(name, 0.3)
            out[: len(back)] += back
        out -= out.mean(axis=0)
        for ear in range(2):
            out[:, ear] = band(out[:, ear], 32, None)
        # Quarter of the peaks are rounded off, as tape would.
        level = np.sqrt(np.mean(out[: int(self.now * RATE)] ** 2))
        out = np.tanh(out / level * loud) * 0.92
        heard = np.nonzero(np.abs(out).max(axis=1) > 0.0015)[0][-1]
        end = min(len(out), heard + RATE // 4)
        fade = min(end, 2 * RATE)
        out[end - fade : end] *= np.linspace(1, 0, fade)[:, None] ** 1.5
        return out[:end]


COURT = dict(strings=0.32, wind=0.45, drums=0.22)


def caravan(b: Band) -> np.ndarray:
    """Bayati over a walking maqsum: a road at evening."""
    a = """1:2 2 3 4:2 3 2 | 3:2 2 1 1:4 | 1 2 3 4 5:2 4 3 | 4:2 3 2 2:4 |
           5:2 6 5 4:2 5 4 | 3:2 4 3 2:2 3 2 | 1:2 2 3 2 1 0 2 | 1:6 r:2"""
    c = """5:3 6 7:2 6 5 | 7:2 8 7 6:2 5:2 | 6:2 7 6 5 4 5 6 | 5:6 r:2 |
           8:3 7 6 7 6 5 | 6:2 5 4 5:2 4 3 | 4:2 3 2 3 2 1 0 | 1:6 r:2"""
    solo = """8:4 9:2 10 9 | 8:3 7 8:4 | 7:2 8 7 6 5 6:2 | 5:8 |
              4:2 5 6 5:2 4:2 | 3:2 4 5 4 3 2:2 | 3 4 3 2 1 2 0:2 | 1:8"""
    opening = "1:3 r 1 2 3:2 | 2 3 4:3 3 2:2 | 3 2 1:2 0 -1 0:2 | 1:6 r:2"
    p = Piece(b, D3, 0.345, 11)
    A, C, S = tune(a, BAYATI), tune(c, BAYATI), tune(solo, BAYATI)
    low = [0, 0, 500, 0, 700, 300, -200, 0]
    p.oud(tune(opening, BAYATI), 0.55, busy=0.2)
    p.bass([0, 0, 0, 0], 8, 0.3)
    p.go(beats(opening))
    maqsum = "DT-TD-T-"
    for turn, (part, oud, qanun, ney, drum) in enumerate(
        [(A, 1, 0, 0, 0.0), (A, 1, 1, 0, 0.7), (C, 1, 1, 1, 0.8), (A, 1, 1, 1, 0.8), (S, 0, 0, 1, 0.5), (C, 1, 1, 0, 0.9), (A, 1, 1, 1, 0.9)]
    ):
        if oud:
            p.oud(part, 0.46)
        if qanun:
            p.qanun(part, 0.20)
        if ney:
            p.line(part, "ney", 0.4 if part is S else 0.3, 1 if part is not S else 0, 0.1, breath=0.012)
        if turn == 6:
            p.line(part, "rebab", 0.12, 1, -0.4, "strings", 60)
        p.bass(low, 8, 0.3)
        if drum:
            p.drums(maqsum, 8, 0.42 * drum, half=False)
            p.strike("riq", [2, 6], 8, 8, 0.10 * drum, 0.5)
            p.strike("daff", [0, 4], 8, 8, 0.24 * drum, -0.3)
        p.go(64)
    p.oud(tune("3:2 2 1 0:2 2:2 | 1:8", BAYATI), 0.5)
    p.line(tune("1:12", BAYATI), "ney", 0.2, 1, 0.1, breath=0.012)
    p.strike("daff", [8], 16, 1, 0.3)
    p.go(18)
    return p.finish(hall(2.2, 5200, 3), COURT, 0.19)


def courtyard(b: Band) -> np.ndarray:
    """A sama'i in Rast: ten beats, a refrain, and three verses between."""
    refrain = "1:3 2 3 4 3 2:2 1 | 3:3 4 5 4 3 2:3 | 5:3 6 5 4 5 3:2 4 | 3 2 1 2 3 2 1 1:3"
    verses = [
        "5:3 5 6 5 4 3:3 | 4:3 3 4 3 2 1:3 | 2:2 3 4 3 2 1 0 -1:2 | 1:3 2 1 0 2 1:3",
        "8:3 7 8 9 8 7:3 | 8 7 6 5 6 7 5 5:3 | 6:3 5 6 5 4 3:3 | 4 3 2 3 4 3 2 1:3",
        "5:3 6-100 7+50 8 7+50 6-100:3 | 7+50:2 6-100 5 6-100 5 4 5:3 | 5 6-100 7+50 8 9 8 7+50 8:3 | 7 6 5 4 3 4 2 1:3",
    ]
    p = Piece(b, C3, 0.29, 23)
    R = tune(refrain, RAST)
    samai = "D--T-DDT--"

    def play(part: list[Note], drum: float, wind: bool, qanun: bool = True) -> None:
        p.oud(part, 0.46)
        if qanun:
            p.qanun(part, 0.20)
        if wind:
            p.line(part, "low_ney", 0.36, 1, 0.12, breath=0.01)
        p.bass([0, 700 - 1200, 500, 0], 10, 0.32)
        if drum:
            p.drums(samai, 4, 0.36 * drum, fill=0.22, half=False)
            p.strike("riq", [3, 7], 10, 4, 0.09 * drum, 0.5)
            p.strike("small", [0, 5], 10, 4, 0.2 * drum, -0.4)
        p.go(40)

    play(R, 0, False, False)
    play(R, 0.8, True)
    for n, verse in enumerate(verses):
        play(tune(verse, RAST), 0.7 if n < 2 else 0.4, n != 1)
        play(R, 1.0, n > 0)
    p.oud(tune("1:3 5 4 3 2 1:5", RAST), 0.5)
    p.qanun(tune("1:3 5 4 3 2 1:5", RAST), 0.2)
    p.go(16)
    return p.finish(hall(1.8, 6000, 5), COURT, 0.19)


def river(b: Band) -> np.ndarray:
    """Hijaz in six: a ney alone by the water, and strings that come to it."""
    a = "1:3 2 3 2 | 3:2 4 5:3 | 4 3 2 3:2 2 | 1:6 | 5:3 6 5 4 | 5:2 4 3:3 | 4:2 3 2 3 2 | 1:6"
    c = "5:3 8:3 | 7:2 6 5:3 | 6 5 4 5:2 4 | 3:6 | 4:2 5 6 5 4 | 3 4 3 2:3 | 3 2 1 0:2 2 | 1:6"
    p = Piece(b, D3, 0.36, 37)
    A, C = tune(a, HIJAZ), tune(c, HIJAZ)
    arch = [0, 700, 1200, 1600, 1200, 700]
    under = [[0, 700, 1200, 1600, 1200, 700], [0, 700, 1200, 1900, 1200, 700], [100, 500, 1300, 1700, 1300, 500], arch] * 2
    for turn, (part, wind, drum, bow) in enumerate([(A, 1, 0, 0), (C, 1, 0.5, 0), (A, 0, 0.7, 1), (C, 1, 0.8, 1), (A, 1, 0.5, 0)]):
        for bar, chord in enumerate(under):
            for k, cents in enumerate(chord):
                x = oud_string(round(p.hz(cents) / 2, 1), 1.9, 0.4)
                p.put("strings", x, p.now + (bar * 6 + k) * p.beat + p.swing(), 0.22 if k else 0.36, -0.3)
        if wind:
            p.line(part, "ney", 0.38, 1, 0.1, breath=0.016)
        else:
            p.qanun(part, 0.26, 1, 0.9)
        if bow:
            p.line(part, "rebab", 0.13, 1, 0.35, "strings", 60)
        if drum:
            p.drums("D-T-T-", 8, 0.28 * drum, "small", 0.12, 0.2, half=False)
            p.strike("shake", [3], 6, 8, 0.05 * drum, 0.5)
        p.go(48)
    p.line(tune("5:3 4 3 2 | 1:9", HIJAZ), "ney", 0.36, 1, 0.1, breath=0.016)
    p.bass([0, 0], 6, 0.4)
    p.go(16)
    return p.finish(hall(2.8, 4800, 7), dict(strings=0.4, wind=0.6, drums=0.35), 0.17)


def charge(b: Band) -> np.ndarray:
    """Hijaz over the galloping ayyub, with the great drums of the camp."""
    a = "1 1 2 3 2 3 4 3 | 2 3 2 1 2:2 1:2 | 1 1 2 3 4 5 4 3 | 4 3 2 3 1:4"
    c = "5 5 6 5 4 5 4 3 | 4 4 5 4 3 4 3 2 | 5:2 6 7 8:2 7 6 | 5 6 5 4 5:4"
    d = "8:2 8 7 6:2 7 6 | 5 6 5 4 3:2 4 3 | 4 5 4 3 2 3 2 1 | 2:2 0:2 1:4"
    held = "1:8 | 2:4 1:4 | 5:8 | 4:4 1:4"
    p = Piece(b, D3, 0.215, 41)
    A, C, E, H = (tune(x, HIJAZ) for x in (a, c, d, held))
    ayyub = "D--kD-T-"

    def under(bars: int, hard: float, tight: bool = True) -> None:
        p.drums(ayyub, bars, 0.42 * hard, fill=0.25)
        p.drums(ayyub, bars, 0.34 * hard, "daff", 0.05, -0.4)
        p.strike("kus", [0, 6] if tight else [0], 8, bars // 2, 0.62 * hard, 0.0)
        p.strike("kus_soft", [2, 4, 7], 8, bars // 2, 0.4 * hard, 0.15)
        p.strike("riq", [1, 3, 5, 7], 8, bars // 2, 0.09 * hard, 0.5)

    under(8, 0.8, False)
    p.go(32)
    order = [(A, 0), (A, 1), (C, 1), (A, 2), (E, 2), (H, 0), (C, 2), (E, 2), (A, 2)]
    for turn, (part, force) in enumerate(order):
        p.oud(part, 0.44, busy=0.9)
        p.oud(part, 0.3, -1, 0.3, 0.25)
        if force >= 1:
            p.qanun(part, 0.17, 1, 0.9)
            p.line(part, "rebab", 0.14, 1, -0.45, "strings", 60)
        if force >= 2:
            p.line(part, "reed", 0.36, 1, 0.3, "wind", 80)
            p.line(part, "reed", 0.24, 1, -0.3, "wind", 60)
        if part is H:
            p.line(part, "low_ney", 0.26, 1, 0.0, breath=0.015)
        p.bass([0, 0, 0, 0] if part is not C else [700 - 1200, 500 - 1200, 0, 700 - 1200], 8, 0.42)
        under(8, 1.0 if part is not H else 0.7, part is not H)
        p.go(32)
    p.oud(tune("1 1 2 3 1:4", HIJAZ), 0.5)
    p.line(tune("1 1 2 3 1:4", HIJAZ), "reed", 0.17, 1, 0.2, "wind", 80)
    p.strike("kus", [0, 1, 2, 3, 4], 8, 1, 0.7)
    p.strike("daff", [0, 1, 2, 3, 4], 8, 1, 0.4)
    p.go(10)
    return p.finish(hall(1.5, 6500, 9), dict(strings=0.22, wind=0.35, drums=0.25), 0.25)


def walls(b: Band) -> np.ndarray:
    """Nikriz over a heavy masmudi: a siege that neither side will leave."""
    a = "1:2 1 2 3:2 2 1 | 4:3 3 2 3 1:2 | 1 2 3 4 5:2 4 3 | 2 3 4 3 2:2 1:2"
    c = "5:2 5 6 7:2 6 5 | 8:3 7 6 5 4:2 | 5 4 3 4 5 4 3 2 | 3 2 1 0 1:4"
    held = "1:12 2:4 | 3:8 4:4 3:4"
    p = Piece(b, C3, 0.275, 53)
    A, C, H = (tune(x, NIKRIZ) for x in (a, c, held))
    masmudi = "D-D---T-D---T---"

    def under(hard: float) -> None:
        p.drums(masmudi, 4, 0.42 * hard, fill=0.3)
        p.drums(masmudi, 4, 0.36 * hard, "daff", 0.04, -0.35)
        p.strike("kus", [0, 1], 8, 4, 0.7 * hard)
        p.strike("kus_soft", [4], 8, 4, 0.55 * hard, 0.2)
        p.strike("sagat", [6], 8, 4, 0.03 * hard, 0.55)

    under(0.7)
    p.line(H, "low_ney", 0.22, 0, 0.0, breath=0.02)
    p.go(32)
    for part, force in [(A, 0), (A, 1), (C, 1), (A, 2), (H, 0), (C, 2), (A, 2)]:
        p.bass([0, 0, 0, 700 - 1200], 8, 0.44)
        if part is H:
            p.line(H, "ney", 0.3, 1, 0.1, breath=0.02)
            p.line(H, "rebab", 0.12, 1, -0.4, "strings", 60)
        else:
            p.oud(part, 0.46, busy=0.8)
            p.oud(part, 0.3, -1, 0.3, 0.3)
            if force >= 1:
                p.line(part, "rebab", 0.15, 1, -0.4, "strings", 70)
                p.qanun(part, 0.16, 1, 0.8)
            if force >= 2:
                p.line(part, "reed", 0.32, 1, 0.3, "wind", 90)
        under(1.0 if part is not H else 0.6)
        p.go(32)
    p.oud(tune("1:8", NIKRIZ), 0.5)
    p.strike("kus", [0], 8, 1, 0.8)
    p.go(8)
    return p.finish(hall(2.4, 5000, 13), dict(strings=0.28, wind=0.4, drums=0.32), 0.24)


def won(b: Band) -> np.ndarray:
    """Ajam over the wedding zaffa: the city opens its gates."""
    a = "1 1 3 5 5:2 3 5 | 8:3 7 8:4 | 8 7 6 7 5:2 6 5 | 4 5 6 4 5:4"
    c = "8:2 9 8 7:2 8 7 | 6:2 7 6 5:2 6 5 | 4 5 4 3 2 3 4 2 | 1:2 1 1 1:4"
    p = Piece(b, C3, 0.235, 67)
    for part in (tune(a, AJAM), tune(c, AJAM)):
        p.oud(part, 0.44, busy=0.9)
        p.qanun(part, 0.2, 1, 0.9)
        p.line(part, "reed", 0.28, 1, 0.3, "wind", 80)
        p.line(part, "ney", 0.18, 2, -0.2, breath=0.01)
        p.bass([0, 0, 500, 0], 8, 0.4)
        p.drums("D-TTD-T-", 8, 0.42, fill=0.3)
        p.drums("D-TTD-T-", 8, 0.32, "daff", 0.05, -0.4)
        p.strike("kus", [0], 4, 8, 0.6)
        p.strike("riq", [1, 2, 3], 4, 8, 0.1, 0.5)
        p.strike("sagat", [2], 4, 8, 0.03, 0.6)
        p.go(32)
    p.strike("kus", [0], 8, 1, 0.8)
    p.line(tune("1:8", AJAM), "ney", 0.2, 1, 0.1, breath=0.01)
    p.go(10)
    return p.finish(hall(2.0, 6500, 17), COURT, 0.24)


def lost(b: Band) -> np.ndarray:
    """Saba, the maqam of grief, for a ney and a drum far off."""
    p = Piece(b, D3, 0.46, 71)
    lament = "3:4 4:2 3 2 | 3:3 2 1:4 | 2 3 4:3 3 2:2 | 3 2 1 0 2:4 | 5:3 6 5 4 3:2 | 4 3 2:3 1 0:2 | 1:8"
    p.line(tune(lament, SABA), "ney", 0.4, 1, 0.08, breath=0.02)
    p.line(tune("1:16 | 1:8 0:8 | 4:8 3:8 | 1:8", SABA), "low_ney", 0.12, 0, -0.3, breath=0.01)
    p.bass([0, 0, 0, -200, 400, -200, 0], 8, 0.42)
    p.strike("kus_soft", [0, 1], 8, 7, 0.42)
    p.go(58)
    return p.finish(hall(3.2, 4200, 19), dict(strings=0.5, wind=0.65, drums=0.6), 0.16)


PIECES = dict(caravan=caravan, courtyard=courtyard, river=river, charge=charge, walls=walls, won=won, lost=lost)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--samples", type=pathlib.Path, required=True)
    parser.add_argument("--out", type=pathlib.Path, required=True)
    parser.add_argument("pieces", nargs="*", default=list(PIECES))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    for name in args.pieces:
        x = PIECES[name](Band(args.samples))
        soundfile.write(args.out / f"{name}.wav", x, RATE, subtype="PCM_16")
        rms = 20 * np.log10(np.sqrt(np.mean(x**2)))
        print(f"{name}: {len(x) / RATE:.0f} s, {rms:.1f} dB, peak {np.abs(x).max():.2f}")


if __name__ == "__main__":
    main()
