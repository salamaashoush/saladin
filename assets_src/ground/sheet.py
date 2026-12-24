"""Lit review sheets, no Blender render: layer contact sheet, 3x3 tilings, game-scale downsample.
blender -b -P sheet.py -- <outdir>"""
import json, math, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import numpy as np
import tile as K

SUN = np.array([-.58, .56, .59])
SUN = SUN / np.linalg.norm(SUN)


def load(name, i):
    a = K.read_png(f'{HERE}/layers/{i:02d}_{name}_albedo_height.png') / 255
    b = K.read_png(f'{HERE}/layers/{i:02d}_{name}_normal_rough_ao.png') / 255
    s = a[..., :3]
    a[..., :3] = np.where(s <= .04045, s / 12.92, ((s + .055) / 1.055) ** 2.4)
    return a, b


def crevice(h, span, texel):
    """The design's single extra height tap toward the sun."""
    r = .10
    d = np.round(SUN[:2] / np.hypot(*SUN[:2]) * r / texel).astype(int)
    rise = (np.roll(h, (d[1], -d[0]), (0, 1)) - h) * span
    return 1 - .5 * np.clip((rise - r * SUN[2] / np.hypot(*SUN[:2]) * .35) / .08, 0, 1)


def lit(a, b, span=0, texel=8 / 1024):
    n = b[..., :2] * 2 - 1
    n = np.dstack([n, np.sqrt(np.clip(1 - (n ** 2).sum(-1), 0, 1))])
    d = np.clip(n @ SUN, 0, 1)[..., None] / SUN[2]
    key = np.array([1., .86, .66]) * .95 * d * (crevice(a[..., 3], span, texel)[..., None] if span else 1)
    fill = np.array([.55, .72, 1.]) * .24 * b[..., 3:4] * (.75 + .25 * n[..., 2:3])
    return a[..., :3] * (key + fill)


def shrink(x, k):
    h, w = x.shape[0] // k * k, x.shape[1] // k * k
    return x[:h, :w].reshape(h // k, k, w // k, k, -1).mean((1, 3))


def save(path, x):
    K.write_png(path, np.round(K.srgb(x) * 255).astype('u1'))


if __name__ == '__main__':
    out = sys.argv[sys.argv.index('--') + 1]
    want = sys.argv[sys.argv.index('--') + 2:]
    meta = json.load(open(f'{HERE}/layers/layers.json'))
    for name, m in meta.items():
        if want and name not in want:
            continue
        a, b = load(name, m['index'])
        x = lit(a, b, m['height_span'])
        save(f'{out}/s_{m["index"]:02d}_{name}_full.png', x)
        save(f'{out}/s_{m["index"]:02d}_{name}_game.png', shrink(np.tile(x, (2, 2, 1)), 3)[:640, :640])
        save(f'{out}/s_{m["index"]:02d}_{name}_tiled.png', shrink(np.tile(x, (3, 3, 1)), 4))
