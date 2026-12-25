#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11,<3.13"
# dependencies = ["numpy", "scipy", "soundfile", "faster-whisper"]
# ///
"""Has every line of `voices.py` spoken, into `assets/audio/voices`.

    GEMINI_API_KEY=... uv run --with voxcpm scripts/bake_voices.py
    ... scripts/bake_voices.py --only knights,archers --again
    ... scripts/bake_voices.py --only knights --recast

Gemini and VoxCPM each design several voices from a man's description and say a
few lines in them. Gemini may be asked for speech a hundred times a day, so those
few lines are all it says: VoxCPM, on this machine's own card, speaks everything
else, holding to the recording it was given. All candidates say the same two
lines, a listening model picks the one that suits the man, and he keeps that
voice. When Gemini has no more to give today the others audition alone; a later
run with `--recast` lets it back in. Of each line a few takes are made, those that a speech recogniser does
not understand are dropped, and the listening model picks among the rest. Lines
already spoken are left alone. The run stops at `--spend` dollars.
"""

from __future__ import annotations

import argparse
import base64
import difflib
import io
import json
import os
import pathlib
import re
import sys
import threading
import time
import unicodedata
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import soundfile
from scipy.signal import butter, resample_poly, sosfilt

from voices import CAST, DELIVERY

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / "assets/audio/voices"
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME", pathlib.Path.home() / ".cache")) / "saladin-voices"
RATE = 24000
LOUD = {"attack": -14.0, "broken": -15.0, "retreat": -15.0, "rallied": -15.0, "raised": -16.0}


# Dollars for a million tokens in and out, at the dearest the price list names.
PRICES = {"gemini-3.8-flash-tts": (1.0, 18.0), "gemini-helium": (1.5, 7.5)}


# A longer rest than this is a quota spent, not a crowd at the door.
LONGEST_WAIT = 300


class Spent(RuntimeError):
    """Nothing more to be had today."""


class Gemini:
    """Paced by the service: when it says wait, everybody waits that long."""

    speech, ears = PRICES

    def __init__(self, budget: float) -> None:
        self.budget, self.spent = budget, 0.0
        self.key = os.environ.get("GEMINI_API_KEY") or sys.exit("GEMINI_API_KEY is not set")
        self.until: dict[str, float] = {}
        self.lock = threading.Lock()

    def post(self, path: str, body: dict) -> dict:
        model = body.get("model") or body["voice"]["model"]
        for _ in range(8):
            rest = self.until.get(model, 0.0) - time.time()
            if rest > LONGEST_WAIT:
                raise Spent(f"{model} asks for {rest / 60:.0f} minutes of rest; run this again later")
            time.sleep(max(0.0, rest))
            if self.spent >= self.budget:
                raise RuntimeError(f"${self.spent:.2f} spent, which is all --spend allows")
            ask = urllib.request.Request(
                f"https://generativelanguage.googleapis.com/v1beta/{path}",
                data=json.dumps(body).encode(),
                headers={"x-goog-api-key": self.key, "Content-Type": "application/json", "User-Agent": "curl/8"},
            )
            try:
                with urllib.request.urlopen(ask, timeout=180) as reply:
                    return self.count(body, json.load(reply))
            except urllib.error.HTTPError as error:
                said = error.read().decode(errors="replace")
                if "spending cap" in said:
                    raise RuntimeError("the project has reached its monthly spending cap") from error
                if error.code not in (429, 500, 503):
                    raise RuntimeError(f"{error.code}: {said[:300]}") from error
                self.wait(model, float(error.headers.get("Retry-After") or 10), f"{error.code} {' '.join(said.split())[:300]}")
            except (TimeoutError, urllib.error.URLError):
                self.wait(model, 10, "no answer")
        raise RuntimeError("the service stayed busy")

    def wait(self, model: str, seconds: float, why: str) -> None:
        self.until[model] = time.time() + seconds
        print(f"{model} rests {seconds:.0f} s: {why}", file=sys.stderr, flush=True)

    def count(self, body: dict, reply: dict) -> dict:
        used = reply.get("usage") or {}
        into, out = PRICES.get(body.get("model"), (0.0, 0.0))
        taken = used.get("total_input_tokens", 0)
        given = max(used.get("total_tokens", 0) - taken, 0)
        with self.lock:
            # A reply that names no usage is taken to have cost a cent.
            self.spent += (taken * into + given * out) / 1e6 if used else 0.01
        return reply

    def design(self, who: str, number: int) -> str:
        (locale, _), looks, _ = CAST[who]
        voice = self.post("voices", {"store": True, "voice": {
            "model": self.speech, "type": "prompted", "display_name": f"saladin {who} {number}",
            "gender": "male", "language_code": locale, "prompted": {"input": looks}}})["id"]
        return keep(f"{who}-gemini-{number}", *self.say(voice, sample(who)))

    def say(self, voice: str, line: str) -> tuple[np.ndarray, int]:
        heard = self.post("interactions", {
            "model": self.speech, "store": False,
            "input": [{"type": "user_input", "content": [{"type": "text", "text": line, "annotations": [
                {"type": "speech_metadata", "style": DELIVERY["chosen"]}]}]}],
            "response_format": {"type": "audio"},
            "generation_config": {"speech_config": [{"voice": voice}]}})
        parts = [c for s in heard["steps"] if s["type"] == "model_output" for c in s["content"] if c["type"] == "audio"]
        return soundfile.read(io.BytesIO(base64.b64decode(parts[-1]["data"])))

    def judge(self, who: str, direction: str, script: str, takes: list[np.ndarray]) -> list[float]:
        """Marks for each take, heard blind."""
        (_, tongue), looks, _ = CAST[who]
        ask = (
            f"{len(takes)} takes for a medieval strategy game, in order. Speaker wanted: {looks} Language: {tongue}. "
            f"Direction: {direction}. Script: {script}\nJudge as a native speaker and voice director, from the sound "
            "alone. Reply with JSON only: a list with one object per take, in order, with the keys pronunciation, "
            "acting, fit (how well the voice suits this speaker) and clean (no artefacts), each from 0 to 10."
        )
        content = [{"type": "text", "text": ask}]
        for take in takes:
            wav = io.BytesIO()
            soundfile.write(wav, take, RATE, format="WAV", subtype="PCM_16")
            content.append({"type": "audio", "mime_type": "audio/wav", "data": base64.b64encode(wav.getvalue()).decode()})
        for _ in range(3):
            reply = self.post("interactions", {"model": self.ears, "store": False, "input": content})
            text = "".join(c.get("text", "") for s in reply["steps"] if s["type"] == "model_output" for c in s["content"])
            try:
                marks = json.loads(text[text.index("[") : text.rindex("]") + 1])
                marks = [2 * m["fit"] + m["acting"] + m["pronunciation"] + m["clean"] for m in marks]
            except (ValueError, KeyError, TypeError):
                continue
            if len(marks) == len(takes):
                return marks
        return [0.0] * len(takes)


class VoxCPM:
    """The open model. It holds one voice to a recording of it."""

    def __init__(self) -> None:
        import torch

        # Newer releases of torch have dropped the scripting it decorates with.
        if not hasattr(torch.jit, "script"):
            torch.jit.script = lambda f: f
        from voxcpm import VoxCPM as Model

        self.torch = torch
        self.lock = threading.Lock()
        self.model = Model.from_pretrained(os.environ.get("VOXCPM", "openbmb/VoxCPM2"), load_denoiser=False, optimize=False)

    def speak(self, text: str, seed: int, **more) -> np.ndarray:
        with self.lock:
            self.torch.manual_seed(seed)
            return np.asarray(self.model.generate(text=text, cfg_value=2.0, inference_timesteps=16, **more), dtype=float)

    def design(self, who: str, number: int) -> str:
        said = self.speak(f"({CAST[who][1]}){sample(who)}", 7 + number)
        return keep(f"{who}-voxcpm-{number}", said, self.model.tts_model.sample_rate)

    def say(self, voice: str, bark: str, line: str, take: int) -> tuple[np.ndarray, int]:
        said = self.speak(f"({DELIVERY[bark]}){line}", 100 + take, reference_wav_path=voice)
        return said, self.model.tts_model.sample_rate


def sample(who: str) -> str:
    """What a man says to give others his voice."""
    return " ".join(line for bark in ("chosen", "march") for line in CAST[who][2][bark])


def keep(name: str, sound: np.ndarray, rate: int) -> str:
    path = CACHE / f"voices/{name}.wav"
    path.parent.mkdir(parents=True, exist_ok=True)
    soundfile.write(path, sound, rate)
    return str(path)


class Listener:
    def __init__(self) -> None:
        from faster_whisper import WhisperModel

        self.model = WhisperModel("large-v3-turbo", device="cpu", compute_type="int8", cpu_threads=8)
        self.lock = threading.Lock()

    def understood(self, sound: np.ndarray, locale: str, line: str) -> tuple[float, str]:
        padded = np.concatenate([np.zeros(RATE // 3), sound, np.zeros(RATE // 3)])
        with self.lock:
            parts, _ = self.model.transcribe(resample_poly(padded, 2, 3).astype(np.float32), language=locale[:2], beam_size=5)
            heard = " ".join(part.text for part in parts).strip()
        return difflib.SequenceMatcher(None, plain(line), plain(heard)).ratio(), heard


def plain(text: str) -> str:
    """Letters alone, without accents, vowel marks or the spellings of alif."""
    text = "".join(c for c in unicodedata.normalize("NFKD", text.lower()) if unicodedata.category(c)[0] == "L")
    return re.sub("[ىي]", "ي", text.replace("ة", "ه").replace("ς", "σ"))


def finish(sound: np.ndarray, rate: int, bark: str) -> np.ndarray:
    """One loudness for each kind of line, no rumble and no silence round it."""
    if sound.ndim > 1:
        sound = sound.mean(axis=1)
    if rate != RATE:
        divisor = np.gcd(rate, RATE)
        sound = resample_poly(sound, RATE // divisor, rate // divisor)
    sound = sosfilt(butter(2, 85, "high", fs=RATE, output="sos"), sound)
    frame = RATE // 100
    level = np.sqrt(np.convolve(sound**2, np.ones(frame) / frame, "same"))
    loud = np.flatnonzero(level > level.max() * 10 ** (-34 / 20))
    if not len(loud):
        return sound[:0]
    sound = sound[max(loud[0] - RATE // 100, 0) : loud[-1] + RATE // 12]
    voiced = level[level > level.max() * 0.1]
    gain = 10 ** (LOUD.get(bark, -18.0) / 20) / np.sqrt((voiced**2).mean())
    # A soft knee keeps a shout from being cut off flat.
    sound = np.tanh(sound * gain / 0.9) * 0.9
    ends = min(len(sound) // 4, RATE // 60)
    sound[:ends] *= np.linspace(0, 1, ends)
    sound[-ends:] *= np.linspace(1, 0, ends)
    return sound


class Studio:
    def __init__(self, budget: float) -> None:
        self.gemini = Gemini(budget)
        self.reader = VoxCPM()
        self.listener = Listener()
        self.kept = CACHE / "cast.json"
        self.cast = json.loads(self.kept.read_text()) if self.kept.exists() else {}
        self.lock = threading.Lock()

    def take(self, voice: str, who: str, bark: str, line: str, n: int) -> tuple[float, str, np.ndarray]:
        """A finished take, and how well it can be understood."""
        sound = finish(*self.reader.say(voice, bark, line, n), bark)
        seconds = len(sound) / RATE
        if seconds < 0.15:
            return 0.0, "", sound
        clear, heard = self.listener.understood(sound, CAST[who][0][0], line)
        # A take that runs on has said more than its line.
        return clear - max(0.0, seconds - 1.2 - len(line) * 0.11) * 0.5, heard, sound

    def marks(self, who: str, direction: str, script: str, takes: list[np.ndarray], rounds: int) -> np.ndarray:
        """Each round begins with another take, since the first heard is favoured."""
        total = np.zeros(len(takes))
        for turn in range(rounds):
            order = np.roll(np.arange(len(takes)), -turn * max(len(takes) // rounds, 1))
            total[order] += self.gemini.judge(who, direction, script, [takes[i] for i in order])
        return total / rounds

    def audition(self, who: str) -> dict:
        _, looks, lines = CAST[who]
        chosen, attack = lines["chosen"][1], ("attack", lines["attack"][-1]) if "attack" in lines else ("build", lines["build"][0])
        found = []
        for source, count in ((self.gemini, 3), (self.reader, 4)):
            for number in range(count):
                try:
                    voice = source.design(who, number)
                except Spent as error:
                    print(f"{who} without Gemini: {error}", file=sys.stderr, flush=True)
                    break
                calm = max((self.take(voice, who, "chosen", chosen, n) for n in range(2)), key=lambda t: t[0])
                loud = max((self.take(voice, who, *attack, n) for n in range(2)), key=lambda t: t[0])
                clear = min(calm[0], loud[0])
                if clear > 0.5:
                    found.append((type(source).__name__, voice, clear, np.concatenate([calm[2], np.zeros(RATE // 3), loud[2]])))
        direction = f"first he {DELIVERY['chosen']}; then he {DELIVERY[attack[0]]}"
        marks = self.marks(who, direction, f"{chosen} / {attack[1]}", [f[3] for f in found], 3)
        best = int(np.argmax(marks))
        print(f"cast {who}: " + ", ".join(f"{f[0]} {m:.0f}{'*' if i == best else ''}" for i, (f, m) in enumerate(zip(found, marks))), flush=True)
        return {"looks": looks, "voice": found[best][1]}

    def part(self, who: str, again: bool) -> None:
        had = self.cast.get(who)
        if again or not had or had["looks"] != CAST[who][1]:
            given = self.audition(who)
            with self.lock:
                self.cast[who] = given
                self.kept.write_text(json.dumps(self.cast, indent=1))

    def speak(self, job: tuple[str, str, int, str], most: int) -> tuple[float, str]:
        who, bark, n, line = job
        part, name = self.cast[who], f"{who}-{bark}-{n}"
        takes = []
        for number in range(most):
            takes.append(self.take(part["voice"], who, bark, line, number))
            if sum(t[0] >= 0.85 for t in takes) == 2:
                break
        top = max(t[0] for t in takes)
        good = [t for t in takes if t[0] >= min(top, 0.85)]
        marks = self.marks(who, f"he {DELIVERY[bark]}", line, [t[2] for t in good], 1) if len(good) > 1 else [0.0]
        clear, heard, sound = good[int(np.argmax(marks))]
        soundfile.write(OUT / f"{name}.ogg", sound, RATE, format="OGG", subtype="VORBIS")
        print(f"{clear:.2f} {name} {len(sound) / RATE:.1f}s  {line}  ~ {heard}", flush=True)
        return clear, name


def main() -> int:
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("--only", default="")
    ask.add_argument("--takes", type=int, default=5)
    ask.add_argument("--spend", type=float, default=6.0, help="dollars this run may cost")
    ask.add_argument("--again", action="store_true", help="speak lines that exist already")
    ask.add_argument("--recast", action="store_true", help="audition anew, and speak every line again")
    args = ask.parse_args()
    wanted = [who for who in CAST if not args.only or who in args.only.split(",")]
    studio = Studio(args.spend)
    OUT.mkdir(parents=True, exist_ok=True)
    CACHE.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(lambda who: studio.part(who, args.recast), wanted))
        jobs = [
            (who, bark, n, line)
            for who in wanted
            for bark, lines in CAST[who][2].items()
            for n, line in enumerate(lines)
            if args.again or args.recast or not (OUT / f"{who}-{bark}-{n}.ogg").exists()
        ]
        done = list(pool.map(lambda job: studio.speak(job, args.takes), jobs))
    doubtful = [name for clear, name in done if clear < 0.6]
    print(f"{len(done)} lines, ${studio.gemini.spent:.2f}, {len(doubtful)} hard to understand: {' '.join(doubtful)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
