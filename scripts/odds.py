#!/usr/bin/env python3
# /// script
# dependencies = ["numpy", "scipy"]
# ///
"""Fits the bots' judgement of a fight to fights that were fought.

    cargo run --release -p saladin-protocol --example battle draws 6000 > fights.txt
    uv run scripts/odds.py fights.txt

Reads what `planner/odds.rs` works out from the tables a company is made of, and
finds what each kind is worth beyond that. Prints the `PROVEN` table and how well
the chances agree with who won, on fights the fit has not seen.
"""

import sys

import numpy as np
from scipy.optimize import minimize

FOOT, SHOT, HORSE = "Foot", "Missile", "Horse"
LINES = [line.split() for line in open(sys.argv[1])]
STATS = [r[1:] for r in LINES if r[0] == "#"]
KINDS = [r[0] for r in STATS]
ROLE = np.array([r[1] for r in STATS])
HP, ATTACK, TICKS, CHARGE, BRACES, MEN, WEIGHT, ARMOUR = np.array([[float(v) for v in r[2:]] for r in STATS]).T
# What a blow of the first kind does to the armour of the second.
BITE = np.array([[float(r[2 + int(a)]) for a in ARMOUR] for r in LINES if r[0] == "%"])


def band(text):
    out = np.zeros(len(KINDS))
    for part in text.split(","):
        kind, men = part.split(":")
        out[KINDS.index(kind)] += int(men)
    return out


def parts(ours, foes):
    """Weight of one man of each of our kinds against these foes, as `man` has it."""
    total = foes.sum(1, keepdims=True)
    share = lambda of, role: (of * (ROLE == role)).sum(1, keepdims=True) / of.sum(1, keepdims=True)
    bite = foes @ BITE.T / total
    guard = foes @ BITE / total
    worth = np.sqrt(HP * ATTACK * bite / TICKS / guard)
    horse, shot = share(foes, HORSE), share(foes, SHOT)
    line = share(ours, FOOT) + share(ours, HORSE) / 2
    pikes = (foes * BRACES).sum(1, keepdims=True) / total
    worth = worth * np.where(ROLE == SHOT, 0.8 + np.minimum(line, 0.5) - horse * 0.3 * (1 - line), 1)
    worth = worth * np.where(ROLE == HORSE, (1 + np.minimum(CHARGE - 1, 3) / 10 + shot * 0.25) * (1 - pikes * 0.25), 1)
    return worth * np.where((ROLE == FOOT) & (BRACES == 1), 1 + horse * 0.3, 1)


def main():
    rows = [r for r in LINES if r[0] not in "#%"]
    a, b = np.array([band(r[0]) for r in rows]), np.array([band(r[1]) for r in rows])
    won = np.array([float(r[2]) for r in rows])
    pa, pb = parts(a, b) * a, parts(b, a) * b
    cut = len(rows) * 3 // 4

    def chance(v, at):
        k = np.exp(v[:-1])
        return 1 / (1 + ((pb[at] @ k) / (pa[at] @ k)) ** v[-1])

    def loss(v, at):
        p = np.clip(chance(v, at), 1e-6, 1 - 1e-6)
        return -(won[at] * np.log(p) + (1 - won[at]) * np.log(1 - p)).mean()

    old = np.append(np.zeros(len(KINDS)), 3.0)
    fit = minimize(lambda v: loss(v, slice(cut)) + 1e-4 * (v[:-1] ** 2).sum(), old).x
    fit[:-1] -= fit[KINDS.index("Sergeants")]
    new = slice(cut, None)
    for name, v in [("as reckoned", old), ("as proven", fit)]:
        right = ((chance(v, new) > 0.5) == (won[new] > 0.5)).mean()
        print(f"{name}: log loss {loss(v, new):.3f}, right in {right:.1%}")
    for kind, v in zip(KINDS, np.exp(fit[:-1])):
        print(f"    {kind}: {v:.2f}")
    print(f"exponent {fit[-1]:.2f}")
    host = np.array([a.sum(0) + b.sum(0)])
    each = (parts(host, host) * np.exp(fit[:-1]))[0] * MEN / WEIGHT
    print("worth of a place in the host:", ", ".join(f"{k} {v / each.mean():.2f}" for k, v in zip(KINDS, each)))
    side = lambda of: np.where(of @ np.isin(KINDS, ["Sergeants", "Crossbows", "Knights", "Turcopoles"]), 1, 0)
    ta, tb = a @ (WEIGHT / MEN), b @ (WEIGHT / MEN)
    even = (abs(ta / tb - 1) < 0.07) & (side(a) != side(b))
    print(f"Crusaders win {(won == side(a))[even].mean():.1%} of {even.sum()} even fights")
    p = chance(fit, new)
    for lo in np.arange(0, 1, 0.1):
        at = (p >= lo) & (p < lo + 0.1)
        if at.any():
            print(f"    said {lo + 0.05:.2f}, won {won[new][at].mean():.2f} of {at.sum()}")


main()
