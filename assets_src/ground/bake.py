"""blender -b --python-exit-code 1 -P bake.py -- [layer ...]"""
import json, math, os, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import numpy as np
import tile as K
from tile import T, Tile, blur, carve, facets, fbm, lattice, lin, mix, perlin, rock, sample, scatter, step, stones

OUT = os.path.join(HERE, 'layers')
X, Y = lattice()
HX, HY = lattice(1024)
tau = math.tau


def tint(rng, n, base, value=.06, warm=.03):
    """Per-piece paint drift: value first, a little warm/cool second."""
    w = rng.normal(0, warm, n)
    return base * (1 + rng.normal(0, value, n).clip(-2 * value, 2 * value))[:, None] * np.stack([1 + w, np.ones(n), 1 - w * 1.4], 1)


def strew(t, rng, protos, P, z, size, color, rough, tilt=.12, sink=.25, flat=(.8, 1.1)):
    n = len(P)
    s = np.stack([size * rng.uniform(.9, 1.1, n), size * rng.uniform(.9, 1.1, n), size * rng.uniform(*flat, n)], 1)
    pos = np.stack([P[:, 0], P[:, 1], z - size * sink], 1)
    t.many(protos, rng.integers(0, len(protos), n), pos, rng.uniform(0, tau, n), s, color, np.broadcast_to(rough, n), rng.normal(0, tilt, (n, 2)))


def turf(seed, base, deep, soil, mound, relief, leaf, spacing, wind, bare, stray):
    """Shaggy cushions, half a unit to a unit across, sunk into shorter calm grass."""
    rng = np.random.default_rng(seed)
    t = Tile()
    S = scatter(rng, lambda x, y, r: r.uniform(*mound, len(x)), 6000)
    n = len(S)
    wx, wy = X + .10 * perlin(X, Y, 8, seed + 1), Y + .10 * perlin(X, Y, 8, seed + 2)
    own, e, _, _ = stones(S[:, :2], wx, wy, soft=.05)
    bold = .30 + .70 * step(-.45, .35, fbm(X, Y, 5, seed + 3, 2))
    pad = 1 - np.clip(1 - e / (S[own, 2] * .95), 0, 1) ** 2
    tall = (rng.uniform(.65, 1.1, n) * S[:, 2])[own] * relief
    form = blur(pad * tall * bold, .035) + .05 * fbm(X, Y, 4, seed + 4, 2)
    chip, _ = facets(rng, X, Y, 420, .10, .04)
    grown = step(bare, bare + .22, blur(pad, .05) * .5 + .5 * bold + .10 * fbm(X, Y, 14, seed + 5, 2))
    h = form * grown + .5 * chip * (1 - grown)
    t.ground(h, mix(soil * carve(chip, .05, .08, .25, 40)[..., None], deep, grown), .92)
    P = K.sow(rng, spacing)
    P = P[sample(grown, P[:, 0], P[:, 1]) > rng.uniform(.25, .75, len(P))]
    x, y = P[:, 0], P[:, 1]
    m = len(P)
    o = own[np.floor(y / T * K.RES).astype(int) % K.RES, np.floor(x / T * K.RES).astype(int) % K.RES]
    lift = sample(blur(pad, .04) * bold, x, y)
    clump = tint(rng, n, base, .055, .03)
    col = clump[o] * ((.84 + .24 * lift) * (1 + rng.normal(0, .045, m)))[:, None]
    col = mix(col, col * np.array([1.12, 1.02, .86]), step(.05, .7, perlin(x, y, 6, seed + 6)) * .8)
    L = rng.uniform(*leaf[0], m) * (.75 + .35 * lift)
    t.thatch(rng, h, form, P, L, rng.uniform(*leaf[1], m), col, wind, stray)
    print('  mounds', n, 'leaves', m)
    return t


def lush_turf():
    return turf(11, lin(0x71814E), lin(0x606F41), lin(0x66643F), (.20, .38), .62, ((.17, .27), (.044, .068)), .072, (.30, -.42), -1, .45)


def dry_turf():
    return turf(23, lin(0xB09E67), lin(0x8B7A50), lin(0x978362), (.19, .37), .58, ((.20, .33), (.032, .050)), .070, (.55, -.36), .33, .34)


def forest_floor():
    rng = np.random.default_rng(31)
    t = Tile()
    drift = .5 + .5 * fbm(X, Y, 5, 32, 2)
    mass = np.full_like(X, -9.)
    for x, y, r in scatter(rng, lambda x, y, r: r.uniform(.36, .62, len(x)), 4000):
        if rng.random() < .62:
            mass = np.maximum(mass, 1 - np.hypot(K.wrap(X - x), K.wrap(Y - y)) / (r * .92))
    mass += .42 * perlin(X, Y, 13, 36) + .16 * perlin(X, Y, 29, 37)
    lump = .5 + .5 * perlin(X, Y, 15, 41)
    dome = blur(step(.14, .62, mass), .03) * (.16 + .16 * lump)
    chip, _ = facets(rng, X, Y, 500, .16, .06)
    earth = .10 * drift + .02 * fbm(X, Y, 12, 33, 3) + .7 * chip
    h = np.where(dome > .02, np.maximum(earth, .05 + .10 * drift + dome), earth)
    green = mix(lin(0x524F36), lin(0x686840), step(.06, .22, dome)) 
    c = np.where((dome > .02)[..., None], green, mix(lin(0x5D4B39), lin(0x4D4030), step(.3, .7, drift)) * carve(earth, .05, .08, .3, 30)[..., None])
    t.ground(h, c, .93)
    G = K.sow(rng, .048)
    G = G[sample(dome, G[:, 0], G[:, 1]) > .05]
    g = len(G)
    k = sample(lump, G[:, 0], G[:, 1])
    t.thatch(rng, h, blur(h, .03), G, rng.uniform(.10, .16, g), rng.uniform(.035, .055, g), tint(rng, g, lin(0x696942), .045, .025) * (.82 + .32 * k)[:, None], stray=.7, rough=.9)
    leaves = []
    for _ in range(10):
        a, w = np.linspace(0, 1, 6), rng.uniform(.20, .30)
        half = w * np.sin(np.pi * a ** .8) + .01
        curl, fold = rng.uniform(.05, .35), rng.uniform(.1, .3)
        V, C = [], []
        for u, q in zip(a, half):
            z = curl * (u - .5) ** 2 * 2
            V += [(u - .5, -q, z + fold * q), (u - .5, 0, z), (u - .5, q, z + fold * q)]
            C += [1.04, .84, 1.0]
        F = [f for r in range(5) for c in range(2) for o in [r * 3 + c] for f in ((o, o + 1, o + 4), (o, o + 4, o + 3))]
        leaves.append(K.Proto(V, F, C, False, None, .35))

    def litter(x, y, r):
        k = sample(drift, x, y) - 1.6 * sample(dome, x, y)
        return np.where(k > r.uniform(.22, .58, len(x)), r.uniform(.040, .085, len(x)), 0)
    L = scatter(rng, litter, 9000)
    n = len(L)
    tones = np.array([lin(c) for c in (0x8A6A42, 0x7B5D3A, 0x957A4C, 0x745B39, 0x80673F)])
    s = L[:, 2] * 3.3
    z = sample(h, L[:, 0], L[:, 1]) + rng.uniform(.01, .05, n)
    t.many(leaves, rng.integers(0, 10, n), np.stack([L[:, 0], L[:, 1], z], 1), rng.uniform(0, tau, n), np.stack([s, s, s], 1),
           tones[rng.integers(0, 5, n)] * rng.uniform(.9, 1.1, (n, 1)), np.full(n, .78), rng.normal(0, .16, (n, 2)))
    B = scatter(rng, lambda x, y, r: r.uniform(.2, .4, len(x)), 60, 26)
    q = len(B)
    twig = rock(rng, 6, .9, .15)
    s = np.stack([B[:, 2] * 1.1, np.full(q, .030), np.full(q, .030)], 1)
    t.many([twig], np.zeros(q, int), np.stack([B[:, 0], B[:, 1], sample(h, B[:, 0], B[:, 1]) + .05], 1), rng.uniform(0, tau, q), s, tint(rng, q, lin(0x6F5A43), .06, .02), np.full(q, .85))
    print('  leaves', n)
    return t


def clods(t, rng, h, seed, base, size, tries, mask, sink=.55, flat=(.7, 1.), rough=.92, value=.05):
    protos = [rock(rng, cuts=8, flat=.6, width=.12) for _ in range(16)]
    P = scatter(rng, lambda x, y, r: np.where(mask(x, y, r), size[0] + (size[1] - size[0]) * r.uniform(0, 1, len(x)) ** 2.2, 0), tries)
    strew(t, rng, protos, P, sample(h, P[:, 0], P[:, 1]), P[:, 2] * 1.05, tint(rng, len(P), base, value, .02), rough, .14, sink, flat)
    return len(P)


def packed_soil():
    """Trodden earth: broad chiselled pans, scuffed flat, with stones pressed into the hollows."""
    rng = np.random.default_rng(41)
    t = Tile()
    wx, wy = HX + .12 * perlin(HX, HY, 6, 42), HY + .12 * perlin(HX, HY, 6, 43)
    big, own = facets(rng, wx, wy, 95, .055, .06, step_=.28)
    fine, _ = facets(rng, wx, wy, 900, .10, .03)
    rough = step(-.25, .45, fbm(HX, HY, 4, 44, 2))
    h = big + .75 * fine * rough + .03 * fbm(HX, HY, 3, 45, 2)
    h = blur(h, .012)
    drift = rng.normal(0, .035, 95)[own]
    c = mix(lin(0x7F6A50), lin(0x958060), step(-.09, .07, h)) * (carve(h, .06, .10, .34, 38) * (1 + drift + .03 * fbm(HX, HY, 24, 46, 2)))[..., None]
    t.ground(h, c, .91 - .06 * (1 - rough))
    n = clods(t, rng, h, 46, lin(0x8D775B), (.05, .17), 1300, lambda x, y, r: sample(rough, x, y) > r.uniform(.45, 1.1, len(x)), sink=.42, flat=(.55, .8), value=.04)
    protos = [rock(rng, 9, .55, .10) for _ in range(12)]
    P = scatter(rng, lambda x, y, r: np.where(sample(rough, x, y) > r.uniform(.5, 1.2, len(x)), r.uniform(.04, .10, len(x)), 0), 500, 110)
    strew(t, rng, protos, P, sample(h, P[:, 0], P[:, 1]), P[:, 2], tint(rng, len(P), lin(0xAD9676), .05, .02), .82, sink=.35)
    print('  clods', n, 'stones', len(P))
    return t


def ploughed_soil():
    rng = np.random.default_rng(53)
    t = Tile()
    rows = 12
    wob = .12 * perlin(HX, HY, 3, 54) + .05 * perlin(HX, HY, 9, 55)
    ph = (HY + wob) / T * rows
    f = ph - np.floor(ph)
    ridge = np.where(f < .60, step(0, .60, f), 1 - step(.60, 1, f))
    slab, own = facets(rng, HX + .06 * fbm(HX, HY, 12, 56, 2), HY, 700, .34, .14, squash=1.5, step_=.6)
    h = blur(.15 * ridge * (1 + .30 * perlin(HX, HY, 9, 57)) + slab * (.30 + .75 * ridge), .010)
    c = mix(lin(0x5C4836), lin(0x80654D), step(.05, .85, ridge)) * (carve(h, .06, .13, .32, 18) * (1 + rng.normal(0, .045, 700)[own]))[..., None]
    t.ground(h, c, .93)

    def on_ridge(x, y, r):
        return sample(ridge, x, y) > r.uniform(.2, 1.3, len(x))
    n = clods(t, rng, h, 58, lin(0x7A5F47), (.05, .20), 2600, on_ridge, sink=.35, flat=(.75, 1.1), value=.05)
    print('  clods', n)
    return t


def crests(kx, ky, bend, steep, seed):
    """Wind crests with whole numbers of waves across the tile, so they close without a fork: a fork is the one
    mark in plain sand the eye finds again in every repeat. 0 in the trough, 1 on the crest, steep on the lee side."""
    ph = (kx * X + ky * Y) / T + bend * (perlin(X, Y, 3, seed) + .24 * perlin(X, Y, 7, seed + 1) + .03 * perlin(X, Y, 15, seed + 2))
    f = ph - np.floor(ph)
    return np.where(f < steep, step(0, steep, f), 1 - step(steep, 1, f))


def rippled_sand():
    t = Tile()
    w = crests(13, 5, .85, .68, 61)
    calm = step(-.55, .45, perlin(X, Y, 5, 64) + .6 * perlin(X, Y, 9, 65))
    amp = .22 + .78 * calm
    swell = fbm(X, Y, 3, 63, 2)
    h = blur(.085 * (w - .5) * amp, .016) + .05 * swell
    c = mix(lin(0xC4AC80), lin(0xDAC59C), step(-.45, .5, (w - .5) * amp)) * (1 + .04 * swell + .02 * fbm(X, Y, 32, 64, 2))[..., None]
    t.ground(h, c, .86 - .05 * w * amp)
    return t


def gravel_scree():
    rng = np.random.default_rng(71)
    t = Tile()
    dense = .5 + .5 * fbm(X, Y, 5, 72, 2)
    h = .10 * dense + .03 * fbm(X, Y, 18, 73, 3)
    t.ground(h, mix(lin(0x8C7C66), lin(0x76695A), dense) * (1 + .12 * fbm(X, Y, 30, 74, 2))[..., None], .9)
    protos = [rock(rng, int(rng.integers(5, 8)), .72, .09) for _ in range(30)]

    def radius(x, y, r):
        k = sample(dense, x, y)
        return .05 + .23 * r.uniform(0, 1, len(x)) ** 2.4 * step(.25, .62, k)
    P = scatter(rng, lambda *a: radius(*a) * .74, 16000)
    r = P[:, 2] / .74
    n = len(P)
    pal = np.array([lin(c) for c in (0xB0A28B, 0xA59B8C, 0xBBAE95, 0x9B9184)])
    col = pal[rng.integers(0, 4, n)] * (1 + rng.normal(0, .035, n))[:, None] * (.84 + .7 * np.clip(r, 0, .25))[:, None]
    strew(t, rng, protos, P, sample(h, P[:, 0], P[:, 1]), r * 1.22, col, .84, .11, .14, (.75, 1.05))
    print('  stones', n)
    return t


def cobbled_path():
    rng = np.random.default_rng(83)
    t = Tile()
    S = scatter(rng, lambda x, y, r: r.uniform(.135, .19, len(x)), 9000)
    P = np.array([c.mean(0) for c in K.cells(S[:, :2], 3, 1.18)]) % T
    n = len(P)
    wx, wy = HX + .018 * fbm(HX, HY, 26, 84, 2), HY + .018 * fbm(HX, HY, 26, 85, 2)
    own, e, ox, oy = stones(P, wx, wy, 1.18, soft=.028)
    e = e - rng.uniform(.006, .022, n)[own]
    chip, _ = facets(rng, HX, HY, 1500, .10, .02)
    g = rng.normal(0, .075, (n, 2))[own]
    top = rng.uniform(.10, .165, n)[own] + g[..., 0] * ox + g[..., 1] * oy - .16 * (ox ** 2 + oy ** 2) + .30 * chip
    flank = 1 - np.clip(1 - e / .070, 0, 1) ** 2.2
    stone = np.where(e > 0, top * flank, -1)
    bed = .055 + .022 * fbm(HX, HY, 7, 86, 2) + .008 * fbm(HX, HY, 40, 87, 2)
    h = np.maximum(stone, bed) + .05 * fbm(HX, HY, 4, 88, 2)
    pal = np.array([lin(c) for c in (0xABA08A, 0xA0957F, 0xB3A995, 0x999080)])[rng.integers(0, 4, n)] * (1 + rng.normal(0, .035, n))[:, None]
    c = np.where((stone > bed)[..., None], pal[own] * carve(h, .06, .10, .38, 26)[..., None], lin(0x7A6A54) * (.92 + .10 * fbm(HX, HY, 24, 89, 2))[..., None])
    t.ground(h, c, np.where(stone > bed, .74, .92))
    print('  setts', n)
    return t


def cracked_mud():
    rng = np.random.default_rng(97)
    t = Tile()
    S = scatter(rng, lambda x, y, r: r.uniform(.27, .60, len(x)), 5000)
    n = len(S)
    wx = HX + .10 * perlin(HX, HY, 7, 98) + .035 * fbm(HX, HY, 20, 99, 2)
    wy = HY + .10 * perlin(HX, HY, 7, 100) + .035 * fbm(HX, HY, 20, 101, 2)
    own, e, ox, oy = stones(S[:, :2], wx, wy, soft=.02)
    F = scatter(rng, lambda x, y, r: r.uniform(.30, .42, len(x)), 5000)
    _, fine, _, _ = stones(F[:, :2], wx, wy)
    broken = rng.random(n)[own] < .30
    gap = rng.uniform(.018, .05, n)[own]
    e = np.where(broken, np.minimum(e - gap, fine - .008), e - gap)
    size = S[own, 2]
    curl = .075 * np.exp(-np.clip(e, 0, 9) / (.32 * size))
    g = rng.normal(0, .045, (n, 2))[own]
    z = .15 + rng.uniform(-.02, .02, n)[own] + g[..., 0] * ox + g[..., 1] * oy + curl + .010 * fbm(HX, HY, 14, 102, 2)
    lip = 1 - np.clip(1 - e / .04, 0, 1) ** 2
    h = np.where(e > 0, z * lip, 0) + .012 * fbm(HX, HY, 20, 103, 2) * (e <= 0)
    salt = step(-.45, .55, fbm(HX, HY, 3, 104, 2) + .5 * perlin(HX, HY, 11, 105))
    crust = step(.01, .10, curl) * .35 + .65 * salt
    c = mix(lin(0xB6A587), lin(0xCFC5AF), crust) * (1 + rng.normal(0, .028, n)[own])[..., None]
    c = np.where((e > 0)[..., None], c, lin(0x8C775C)) * carve(h, .05, .06, .24, 18)[..., None]
    t.ground(h, c, .90 - .14 * crust * (e > 0))
    print('  plates', n)
    return t


def bedrock_strata():
    """Up the image is up the cliff; on flat rock the same beds read as weathered steps."""
    rng = np.random.default_rng(103)
    t = Tile()
    beds = np.array([1.25, .80, 1.35, .85, 1.10, 1.45, 1.20])
    tones = np.array([lin(c) for c in (0xBCAB8B, 0xA59679, 0xC3B493, 0xAB9A80, 0xB7A687, 0xBFB091, 0xA8987C)])
    proud = np.array([.24, .08, .20, .11, .16, .26, .09])
    dip = .22 * perlin(HX, HY, 2, 104) + .09 * perlin(HX, HY, 6, 105) + .03 * perlin(HX, HY, 18, 106)
    y = (HY + dip) % T
    top = np.cumsum(beds)
    k = np.clip(np.searchsorted(top, y, side='right'), 0, 6)
    v = (y - (top[k] - beds[k])) / beds[k]
    slab, own = facets(rng, HX, HY + dip, 88, .09, .10, squash=1.9, step_=.38)
    small, _ = facets(rng, HX, HY + dip, 620, .18, .05, squash=1.6, step_=.35)
    foot, brow = v * beds[k], (1 - v) * beds[k]
    face = proud[k] * (1 - .32 * v) + slab + .20 * small
    shut = .55 * step(.0, .5, perlin(HX, HY, 6, 109))
    seam = 1 - (1 - step(-.02, .15, foot) * (.35 + .65 * step(0, .24, brow))) * (1 - shut)
    h = blur(-.12 + (face + .12) * seam, .010)
    c = tones[k] * (carve(h, .07, .12, .34, 11) * (1 + rng.normal(0, .03, 88)[own] - .16 * (1 - seam)))[..., None]
    t.ground(h, c, .84 - .06 * seam)
    return t


def broken_rock():
    rng = np.random.default_rng(113)
    t = Tile()
    S = scatter(rng, lambda x, y, r: .17 + .52 * r.uniform(0, 1, len(x)) ** 1.5, 5000)
    n = len(S)
    wx, wy = HX + .05 * fbm(HX, HY, 7, 114, 2), HY + .05 * fbm(HX, HY, 7, 115, 2)
    own, e, ox, oy = stones(S[:, :2], wx, wy, 1.25, weight=S[:, 2] ** 2 * .5)
    e = e - (rng.uniform(-.01, .02, n)[own] + .07 * step(.05, .5, perlin(HX, HY, 5, 117)))
    size = S[:, 2]
    g = rng.normal(0, .13, (n, 2))[own]
    chip, co = facets(rng, HX, HY, 330, .17, .03, step_=.12)
    z = (.09 + .22 * size * rng.uniform(.5, 1.3, n))[own] + g[..., 0] * ox + g[..., 1] * oy + chip
    slope = rng.uniform(.60, 1.3, n)[own]
    h = np.maximum(np.minimum(z, e * slope), -.02 + .03 * fbm(HX, HY, 14, 116, 3))
    h = blur(h, .008)
    pal = np.array([lin(c) for c in (0xA89E8E, 0x9E9486, 0xAFA490, 0x9A9185)])[rng.integers(0, 4, n)]
    c = np.where((e > .01)[..., None], pal[own] * (1 + rng.normal(0, .035, 330)[co])[..., None], lin(0x877A68)) * carve(h, .06, .13, .34, 12)[..., None]
    t.ground(h, c, .82)
    protos = [rock(rng, 7, .7, .10) for _ in range(12)]
    P = scatter(rng, lambda x, y, r: np.where((sample(h, x, y) < .09) & (perlin(x, y, 5, 117) > .12), r.uniform(.04, .15, len(x)), 0), 1500, 110)
    strew(t, rng, protos, P, sample(h, P[:, 0], P[:, 1]), P[:, 2] * 1.2, tint(rng, len(P), lin(0xA0968A), .05, .02), .84, .2)
    print('  slabs', n, 'rubble', len(P))
    return t


def wind_snow():
    """Packed drifts a unit or two long, rounded to windward and cut to a lip on the lee."""
    t = Tile()
    a = crests(6, 3, .62, .76, 141)
    k = step(-.55, .40, perlin(X, Y, 5, 126) + .5 * perlin(X, Y, 9, 127))
    h = blur(.115 * (a - .5) * (.18 + .82 * k), .034) + .05 * fbm(X, Y, 4, 128, 2)
    c = mix(lin(0xCAD5E2), lin(0xE5EAEF), step(-.07, .07, h)) * carve(h, .12, .03, .10, 9)[..., None]
    t.ground(h, c, .72 - .10 * a)
    return t


LAYERS = [lush_turf, dry_turf, forest_floor, packed_soil, ploughed_soil, rippled_sand, gravel_scree, cobbled_path, cracked_mud, bedrock_strata, broken_rock, wind_snow]


def ease(n, steepest=.80):
    """Rolls slopes off below `steepest`. A 36 degree sun turns anything steeper than 0.73 black, and flat ground
    has no cast shadow to justify it."""
    s = n[..., :2] / np.maximum(n[..., 2:], 1e-3)
    s = s / np.sqrt(1 + (s ** 2).sum(-1, keepdims=True) / steepest ** 2)
    n = np.dstack([s, np.ones(s.shape[:2])])
    return n / np.linalg.norm(n, axis=2, keepdims=True)


def level(h):
    """Every layer gets the same 2nd..98th percentile span and the same mean, so no ground type wins every border."""
    lo, hi = np.percentile(h, (2, 98))
    x = (h - lo) / (hi - lo) * .84 + .08
    x = np.where(x < .08, .08 * np.exp((x - .08) / .08), np.where(x > .92, 1 - .08 * np.exp((.92 - x) / .08), x))
    a, b = .35, 3.
    for _ in range(40):
        g = (a + b) / 2
        a, b = (g, b) if (x ** g).mean() > .48 else (a, g)
    return x ** g, (hi - lo) / .84, g


if __name__ == '__main__':
    want = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    spp = int(os.environ.get('SPP', 256))
    info = os.path.join(OUT, 'layers.json')
    os.makedirs(OUT, exist_ok=True)
    meta = json.load(open(info)) if os.path.exists(info) else {}
    for i, fn in enumerate(LAYERS):
        name = fn.__name__
        if want and name not in want:
            continue
        t0 = time.time()
        print(name)
        t = fn()
        print(f"  built in {time.time() - t0:.1f}s")
        alb, nrm, h, rough, ao = K.bake(t, spp)
        hh, span, gamma = level(h)
        nrm = ease(nrm)
        A = np.dstack([K.srgb(alb), hh])
        B = np.dstack([nrm[..., 0] * .5 + .5, nrm[..., 1] * .5 + .5, rough, ao])
        q = lambda a: np.clip(np.round(a * 255), 0, 255).astype('u1')
        K.write_png(f'{OUT}/{i:02d}_{name}_albedo_height.png', q(A), True)
        K.write_png(f'{OUT}/{i:02d}_{name}_normal_rough_ao.png', q(B))
        meta[name] = dict(index=i, height_span=round(float(span), 4), height_gamma=round(float(gamma), 3))
        json.dump(dict(sorted(meta.items(), key=lambda m: m[1]['index'])), open(info, 'w'), indent=1)
        print(f'  {time.time() - t0:.1f}s span {span:.3f}u gamma {gamma:.2f}')
