"""Numeric acceptance for every layer. blender -b --python-exit-code 1 -P check.py"""
import json, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import numpy as np
import tile as K
from sheet import load

LUMA = np.array([.2126, .7152, .0722])


def seam(a):
    """Step across the wrap edge over the largest of the six steps beside it. A real joint that happens to lie on
    the edge ramps up through its neighbours; a broken wrap stands alone."""
    worst = 0
    for ax in (0, 1):
        d = np.abs(np.roll(a, -1, ax) - a).mean(tuple(i for i in range(3) if i != ax))
        worst = max(worst, d[-1] / np.r_[d[-4:-1], d[:3]].max())
    return worst


bad = []
print(f'{"layer":16}{"sRGB mean":>10}{"luma p1..p99":>14}{"rough":>12}{"ao min":>8}{"h mean":>8}{"h sd":>6}{"h p5..95":>12}'
      f'{"seam A":>8}{"seam B":>8}{"sd 40px":>9}{"sd >2u":>8}{"nz min":>8}')
for name, m in json.load(open(f'{HERE}/layers/layers.json')).items():
    a, b = load(name, m['index'])
    y = a[..., :3] @ LUMA
    h = a[..., 3]
    sa, sb = seam(a), seam(b)
    n2 = ((b[..., :2] * 2 - 1) ** 2).sum(-1)
    # Slope of the stored normal against the stored height: positive on both axes means right-handed, green up the image.
    s = K.blur(h, .02) * 1.0
    gx, gy = np.roll(s, -1, 1) - np.roll(s, 1, 1), np.roll(s, 1, 0) - np.roll(s, -1, 0)
    cx, cy = -np.corrcoef(gx.ravel(), b[..., 0].ravel())[0, 1], -np.corrcoef(gy.ravel(), b[..., 1].ravel())[0, 1]
    small = y.reshape(256, 4, 256, 4).mean((1, 3))
    coarse = K.blur(y, 1.0)
    rgb = ''.join(f'{int(round(v * 255)):02X}' for v in K.srgb(a[..., :3].mean((0, 1))))
    print(f'{name:16}{rgb:>10}{np.percentile(y, 1):7.3f}{np.percentile(y, 99):7.3f}{b[..., 2].min():6.2f}{b[..., 2].max():6.2f}{b[..., 3].min():8.2f}'
          f'{h.mean():8.2f}{h.std():6.2f}{np.percentile(h, 5):6.2f}{np.percentile(h, 95):6.2f}{sa:8.2f}{sb:8.2f}'
          f'{small.std() / y.mean():9.3f}{coarse.std() / y.mean():8.3f}{np.sqrt(np.clip(1 - n2, 0, 1)).min():8.2f}   n/h {cx:.2f} {cy:.2f}')
    if max(sa, sb) > 1.25 or y.min() < .008 or y.max() > .87 or cx < .1 or cy < .1:
        bad.append(name)
print('FAILED ' + ', '.join(bad) if bad else 'all layers pass')
sys.exit(bool(bad))
