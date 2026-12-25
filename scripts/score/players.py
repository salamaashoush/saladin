"""The players of the Ayyubid score: recorded instruments from the Versilian
Community Sample Library (CC0) and a modelled oud, each able to take any pitch,
since the maqamat need notes that lie between the keys of a piano."""

from __future__ import annotations

import functools
import math
import pathlib
import re

import numpy as np
import soundfile
from scipy.ndimage import map_coordinates
from scipy.signal import butter, fftconvolve, lfilter, sosfilt

RATE = 44100


def band(x: np.ndarray, low: float | None, high: float | None, order: int = 2) -> np.ndarray:
    if low and high:
        sos = butter(order, [low, high], "bandpass", fs=RATE, output="sos")
    elif low:
        sos = butter(order, low, "highpass", fs=RATE, output="sos")
    else:
        sos = butter(order, high, "lowpass", fs=RATE, output="sos")
    return sosfilt(sos, x)


def pitch_of(x: np.ndarray, near: float) -> float:
    """The pitch of a recording whose label is only right to the semitone."""
    start = int(np.argmax(np.abs(x) > 0.2 * np.abs(x).max())) + RATE // 12
    part = x[start : start + RATE // 3]
    if len(part) < RATE // 10:
        return near
    part = (part - part.mean()) * np.hanning(len(part))
    size = 1 << 19
    power = np.abs(np.fft.rfft(part, size)) ** 2
    hz = np.fft.rfftfreq(size, 1 / RATE)
    best, found = -1.0, near
    for cents in range(-120, 121, 2):
        f = near * 2 ** (cents / 1200)
        score = sum(math.sqrt(power[int(round(f * n * size / RATE))]) / n**0.3 for n in range(1, 6) if f * n < hz[-1])
        if score > best:
            best, found = score, f
    return found


NOTES = {n: i for i, n in enumerate(["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"])}


def load(path: pathlib.Path) -> np.ndarray:
    x, rate = soundfile.read(path, always_2d=True)
    x = x.mean(axis=1)
    if rate != RATE:
        at = np.arange(0, len(x) - 1, rate / RATE)
        x = map_coordinates(x, [at], order=3, mode="nearest")
    begins = int(np.argmax(np.abs(x) > 0.02 * np.abs(x).max()))
    return x[max(0, begins - 60) :]


class Sampled:
    """An instrument recorded note by note."""

    def __init__(self, folder: pathlib.Path, pattern: str, octave: int = 1) -> None:
        self.takes: list[tuple[float, np.ndarray]] = []
        for path in sorted(folder.glob("*.wav")):
            named = re.search(pattern, path.name)
            if not named:
                continue
            note, at = re.fullmatch(r"([A-Ga-g]#?)(\d)", named.group(1)).groups()
            near = 440 * 2 ** ((NOTES[note.upper()] - 9) / 12 + int(at) + octave - 4)
            x = load(path)
            x = x / np.sqrt(np.mean(x[: RATE // 2] ** 2) + 1e-9) * 0.12
            self.takes.append((pitch_of(x, near), x))
        if not self.takes:
            raise ValueError(f"{folder}: no recordings like {pattern}")

    def play(self, hz: np.ndarray, start: float = 0.0) -> np.ndarray:
        """Sounds a pitch that may move from sample to sample."""
        middle = float(np.median(hz))
        own, x = min(self.takes, key=lambda t: abs(math.log(t[0] / middle)))
        at = start * RATE + np.cumsum(hz / own)
        return map_coordinates(x, [at], order=3, mode="constant")


@functools.lru_cache(maxsize=4096)
def oud_string(hz: float, seconds: float, hard: float) -> np.ndarray:
    """A course of two gut strings: a pluck sent round a loop that dulls it."""
    count = int(seconds * RATE)
    rng = np.random.default_rng(int(hz * 100) + int(hard * 10))
    out = np.zeros(count)
    for detune, late in ((-1.8, 0), (2.1, int(0.0035 * RATE))):
        f = hz * 2 ** (detune / 1200)
        length = RATE / f - 0.5
        whole = int(length)
        part = length - whole
        burst = rng.uniform(-1, 1, whole + 1)
        burst = band(burst, None, 1500 + 3600 * hard, 1)
        # Plucked a fifth of the way along, with a quill.
        away = max(1, whole // 5)
        burst = burst - np.concatenate([np.zeros(away), burst])[: len(burst)]
        x = np.zeros(count)
        x[late : late + len(burst)] = burst[: count - late]
        keep = 0.5 ** (1 / (f * (0.95 - 0.0011 * min(f, 500))))
        loop = np.zeros(whole + 3)
        loop[0] = 1.0
        dull = 0.36
        for shift, share in ((0, (1 - part) * (1 - dull)), (1, part * (1 - dull) + (1 - part) * dull), (2, part * dull)):
            loop[whole + shift] -= keep * share
        out += lfilter([1.0], loop, x)
    # The bowl of the oud answers low, and its face a little above.
    bowl = out * 0.55 + band(out, 85, 150, 1) * 1.3 + band(out, 190, 300, 1) * 0.9 + band(out, 420, 620, 1) * 0.45
    bowl = band(bowl, 60, None, 1)
    fade = np.minimum(1, (count - np.arange(count)) / (0.05 * RATE))
    return bowl * fade / (np.abs(bowl).max() + 1e-9) * 0.5


def reed(hz: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    """A mizmar: a double reed blown hard in the open air."""
    phase = np.cumsum(hz) / RATE % 1.0
    raw = np.where(phase < 0.28, phase / 0.28, (1 - phase) / 0.72) ** 3 * 2 - 0.6
    raw = raw + rng.normal(0, 0.02, len(hz))
    out = band(raw, 850, 1500, 1) + band(raw, 2300, 3400, 1) * 0.9 + band(raw, 250, None, 1) * 0.22
    return band(out, None, 6500, 1) * 0.5


def hall(seconds: float, bright: float, seed: int) -> np.ndarray:
    """The answer of a stone court to one clap, for either ear."""
    count = int(seconds * RATE)
    t = np.arange(count) / RATE
    out = np.zeros((count, 2))
    for ear in range(2):
        rng = np.random.default_rng(seed + ear)
        tail = rng.normal(0, 1, count)
        out[:, ear] += band(tail, 180, 1200, 1) * np.exp(-6.9 * t / seconds)
        out[:, ear] += band(tail, 1200, bright, 1) * np.exp(-6.9 * t / (seconds * 0.55)) * 0.8
        for _ in range(9):
            out[int(rng.uniform(0.008, 0.06) * RATE), ear] += rng.uniform(1.0, 2.6) * rng.choice([-1, 1])
        out[: int(0.006 * RATE), ear] = 0
    return out / np.sqrt((out**2).sum(axis=0)).max()


def echo(dry: np.ndarray, room: np.ndarray) -> np.ndarray:
    return np.stack([fftconvolve(dry[:, ear], room[:, ear]) for ear in range(2)], axis=1)
