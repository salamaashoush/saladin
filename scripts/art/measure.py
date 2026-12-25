"""Hold every building to the size the game gives it.

    blender -b --factory-startup -noaudio --python-exit-code 1 -P scripts/art/measure.py

`bake.py` runs this first, so nothing that breaks the scale can be baked.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import scale
from assets import ASSETS

GREAT = {"crusader": "cathedral", "ayyubid": "madrasa"}
# Two peoples build the same thing to different shapes: a flat roof stands lower than a gable.
ONE, ALL = 0.25, 0.16


def top(kit):
    """Highest point of the building itself, without the flags and trees about it."""
    aside = {i for first, last in kit.aside for i in range(first, last)}
    return max(v[2] for i, v in enumerate(kit.vertices) if i not in aside) * scale.grown(kit.name)


def variants(look, spec):
    kind = "wall_side_high" if look == "high_wall" else spec["file"]
    for faction in ("crusader", "ayyubid", "neutral"):
        name = f"{kind.format(great=GREAT.get(faction, ''))}_{faction}"
        if name in ASSETS:
            yield name


def main():
    wrong = []
    for look, spec in scale.LIBRARY["structures"].items():
        if not spec["metres"] or look.startswith("great_work_"):
            continue
        want = scale.height(look)
        ratios = {name: top(ASSETS[name](True)) / want for name in variants(look, spec)}
        if not ratios:
            wrong.append(f"{look}: no model")
            continue
        mean = sum(ratios.values()) / len(ratios)
        said = ", ".join(f"{name} {ratio:.2f}" for name, ratio in ratios.items())
        print(f"{look}: {spec['metres']} m, {want:.2f} tiles: {said}")
        if abs(mean - 1) > ALL or any(abs(ratio - 1) > ONE for ratio in ratios.values()):
            wrong.append(f"{look}: {said}")
    for line in wrong:
        print("OFF THE SCALE", line)
    return not wrong


if __name__ == "__main__":
    if not main():
        raise SystemExit(1)
