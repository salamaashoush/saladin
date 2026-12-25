"""A man (or woman) as a rigged sculpture, and everything he can wear or hold.

Lengths are in his own unit, whose joints the client fixes: hip 0.46, waist
0.60, neck 0.88, shoulder 0.85 at x 0.186, elbow 0.68, palm 0.51, knee 0.235.
`L` parts sit at -x because the client mirrors every rider and walker at load.
Heads, hands, shields and headgear are drawn large: a man is 25 pixels tall.

The client dyes cloth on the trunk and arms with the owner's colour, turns mail
on the trunk into a surcoat and paints a shield's outer face. Cloth that must
keep its own colour there is given the plain class instead.
"""

import math

from mathutils import Vector

from sculpt import CLOTH, LEATHER, MAIL, METAL, SKIN, STONE, TEAM, TIMBER, Sculpt, linear, mixed, scaled

PLAIN = STONE
DYED = linear(0xA9A9A9)
LINEN = linear(0xD8C9A4)
CREAM = linear(0xEBDFC2)
STEEL = linear(0xA7ABB0)
DARK_STEEL = linear(0x6E7277)
RING_MAIL = linear(0x8A8D90)
BRASS = linear(0xC9983A)
HIDE = linear(0x6B4327)
DARK_HIDE = linear(0x3B2517)
ASH = linear(0x8B6A41)
SOOT = linear(0x231C18)
SKINS = [linear(c) for c in (0xC98F66, 0xB97B50, 0xA66A42, 0xD9A67E, 0x8E5735)]
HAIRS = [linear(c) for c in (0x2A1A10, 0x3F2714, 0x1A1310, 0x6B431F, 0x8D8478)]
SADDLE = 0.64
PALM = 0.51
SHOULDER = 0.186


def _weave(color):
    """Cloth that keeps its colour is given the plain class, or the client dyes it."""
    return CLOTH if color == TEAM else PLAIN


class Person(Sculpt):
    def __init__(self, name, unit, seed=0, mounted=False, skin=None):
        super().__init__(name, seed, unit)
        self.mounted, self.lift, self.bulk = mounted, SADDLE if mounted else 0.0, 1.0
        self.trunk = "RiderBody" if mounted else "Body"
        self.skin = skin or self.random.choice(SKINS)
        self.hair = self.random.choice(HAIRS)
        up = self.lift
        if mounted:
            self.joint("RiderBody", (0, 0.46 + up, 0))
        for side, x in (("L", -1), ("R", 1)):
            self.joint("Arm" + side, (x * SHOULDER, 0.85 + up, 0))
            self.joint("Forearm" + side, (x * SHOULDER, 0.68 + up, 0))
            self.joint("Leg" + side, (x * 0.096, 0.46 + up, 0))
            self.joint("Weapon" + side, (x * SHOULDER, PALM + up, 0))
        self.part = self.trunk

    # Everything below is described for a man on foot; `up` seats a rider.

    def rings(self, rings):
        return [(r[0] + self.lift, *r[1:]) for r in rings]

    def trunk_loft(self, rings, color, surface, seg=14, **options):
        self.part = self.trunk
        self.loft(self.rings(rings), color, surface, seg, **options)

    # -- body -------------------------------------------------------------

    def torso(self, color, surface=CLOTH, bulk=1.0, chest=1.0, collar=None, fold=None):
        b = self.bulk = bulk
        self.trunk_loft([
            (0.44, 0.098 * b, 0.072 * b), (0.56, 0.103 * b, 0.077 * b), (0.60, 0.114 * b, 0.086 * b), (0.69, 0.136 * b, 0.100 * b * chest),
            (0.77, 0.156 * b, 0.106 * b * chest), (0.825, 0.160 * b, 0.095 * b), (0.855, 0.128 * b, 0.082 * b), (0.866, 0.098 * b, 0.072 * b),
            (0.867, 0.098 * b, 0.072 * b, 0, 0, collar or LINEN), (0.892, 0.060, 0.058, 0, 0, collar or LINEN),
        ], color, surface, fold=fold)

    def skirt(self, hem, color, surface=CLOTH, flare=0.17, top=0.61, trim=None, bulk=1.0, folds=7, depth=0.07, split=False):
        """Cloth from the belt to `hem`, with its inside closed off in shadow."""
        phase = self.random.uniform(0, 6)
        edge = trim or color
        # The client stops dyeing cloth at the knee, so a longer skirt is painted there.
        low, dyed = color, []
        if surface == CLOTH and color == DYED and hem < 0.32:
            low, t = TEAM, (top - 0.335) / (top - hem)
            wide = 0.119 * bulk + (flare * 0.95 - 0.119 * bulk) * t
            dyed = [(0.336, wide, wide * 0.85), (0.335, wide, wide * 0.85, 0, 0, TEAM)]
            edge = trim or TEAM
        middle = (top + hem) / 2

        def fold(angle, t):
            hang = min(1.0, t * 1.6)
            gap = 0.22 * hang if split and abs(math.cos(angle)) < 0.16 else 0.0
            return 1 + depth * hang * math.cos(folds * angle + phase) - gap

        inside = scaled(color, 0.35) if surface == CLOTH else SOOT
        # A long skirt falls straight from the hips and opens low down; a short
        # one stands off at once. Folds that reach the ground want finer cloth.
        long = hem < 0.2
        seg = 32 if long else 22
        fall = [(middle + 0.05, 0.128 * bulk + flare * 0.10, 0.100 * bulk + flare * 0.10)]
        if long:
            fall = [(top - (top - hem) * t, *(b * bulk + (flare * k - b * bulk) * t**1.35 for b, k in ((0.122, 1.0), (0.096, 0.86)))) for t in (0.14, 0.32, 0.52, 0.72)]
        self.trunk_loft([
            (top, 0.119 * bulk, 0.091 * bulk), *fall, *dyed, (hem + 0.035, flare * 0.93, flare * 0.80, 0, 0, low),
            (hem + 0.030, flare * 0.95, flare * 0.82, 0, 0, edge), (hem, flare, flare * 0.86, 0, 0, edge),
        ], color, surface, seg=seg, fold=fold, caps=(False, False))
        self.trunk_loft([(hem, flare * 0.985, flare * 0.845), (hem + 0.09, flare * 0.6, flare * 0.5)], inside, PLAIN, seg=seg, fold=lambda a, t: fold(a, 1.0), caps=(False, True))

    def belt(self, color=HIDE, y=0.60, bulk=1.0, buckle=BRASS, wide=0.034, surface=LEATHER):
        bulk = max(bulk, self.bulk)
        self.trunk_loft([(y - wide / 2, 0.127 * bulk, 0.099 * bulk), (y + wide / 2, 0.127 * bulk, 0.099 * bulk)], color, surface)
        if buckle:
            self.box((0, y + self.lift, 0.106 * bulk), (0.042, 0.040, 0.016), buckle, METAL)

    def sash(self, color=TEAM, y=0.60, bulk=1.0, tail=True):
        bulk = max(bulk, self.bulk)
        self.trunk_loft([(y - 0.034, 0.128 * bulk, 0.100 * bulk), (y, 0.136 * bulk, 0.107 * bulk), (y + 0.034, 0.128 * bulk, 0.100 * bulk)], color, _weave(color))
        if tail:
            self.box((0.055, y + self.lift - 0.09, 0.112 * bulk), (0.045, 0.16, 0.016), color, _weave(color))

    def arms(self, sleeve, surface=CLOTH, cuff=None, bulk=1.0, lower=None, lower_surface=None, glove=None, bare=False):
        up, k = self.lift, bulk
        lower, lower_surface = lower or sleeve, surface if lower_surface is None else lower_surface
        for side, x in (("L", -SHOULDER), ("R", SHOULDER)):
            self.part = "Arm" + side
            inward = -0.018 if x > 0 else 0.018
            self.loft(self.rings([(0.638, 0.014 * k, 0.016 * k), (0.645, 0.030 * k, 0.034 * k), (0.662, 0.042 * k, 0.046 * k), (0.72, 0.046 * k, 0.050 * k), (0.785, 0.051 * k, 0.057 * k), (0.825, 0.049 * k, 0.056 * k, 0, inward * 0.6), (0.850, 0.038 * k, 0.046 * k, 0, inward * 1.2), (0.864, 0.016 * k, 0.022 * k, 0, inward * 1.7)]),
                      sleeve, surface, 9, at=(x, 0))
            self.part = "Forearm" + side
            if bare:
                self.loft(self.rings([(0.545, 0.025, 0.027), (0.62, 0.032, 0.035), (0.70, 0.034, 0.038)]), self.skin, SKIN, 8, at=(x, 0))
                self.loft(self.rings([(0.632, 0.044 * k, 0.048 * k), (0.690, 0.042 * k, 0.046 * k), (0.708, 0.034 * k, 0.038 * k), (0.719, 0.015 * k, 0.017 * k)]), sleeve, surface, 9, at=(x, 0))
            else:
                self.loft(self.rings([(0.548, 0.032 * k, 0.034 * k, 0, 0, cuff), (0.575, 0.034 * k, 0.036 * k, 0, 0, cuff), (0.58, 0.033 * k, 0.036 * k), (0.685, 0.041 * k, 0.045 * k), (0.707, 0.034 * k, 0.038 * k), (0.719, 0.015 * k, 0.017 * k)]), lower, lower_surface, 9, at=(x, 0))
            hand, kind = (glove, LEATHER) if glove else (self.skin, SKIN)
            self.ball((x, PALM + up, 0.004), (0.031, 0.044, 0.038), hand, kind, 8, 5)
            self.ball((x * 0.88, PALM + up + 0.012, 0.030), (0.014, 0.024, 0.016), hand, kind, 6, 3)
        self.part = self.trunk

    def legs(self, hose, boot=DARK_HIDE, surface=CLOTH, tall=0.13, bulk=1.0, wraps=None):
        for side, x in (("L", -0.096), ("R", 0.096)):
            self.part = "Leg" + side
            if self.mounted:
                out = 1 if x > 0 else -1
                self.tube([(0.07 * out, 1.09, 0.0), (0.19 * out, 1.03, 0.08), (0.262 * out, 0.93, 0.135), (0.275 * out, 0.86, 0.125)], [(0.062, 0.066), (0.066, 0.066), (0.054, 0.056), (0.050, 0.052)], hose, surface, 8)
                self.tube([(0.274 * out, 0.90, 0.13), (0.283 * out, 0.76, 0.075), (0.288 * out, 0.61, 0.035)], [0.050, 0.047, 0.038], boot, LEATHER, 8)
                self.ball((0.290 * out, 0.590, 0.082), (0.036, 0.032, 0.085), boot, LEATHER, 8, 4)
                self.tube([(0.318 * out, 0.70, 0.05), (0.318 * out, 0.548, 0.05), (0.262 * out, 0.548, 0.05), (0.262 * out, 0.62, 0.05)], 0.008, DARK_STEEL, METAL, 5, side=(0, 0, 1))
                continue
            b = bulk
            self.loft([(tall - 0.02, 0.042 * b, 0.046 * b), (0.19, 0.050 * b, 0.055 * b, -0.004), (0.26, 0.050 * b, 0.054 * b), (0.36, 0.054 * b, 0.062 * b), (0.44, 0.044 * b, 0.064 * b, 0, -0.012 if x > 0 else 0.012), (0.49, 0.026 * b, 0.044 * b, 0, -0.030 if x > 0 else 0.030)], hose, surface, 9, at=(x, 0))
            self.loft([(0.02, 0.042, 0.050, -0.004), (0.06, 0.039, 0.044, -0.004), (tall, 0.050, 0.054, -0.002), (tall + 0.012, 0.044, 0.048)], boot, LEATHER, 9, at=(x, 0))
            self.ball((x * 1.04, 0.026, 0.044), (0.043, 0.036, 0.092), boot, LEATHER, 9, 4, low=-0.72)
            if wraps:
                for y in (0.13, 0.165, 0.20):
                    self.loft([(y, 0.056 * b, 0.061 * b), (y + 0.022, 0.057 * b, 0.062 * b)], wraps, PLAIN, 9, at=(x, -0.004))
        self.part = self.trunk

    # -- head -------------------------------------------------------------

    def face(self, beard=0.0, woman=False, hair=True):
        up = self.lift
        self.part = self.trunk
        self.loft(self.rings([(0.862, 0.046, 0.048), (0.93, 0.040, 0.044)]), self.skin, SKIN, 8)
        self.loft(self.rings([(0.892, 0.030, 0.032, 0.030), (0.912, 0.052, 0.056, 0.018), (0.950, 0.070, 0.078, 0.008), (1.000, 0.076, 0.086, 0.002), (1.045, 0.070, 0.082, -0.002), (1.080, 0.046, 0.056, -0.004), (1.090, 0.012, 0.014, -0.004)]), self.skin, SKIN, 12)
        if self.coarse > 1:
            self._features(beard, woman)
        else:
            self.box((0, 0.972 + up, 0.089), (0.018, 0.034, 0.026), scaled(self.skin, 1.04), SKIN, taper=0.55)
        for x in (-0.030, 0.030) if self.coarse <= 1 else ():
            self.box((x, 0.990 + up, 0.0795), (0.017, 0.012, 0.010), SOOT, PLAIN)
            if not woman:
                self.box((x, 1.008 + up, 0.0815), (0.032, 0.009, 0.012), self.hair, PLAIN)
        if hair:
            self.loft(self.rings([(0.935, 0.066, 0.050, -0.040), (0.99, 0.083, 0.074, -0.022), (1.05, 0.081, 0.085, -0.012), (1.090, 0.056, 0.062, -0.010), (1.104, 0.014, 0.016, -0.008)]), self.hair, PLAIN, 11)
        if beard:
            self.loft(self.rings([(0.955 - 0.085 * beard, 0.018, 0.018, 0.058), (0.905, 0.044, 0.040, 0.042), (0.940, 0.063, 0.052, 0.034), (0.962, 0.066, 0.046, 0.034)]), self.hair, PLAIN, 10)

    def _features(self, beard, woman):
        """A face to be looked at rather than recognised from above."""
        up, skin, lid = self.lift, self.skin, scaled(self.skin, 0.72)
        self.tube([(0, 1.004 + up, 0.080), (0, 0.985 + up, 0.090), (0, 0.966 + up, 0.103), (0, 0.957 + up, 0.092)], [0.008, 0.0095, 0.0125, 0.007], scaled(skin, 1.05), SKIN, 8)
        self.ball((0, 0.934 + up, 0.0775), (0.017, 0.0048, 0.008), mixed(skin, linear(0x8E3B34), 0.5), SKIN, 8, 4)
        for x in (-1, 1):
            self.ball((x * 0.0095, 0.961 + up, 0.090), (0.0075, 0.006, 0.0075), skin, SKIN, 6, 4)
            self.ball((x * 0.029, 0.992 + up, 0.0725), (0.0125, 0.0072, 0.0085), linear(0xE8DFD0), PLAIN, 10, 6)
            self.ball((x * 0.028, 0.992 + up, 0.0785), (0.0054, 0.0062, 0.0040), linear(0x2B1A10), PLAIN, 8, 5)
            self.ball((x * 0.029, 0.9985 + up, 0.0735), (0.0145, 0.0042, 0.0095), lid, SKIN, 8, 4)
            self.ball((x * 0.041, 0.968 + up, 0.050), (0.021, 0.020, 0.0175), mixed(skin, linear(0xB0563F), 0.05), SKIN, 8, 5)
            thick = 0.0032 if woman else 0.0052
            self.tube([(x * 0.012, 1.009 + up, 0.0835), (x * 0.030, 1.0145 + up, 0.0800), (x * 0.047, 1.007 + up, 0.0675)], [(thick, 0.004), (thick * 1.1, 0.004), (thick * 0.5, 0.003)], scaled(self.hair, 0.9), PLAIN, 6, side=(0, 1, 0))
            if beard:
                self.tube([(0, 0.9475 + up, 0.0905), (x * 0.020, 0.942 + up, 0.0850), (x * 0.040, 0.925 + up, 0.066)], [(0.0068, 0.006), (0.0068, 0.006), (0.003, 0.003)], self.hair, PLAIN, 6, side=(0, 1, 0))

    def coif(self, color=RING_MAIL, cape=True):
        """Mail hood that leaves the face open."""
        self.trunk_loft([(0.905, 0.082, 0.078, -0.010), (0.945, 0.086, 0.074, -0.022), (0.99, 0.088, 0.080, -0.020), (1.045, 0.083, 0.090, -0.009), (1.085, 0.057, 0.067, -0.008), (1.100, 0.014, 0.016, -0.006)], color, MAIL, 12)
        self.trunk_loft([(0.888, 0.066, 0.062, 0.012), (0.93, 0.056, 0.05, 0.034)], color, MAIL, 10)
        if cape:
            self.trunk_loft([(0.822, 0.172, 0.114), (0.862, 0.148, 0.106), (0.905, 0.080, 0.078)], color, MAIL, 14, caps=(False, False))

    def aventail(self, color=RING_MAIL):
        self.trunk_loft([(0.856, 0.142, 0.108, -0.006), (0.905, 0.102, 0.090, -0.012), (0.98, 0.090, 0.082, -0.016), (1.02, 0.088, 0.086, -0.012)], color, MAIL, 12, caps=(False, False))

    def kettle_hat(self, color=STEEL, brim=0.152, band=None):
        self.trunk_loft([(1.030, brim, brim * 1.02, -0.002), (1.040, brim, brim * 1.02, -0.002), (1.060, 0.098, 0.104, -0.004), (1.105, 0.084, 0.092, -0.004), (1.140, 0.050, 0.056, -0.004), (1.152, 0.012, 0.012, -0.004)], color, METAL, 14)
        if band:
            self.trunk_loft([(1.057, 0.106, 0.112, -0.004), (1.082, 0.098, 0.105, -0.004)], band, CLOTH, 14)

    def cap(self, color, surface=CLOTH, tall=0.05, brim=None):
        self.trunk_loft([(1.015, 0.088, 0.094, -0.006), (1.050, 0.086, 0.093, -0.006), (1.085 + tall * 0.5, 0.062, 0.068, -0.010), (1.095 + tall, 0.016, 0.018, -0.014)], color, surface, 11)
        if brim:
            self.trunk_loft([(1.008, 0.097, 0.103, -0.006), (1.034, 0.099, 0.105, -0.006)], brim, surface, 11)

    def nasal_helm(self, color=STEEL, tall=0.0, spike=0.0, trim=BRASS):
        self.trunk_loft([(1.012, 0.091, 0.097, -0.004), (1.060, 0.087, 0.094, -0.004), (1.115 + tall * 0.6, 0.056, 0.062, -0.005), (1.165 + tall, 0.011, 0.012, -0.006)], color, METAL, 12)
        self.trunk_loft([(1.006, 0.096, 0.102, -0.004), (1.032, 0.095, 0.101, -0.004)], trim, METAL, 12)
        self.box((0, 0.988 + self.lift, 0.098), (0.022, 0.066, 0.014), color, METAL)
        if spike:
            self.trunk_loft([(1.16 + tall, 0.014, 0.014, -0.006), (1.17 + tall + spike, 0.004, 0.004, -0.006)], trim, METAL, 6)

    def great_helm(self, color=STEEL, trim=BRASS):
        self.trunk_loft([(0.898, 0.092, 0.094, 0.006), (0.96, 0.100, 0.108, 0.006), (1.04, 0.098, 0.106, 0.0), (1.105, 0.086, 0.092, -0.002), (1.122, 0.070, 0.076, -0.002)], color, METAL, 14)
        up = self.lift
        self.box((0, 1.004 + up, 0.107), (0.122, 0.014, 0.018), SOOT, PLAIN)
        self.box((0, 0.985 + up, 0.110), (0.024, 0.165, 0.018), trim, METAL)
        self.box((0, 1.024 + up, 0.104), (0.150, 0.018, 0.020), trim, METAL)
        for x in (-0.052, -0.034, 0.034, 0.052):
            self.box((x, 0.945 + up, 0.108 - abs(x) * 0.30), (0.008, 0.026, 0.010), SOOT, PLAIN)

    def crown(self, y=1.10, r=0.086):
        self.trunk_loft([(y - 0.022, r, r * 1.06), (y + 0.012, r * 1.04, r * 1.1)], BRASS, METAL, 12, caps=(False, False))
        for i in range(8):
            a = math.pi * 2 * (i + 0.5) / 8
            self.box((math.cos(a) * r * 1.02, y + 0.026 + self.lift, math.sin(a) * r * 1.08), (0.022, 0.042, 0.022), BRASS, METAL, taper=0.3)

    def turban(self, color=CREAM, size=1.0, cone=None, tail=True, surface=CLOTH, wraps=5):
        """Wound cloth around a cap or the foot of a helmet."""
        s = size
        lean = self.random.uniform(-0.3, 0.3)

        def wind(angle, t):
            return 1 + 0.045 * math.sin(angle * 2 + t * wraps * 2.2 + lean)

        self.trunk_loft([(1.012, 0.090 * s, 0.096 * s, -0.006), (1.026, 0.108 * s, 0.113 * s, -0.008), (1.052, 0.121 * s, 0.125 * s, -0.010), (1.082, 0.119 * s, 0.123 * s, -0.012), (1.108, 0.098 * s, 0.102 * s, -0.012), (1.124, 0.058 * s, 0.062 * s, -0.012)], color, surface, 13, fold=wind)
        self.tube([(-0.105 * s, 1.030 + self.lift, 0.052), (0, 1.075 + self.lift, 0.124 * s), (0.105 * s, 1.105 + self.lift, 0.040)], [(0.016, 0.012)] * 3, scaled(color, 0.9) if min(color) < 0.999 else color, surface, 5, side=(0, 1, 0))
        if cone:
            tint, kind, height = cone
            self.trunk_loft([(1.10, 0.066, 0.070, -0.012), (1.125 + height * 0.5, 0.044, 0.047, -0.014), (1.13 + height, 0.008, 0.008, -0.016)], tint, kind, 9)
        if tail:
            self.sheet(lambda u, v: (-0.028 + 0.056 * u, 1.03 - 0.19 * v + self.lift, -0.105 - 0.02 * math.sin(v * 3)), 1, 3, color, surface)

    def headcloth(self, color=CREAM, band=DARK_HIDE, long=0.0):
        """Draped cloth held by a cord."""
        self.trunk_loft([(0.835 - long, 0.128, 0.086, -0.048), (0.90, 0.110, 0.078, -0.036), (0.97, 0.095, 0.080, -0.024), (1.045, 0.089, 0.096, -0.008), (1.090, 0.062, 0.070, -0.008), (1.108, 0.014, 0.016, -0.008)], color, _weave(color), 13)
        if band:
            self.trunk_loft([(1.040, 0.097, 0.103, -0.008), (1.062, 0.094, 0.100, -0.008)], band, PLAIN, 12)

    def hood(self, color, surface=CLOTH, peak=0.05, cape=True):
        self.trunk_loft([(0.915, 0.080, 0.070, -0.018), (0.96, 0.090, 0.078, -0.022), (1.005, 0.098, 0.100, 0.000), (1.04, 0.094, 0.100, -0.003), (1.085, 0.066, 0.078, -0.014), (1.12, 0.026, 0.034, -0.045), (1.115 + peak * 0.3, 0.010, 0.012, -0.075 - peak)], color, surface, 12)
        if cape:
            self.trunk_loft([(0.800, 0.182, 0.126), (0.856, 0.158, 0.112), (0.915, 0.076, 0.074)], color, surface, 14, caps=(False, False))
            self.trunk_loft([(0.885, 0.066, 0.064, 0.010), (0.925, 0.056, 0.048, 0.034)], color, surface, 10)

    def fur_hat(self, fur=linear(0x4A2F1C), top=TEAM):
        self.trunk_loft([(1.008, 0.098, 0.103, -0.006), (1.025, 0.120, 0.124, -0.006), (1.055, 0.122, 0.126, -0.006), (1.072, 0.098, 0.104, -0.006)], fur, LEATHER, 13, fold=lambda a, t: 1 + 0.05 * math.sin(a * 9 + t * 5))
        self.trunk_loft([(1.065, 0.090, 0.096, -0.006), (1.115, 0.070, 0.075, -0.008), (1.165, 0.030, 0.032, -0.012), (1.185, 0.008, 0.008, -0.014)], top, CLOTH, 11)

    def straw_hat(self, brim=0.165, color=linear(0xC9A55C)):
        self.trunk_loft([(1.032, brim, brim, -0.004), (1.044, brim, brim, -0.004), (1.062, 0.092, 0.098, -0.004), (1.115, 0.066, 0.072, -0.004), (1.128, 0.020, 0.022, -0.004)], color, TIMBER, 14)

    def plume(self, y=1.15, color=TEAM, tall=0.14):
        up = self.lift
        self.tube([(0, y + up, -0.004), (0, y + tall * 0.75 + up, -0.012), (0, y + tall + up, -0.065), (0, y + tall * 0.72 + up, -0.115)], [0.010, 0.030, 0.034, 0.008], color, CLOTH, 7)

    # -- worn over --------------------------------------------------------

    def cape(self, color=TEAM, hem=0.24, wide=0.20, back=None, trim=None):
        up = self.lift
        hem = max(hem, 0.42) if self.mounted else hem
        reach = 0.22 if self.mounted else 0.09

        def drape(u, v):
            a = (u - 0.5) * 2
            w = 0.150 + (wide - 0.150 + 0.03) * v
            y = 0.868 - 0.030 * a * a - (0.868 - hem) * v
            z = -0.092 - reach * v ** 1.3 + (0.11 - 0.05 * v) * a * a + 0.016 * v * math.cos(a * 9)
            return (-a * w, y + up, z)

        self.part = self.trunk
        lining = back or linear(0x4A3A2C)
        cut = 0.92 if trim else 1.0
        self.sheet(lambda u, v: drape(u, v * cut), 10, 6, color, _weave(color), back=lining)
        if trim:
            self.sheet(lambda u, v: drape(u, cut + (1 - cut) * v), 10, 1, trim, _weave(trim), back=lining)
        self.trunk_loft([(0.836, 0.182, 0.126, -0.006), (0.872, 0.152, 0.112, -0.006), (0.902, 0.090, 0.086, -0.004)], color, _weave(color), 14, caps=(False, False))
        self.ball((0.052, 0.868 + up, 0.108), (0.019, 0.019, 0.012), BRASS, METAL, 7, 3)

    def scales(self, color=DARK_STEEL, lace=BRASS, bulk=1.03, low=0.50, high=0.80):
        """Lamellar rows over the chest: hard, banded, and unlike mail from any distance."""
        rows = 5
        for i in range(rows):
            y0 = low + (high - low) * i / rows
            y1 = y0 + (high - low) / rows
            w = lambda y: (0.128 + 0.034 * max(0, min(1, (y - 0.56) / 0.2))) * bulk
            d = lambda y: (0.101 + 0.012 * max(0, min(1, (y - 0.56) / 0.2))) * bulk
            self.trunk_loft([(y0, w(y0) + 0.010, d(y0) + 0.010), (y0 + 0.010, w(y0) + 0.010, d(y0) + 0.010, 0, 0, lace), (y1, w(y1), d(y1))], color, METAL, 14, caps=(True, False))
        for side, x in (("L", -1), ("R", 1)):
            self.part = "Arm" + side
            for y, wide, tint in ((0.800, 0.066, lace), (0.808, 0.066, color), (0.834, 0.061, lace), (0.842, 0.061, color)):
                self.loft(self.rings([(y - 0.024, wide, wide * 1.12, 0, -0.004 * x), (y, wide * 0.94, wide * 1.06, 0, -0.010 * x), (y + 0.030, wide * 0.45, wide * 0.55, 0, -0.024 * x)] if tint == color else [(y - 0.028, wide, wide * 1.12, 0, -0.004 * x), (y - 0.018, wide, wide * 1.12, 0, -0.004 * x)]), tint, METAL, 10, at=(x * SHOULDER, 0), caps=(False, tint == color))
        self.part = self.trunk

    def quilt(self, color=LINEN, bulk=1.08):
        """Padded jack, stitched in upright rolls."""
        self.torso(color, PLAIN, bulk, fold=lambda a, t: 1 + 0.035 * abs(math.sin(a * 9)))

    def tabard(self, color=TEAM, hem=0.36, wide=0.105, back=True, surface=CLOTH):
        up = self.lift
        for face in ((1, -1) if back else (1,)):
            def hang(u, v, face=face):
                a = (u - 0.5) * 2 * face
                y = 0.862 - (0.862 - hem) * v
                bulge = 0.131 + 0.012 * math.sin(min(1, v * 2.2) * math.pi) * (1 if v < 0.45 else 0) + 0.050 * max(0, v - 0.5)
                return (a * wide * (0.82 + 0.3 * v), y + up, face * (bulge - 0.022 * a * a))
            self.part = self.trunk
            self.sheet(hang, 4, 6, color, surface)

    def strap(self, color=HIDE, flip=False):
        up, k = self.lift, -1 if flip else 1
        for z in (1, -1):
            self.tube([(-0.145 * k, 0.855 + up, 0.045 * z), (-0.03 * k, 0.755 + up, 0.114 * z), (0.115 * k, 0.615 + up, 0.080 * z)], [(0.007, 0.018)] * 3, color, LEATHER, 5, side=(0, 0, 1))

    def quiver(self, color=HIDE, at="back", fletch=CREAM):
        up = self.lift
        if at == "back":
            a, b = Vector((0.06, 0.60 + up, -0.135)), Vector((-0.095, 0.875 + up, -0.150))
        else:
            a, b = Vector((0.165, 0.40 + up, -0.055)), Vector((0.155, 0.620 + up, 0.045))
        self.part = self.trunk
        self.tube([a, b], [(0.034, 0.030), (0.046, 0.038)], color, LEATHER, 8)
        self.tube([a.lerp(b, 0.86), a.lerp(b, 0.96)], [(0.050, 0.042)] * 2, TEAM, CLOTH, 8)
        way = (b - a).normalized()
        for i in range(5):
            o = Vector(((i % 3 - 1) * 0.022, (i % 2) * 0.012, (i // 3) * 0.024 - 0.010))
            self.tube([b + o - way * 0.02, b + o + way * (0.075 + 0.012 * (i % 2))], [0.004, 0.014], fletch, PLAIN, 4)

    def satchel(self, color=HIDE):
        self.box((0.150, 0.50 + self.lift, 0.01), (0.048, 0.095, 0.115), color, LEATHER, taper=0.9)

    # -- held -------------------------------------------------------------

    def hand(self, side):
        self.part = "Weapon" + side
        return Vector((SHOULDER if side == "R" else -SHOULDER, PALM + self.lift, 0))

    def spear(self, low=-0.46, high=1.12, head=0.15, pennon=None, thick=0.0125, wood=ASH, wings=False):
        o = self.hand("R")
        self.tube([o + Vector((0, low, 0)), o + Vector((0, high, 0))], [thick, thick * 0.85], wood, TIMBER, 6)
        self.loft([(o.y + high - 0.012, 0.015, 0.015), (o.y + high + 0.020, 0.013, 0.013), (o.y + high + head * 0.42, 0.036, 0.011), (o.y + high + head, 0.002, 0.002)], STEEL, METAL, 6, at=(o.x, o.z))
        if wings:
            self.box(o + Vector((0, high + 0.004, 0)), (0.085, 0.014, 0.014), STEEL, METAL)
        if pennon:
            top = o.y + high - 0.03
            self.sheet(lambda u, v: (o.x + 0.010 * math.sin(u * 5), top - 0.16 * v * (1 - 0.55 * u) - 0.045 * u, -0.012 - 0.30 * u), 5, 3, pennon, CLOTH)

    def sword(self, long=0.50, color=STEEL, curved=False):
        o = self.hand("R")
        self.tube([o + Vector((0, -0.050, 0)), o + Vector((0, 0.055, 0))], 0.013, DARK_HIDE, LEATHER, 6)
        self.ball(o + Vector((0, -0.064, 0)), 0.021, BRASS, METAL, 7, 4)
        self.box(o + Vector((0, 0.058, 0)), (0.022, 0.018, 0.130), BRASS, METAL)
        if curved:
            path = [o + Vector((0, 0.06 + long * t, 0.10 * t * t * (1 if t else 0) - 0.03 * t)) for t in (0, 0.3, 0.6, 0.85, 1.0)]
            self.tube(path, [(0.005, 0.021), (0.005, 0.022), (0.006, 0.027), (0.005, 0.022), (0.001, 0.002)], color, METAL, 4)
        else:
            self.tube([o + Vector((0, 0.06, 0)), o + Vector((0, long * 0.85, 0)), o + Vector((0, long + 0.05, 0))], [(0.006, 0.027), (0.005, 0.021), (0.001, 0.003)], color, METAL, 4)

    def mace(self, flanged=True, long=0.36):
        o = self.hand("R")
        self.tube([o + Vector((0, -0.09, 0)), o + Vector((0, long, 0))], 0.013, ASH, TIMBER, 6)
        if flanged:
            self.ball(o + Vector((0, long, 0)), (0.045, 0.058, 0.045), STEEL, METAL, 12, 4, fold=lambda a, t: 1 + 0.25 * math.cos(a * 6))
        else:
            self.ball(o + Vector((0, long, 0)), 0.046, DARK_STEEL, METAL, 8, 5)

    def axe(self, long=0.48, beard=0.11):
        o = self.hand("R")
        self.tube([o + Vector((0, -0.14, 0)), o + Vector((0, long, 0))], 0.013, ASH, TIMBER, 6)
        y, x = o.y + long - 0.05, o.x
        blade = [(0.0, -0.030), (beard, -0.075), (beard + 0.022, 0.0), (beard, 0.075), (0.0, 0.030)]
        self.slab(blade, 0.012, lambda a, b, d: (x + d, y + b, -a), STEEL, METAL)

    def staff(self, long=0.72, top="cross"):
        o = self.hand("R")
        self.tube([o + Vector((0, -0.48, 0)), o + Vector((0, long, 0))], [0.014, 0.012], DARK_HIDE, TIMBER, 6)
        t = o + Vector((0, long, 0))
        if top == "cross":
            self.box(t + Vector((0, 0.075, 0)), (0.026, 0.21, 0.022), BRASS, METAL)
            self.box(t + Vector((0, 0.105, 0)), (0.135, 0.026, 0.022), BRASS, METAL)
        elif top == "crescent":
            self.ball(t + Vector((0, 0.015, 0)), 0.026, BRASS, METAL, 8, 4)
            self.tube([t + Vector((math.sin(a) * 0.056, 0.095 - math.cos(a) * 0.056, 0)) for a in (-2.5, -1.7, -0.8, 0, 0.8, 1.7, 2.5)], [0.002, 0.009, 0.014, 0.016, 0.014, 0.009, 0.002], BRASS, METAL, 5, side=(0, 0, 1))
        elif top == "crook":
            self.tube([t + Vector((0, 0, -0.0)), t + Vector((0, 0.07, 0.01)), t + Vector((0, 0.10, 0.05)), t + Vector((0, 0.07, 0.09)), t + Vector((0, 0.03, 0.085))], 0.012, DARK_HIDE, TIMBER, 6)

    def standard(self, faction, tall=1.25):
        """Pole with a hanging banner: the company's mark, carried upright."""
        o = self.hand("R")
        self.tube([o + Vector((0, -0.46, 0)), o + Vector((0, tall, 0))], [0.016, 0.014], ASH, TIMBER, 6)
        top = o.y + tall
        self.tube([(o.x - 0.24, top - 0.045, 0.02), (o.x + 0.24, top - 0.045, 0.02)], 0.011, ASH, TIMBER, 5, side=(0, 0, 1))
        tails = 3 if faction == "crusader" else 1

        def cloth(u, v, side=1):
            a = (u - 0.5) * 2 * side
            notch = 0.10 * abs(math.sin(u * math.pi * tails)) if tails > 1 else -0.12 * (1 - abs(a)) + 0.12
            y = top - 0.055 - (0.50 - notch * v) * v
            return (o.x + a * 0.215, y, 0.036 + 0.018 * math.sin(v * 4 + a) * v)

        def patch(left, right, high, low):
            for side in (1, -1):
                lifted = lambda u, v, side=side: Vector(cloth(left + (right - left) * u, high + (low - high) * v, side)) + Vector((0, 0, 0.006 * side - (0.003 if side < 0 else 0)))
                self.sheet(lifted, 4, 4, CREAM, PLAIN, gap=0.002)

        self.sheet(cloth, 12, 8, TEAM, CLOTH)
        if faction == "crusader":
            patch(0.42, 0.58, 0.10, 0.80)
            patch(0.18, 0.82, 0.30, 0.50)
        else:
            patch(0.0, 1.0, 0.04, 0.13)
            for side in (1, -1):
                rim = []
                for k in (0.62, 0.34):
                    rim += [Vector(cloth(0.5 + k * 0.5 * math.cos(t), 0.50 + k * 0.42 * math.sin(t), side)) + Vector((0, 0, 0.006 if side > 0 else -0.009)) for t in (math.pi * i / 9 for i in range(18))]
                self.add(rim, [(i, 18 + i, 18 + (i + 1) % 18, (i + 1) % 18) for i in range(18)], CREAM, PLAIN)
        if faction == "crusader":
            self.box((o.x, top + 0.055, 0), (0.022, 0.15, 0.02), BRASS, METAL)
            self.box((o.x, top + 0.075, 0), (0.092, 0.022, 0.02), BRASS, METAL)
        else:
            self.ball((o.x, top + 0.02, 0), 0.030, BRASS, METAL, 8, 4)
            self.loft([(top + 0.04, 0.020, 0.008), (top + 0.08, 0.030, 0.008), (top + 0.16, 0.002, 0.002)], BRASS, METAL, 6, at=(o.x, 0))

    def shield(self, kind="kite", size=1.0, rim=DARK_STEEL):
        o = self.hand("L")
        shapes = {
            "kite": [(math.sin(a) * 0.150, 0.150 + math.cos(a) * 0.115) for a in (math.radians(d) for d in range(-90, 91, 20))],
            "round": [(math.sin(a) * 0.185, 0.03 + math.cos(a) * 0.185) for a in (math.radians(d) for d in range(0, 360, 24))],
            "tall": [(math.sin(a) * 0.140, 0.225 + math.cos(a) * 0.115) for a in (math.radians(d) for d in range(-90, 91, 22))],
            "heater": [(-0.150, 0.205), (-0.05, 0.215), (0.05, 0.215), (0.150, 0.205)],
        }
        outline = shapes[kind]
        if kind == "kite":
            outline = outline + [(0.128, 0.0), (0.082, -0.135), (0.0, -0.285), (-0.082, -0.135), (-0.128, 0.0)]
        elif kind == "tall":
            outline = outline + [(0.142, -0.02), (0.112, -0.235), (0.060, -0.262), (-0.060, -0.262), (-0.112, -0.235), (-0.142, -0.02)]
        elif kind == "heater":
            outline = outline + [(0.148, 0.05), (0.108, -0.07), (0.0, -0.19), (-0.108, -0.07), (-0.148, 0.05)]
        # Seen from outside, at -x, forward runs to the left.
        outline = [(a * size, b * size) for a, b in outline][::-1]
        bend = 0.35 if kind in ("kite", "heater", "tall") else 0.0

        def at(a, b, d):
            return (o.x - 0.062 - d + bend * a * a / max(size, 0.1), o.y + b, a)

        self.slab([(a, b) for a, b in outline], 0.016, at, TEAM, CLOTH, rim=rim, dome=0.030 if kind == "round" else 0.012, back=HIDE)
        if kind == "round":
            c = Vector(at(0, 0.03 * size, 0.045))
            self.tube([c + Vector((0.008, 0, 0)), c + Vector((-0.016, 0, 0)), c + Vector((-0.036, 0, 0))], [0.048, 0.040, 0.006], BRASS, METAL, 9, side=(0, 0, 1))
        self.tube([o + Vector((-0.055, 0.0, -0.05)), o + Vector((0.0, 0, 0)), o + Vector((-0.055, 0.0, 0.05))], 0.010, HIDE, LEATHER, 5, side=(0, 1, 0))

    def pavise(self):
        """Tall shield slung on the back: a crossbowman's cover while he spans."""
        up = self.lift
        self.part = self.trunk
        outline = [(-0.155, 0.40), (0.155, 0.40), (0.165, 0.80), (0.10, 0.915), (-0.10, 0.915), (-0.165, 0.80)]
        place = lambda a, b, d: (-a, b + up, -0.150 - d + 0.6 * a * a)
        self.slab(outline, 0.018, place, TEAM, CLOTH, rim=DARK_HIDE, dome=0.010, back=HIDE)
        self.box((0, 0.66 + up, -0.172), (0.034, 0.46, 0.022), CREAM, PLAIN)
        self.box((0, 0.735 + up, -0.170), (0.25, 0.034, 0.018), CREAM, PLAIN)

    def bow(self, tall=0.36, recurve=False):
        o = self.hand("L")
        string = -0.0725
        points = []
        for i in range(-6, 7):
            t = i / 6
            if recurve:
                z = 0.030 - 0.150 * abs(t) ** 1.5 + 0.075 * max(0, abs(t) - 0.72) / 0.28
            else:
                z = 0.018 - 0.0905 * t * t
            points.append(o + Vector((0, t * tall, z)))
        radii = [0.0055 + 0.0075 * (1 - (abs(i) / 6) ** 2) for i in range(-6, 7)]
        self.tube(points, [(r, r * 1.25) for r in radii], linear(0x7B4A24) if recurve else ASH, TIMBER, 6)
        self.tube([o + Vector((0, -0.045, 0.020)), o + Vector((0, 0.045, 0.020))], 0.0165, HIDE, LEATHER, 6)
        end = tall * (0.93 if recurve else 1.0)
        for name, sign in (("StringTop", 1), ("StringBottom", -1)):
            self.joint(name, o + Vector((0, sign * end, string)))
            self.part = name
            self.tube([o + Vector((0, 0, string)), o + Vector((0, sign * end, string))], 0.0022, CREAM, CLOTH, 3)

    def crossbow(self):
        o = self.hand("L")
        self.tube([o + Vector((0, 0.022, -0.17)), o + Vector((0, 0.022, 0.02)), o + Vector((0, 0.026, 0.33))], [(0.022, 0.034), (0.020, 0.028), (0.018, 0.022)], linear(0x6D4526), TIMBER, 6, power=4)
        arms = [o + Vector((x, 0.034, 0.300 - 0.95 * x * x)) for x in (-0.285, -0.19, -0.09, 0, 0.09, 0.19, 0.285)]
        self.tube(arms, [(0.010, 0.007), (0.012, 0.012), (0.015, 0.016), (0.017, 0.019), (0.015, 0.016), (0.012, 0.012), (0.010, 0.007)], DARK_STEEL, METAL, 6, side=(0, 1, 0))
        for x in (-1, 1):
            self.tube([o + Vector((x * 0.283, 0.036, 0.225)), o + Vector((0, 0.044, 0.045))], 0.0028, CREAM, PLAIN, 3)
        self.tube([o + Vector((-0.045, 0.026, 0.335)), o + Vector((-0.048, 0.026, 0.395)), o + Vector((0.048, 0.026, 0.395)), o + Vector((0.045, 0.026, 0.335))], 0.007, DARK_STEEL, METAL, 5, side=(0, 1, 0))
        self.tube([o + Vector((0, 0.050, 0.05)), o + Vector((0, 0.050, 0.35))], [0.007, 0.004], CREAM, TIMBER, 4)

    def firepot(self, side="R", size=1.0):
        o = self.hand(side)
        self.loft([(o.y - 0.045 * size, 0.022 * size, 0.022 * size), (o.y - 0.010, 0.052 * size, 0.052 * size), (o.y + 0.030, 0.050 * size, 0.050 * size), (o.y + 0.062, 0.022 * size, 0.022 * size), (o.y + 0.078, 0.027 * size, 0.027 * size)], linear(0x9A4B2C), STONE, 10, at=(o.x, 0.012))
        self.loft([(o.y + 0.070, 0.016, 0.016), (o.y + 0.110, 0.022, 0.022), (o.y + 0.150, 0.003, 0.003)], linear(0xF2A33A), PLAIN, 6, at=(o.x, 0.012))

    def finish(self):
        self.shade(alone=("WeaponL", "WeaponR", "StringTop", "StringBottom"))
        return self
