"""Who is who. Each entry is a kind, its number of variants and how it moves."""

import math

from sculpt import CLOTH, LEATHER, MAIL, METAL, STONE, TEAM, linear, mixed, scaled

from . import mounts
from .body import ASH, BRASS, CREAM, DARK_HIDE, DARK_STEEL, DYED, HIDE, LINEN, PLAIN, RING_MAIL, STEEL, Person

FOOT, HORSE, SETTLER = 0.93, 0.90, 0.86
WOOLS = [linear(c) for c in (0x8A7352, 0x6E5B45, 0xA08A63, 0x7C6A5A, 0x5F5A4C)]
HOSE = [linear(c) for c in (0x6A5A46, 0x4E4438, 0x7F6C4C, 0x57483A)]
DYES = [linear(c) for c in (0x7D3B2A, 0x3F5C63, 0x8C7434, 0x5D6B3C, 0x6A4A5E, 0xA77B45)]
FELT = linear(0xB88A45)
OCHRE = linear(0xC58B3A)


def _of(options, n):
    return options[n % len(options)]


def levy_crusader(n):
    m = Person(f"levy_crusader_{n}", 0.90, n)
    m.legs(_of(HOSE, n), HIDE, wraps=LINEN)
    m.skirt(0.31, DYED, trim=LINEN, flare=0.172)
    m.torso(DYED)
    m.belt(HIDE, buckle=None)
    m.arms(_of(WOOLS, n), PLAIN, bare=n % 2 == 1)
    m.face(beard=(0.7, 0, 1.0, 0.5)[n - 1])
    [lambda: m.hood(TEAM), lambda: m.straw_hat(), lambda: m.cap(LINEN, brim=TEAM), lambda: m.kettle_hat(DARK_STEEL, 0.135)][n - 1]()
    if n == 4:
        m.quilt(LINEN, 1.15)
    m.spear(high=0.98, head=0.12, wood=ASH)
    m.shield("round", 0.86, rim=DARK_HIDE)
    return m


def levy_ayyubid(n):
    m = Person(f"levy_ayyubid_{n}", 0.90, n)
    m.legs(LINEN, HIDE)
    m.skirt(0.20, _of((CREAM, LINEN, _of(WOOLS, 2), CREAM), n), PLAIN, trim=TEAM, flare=0.170, folds=8)
    m.torso(DYED)
    m.sash(TEAM)
    m.arms(LINEN, PLAIN, bare=n % 2 == 0)
    m.face(beard=(0.4, 0.9, 0.0, 0.7)[n - 1])
    [lambda: m.headcloth(CREAM, DARK_HIDE), lambda: m.turban(CREAM, 0.92), lambda: m.cap(TEAM, tall=0.02), lambda: m.headcloth(TEAM, CREAM)][n - 1]()
    m.spear(high=0.98, head=0.12)
    m.shield("round", 0.84, rim=HIDE)
    return m


def sergeant(n):
    m = Person(f"sergeant_crusader_{n}", FOOT, n)
    m.legs(RING_MAIL, DARK_HIDE, MAIL, tall=0.09)
    m.skirt(0.265, DYED, trim=CREAM, flare=0.178, folds=5, split=True)
    m.torso(DYED, bulk=1.05)
    m.belt(DARK_HIDE)
    m.arms(RING_MAIL, MAIL, bulk=1.08, glove=HIDE)
    m.face(beard=(0.5, 0.8, 0.0, 0.6)[n - 1], hair=False)
    m.coif()
    [lambda: m.kettle_hat(), lambda: m.nasal_helm(trim=STEEL), lambda: m.kettle_hat(band=TEAM), lambda: m.kettle_hat(DARK_STEEL, 0.160)][n - 1]()
    [m.sword, m.mace, m.axe, m.sword][n - 1]()
    m.shield("kite", 1.10)
    return m


def crossbowman(n):
    m = Person(f"crossbowman_crusader_{n}", FOOT, n)
    m.legs(_of(HOSE, n), DARK_HIDE)
    m.skirt(0.335, LINEN, PLAIN, trim=scaled(LINEN, 0.7), flare=0.172, folds=11, depth=0.035)
    m.quilt(_of((LINEN, scaled(LINEN, 0.86), CREAM, LINEN), n))
    m.tabard(TEAM, hem=0.45, wide=0.112)
    m.belt(DARK_HIDE, bulk=1.06, buckle=None)
    m.arms(LINEN, PLAIN, bulk=1.1)
    m.face(beard=(0, 0.6, 0.9, 0.4)[n - 1])
    [lambda: m.kettle_hat(brim=0.138), lambda: (m.hood(TEAM)), lambda: m.nasal_helm(DARK_STEEL, trim=DARK_STEEL), lambda: m.kettle_hat(DARK_STEEL, 0.142, TEAM)][n - 1]()
    if n in (1, 3):
        m.pavise()
    m.quiver(HIDE, at="hip")
    m.crossbow()
    return m


def spear_guard(n):
    m = Person(f"spear_guard_ayyubid_{n}", FOOT, n)
    m.legs(LINEN, HIDE, tall=0.17)
    m.skirt(0.245, DYED, trim=OCHRE, flare=0.182, folds=6)
    m.torso(DYED, bulk=1.02)
    if n != 3:
        m.scales(_of((DARK_STEEL, linear(0x8C6A3A), DARK_STEEL, STEEL), n - 1), lace=BRASS)
    else:
        m.strap(HIDE)
    m.sash(CREAM, bulk=1.05)
    m.arms(DYED, cuff=OCHRE, bulk=1.05)
    m.face(beard=(1.0, 0.7, 0.9, 0.6)[n - 1])
    [lambda: (m.turban(CREAM, 0.98, cone=(STEEL, METAL, 0.13))), lambda: (m.aventail(), m.nasal_helm(tall=0.045, spike=0.05)), lambda: m.turban(TEAM, 1.05), lambda: (m.turban(CREAM, 1.02, cone=(TEAM, CLOTH, 0.06)))][n - 1]()
    m.spear(low=-0.46, high=1.26, head=0.19)
    m.shield("tall", 1.05, rim=OCHRE)
    return m


def archer(n):
    m = Person(f"archer_ayyubid_{n}", FOOT, n)
    m.legs(CREAM, HIDE, tall=0.18)
    m.skirt(0.325, DYED, trim=CREAM, flare=0.168)
    m.torso(DYED)
    m.sash(_of((OCHRE, CREAM, linear(0x7D3B2A), CREAM), n))
    m.arms(CREAM if n % 2 else DYED, PLAIN if n % 2 else CLOTH, cuff=OCHRE)
    m.face(beard=(0.6, 0, 1.0, 0.3)[n - 1])
    [lambda: m.turban(CREAM, 1.10), lambda: m.turban(TEAM, 1.05, cone=(CREAM, CLOTH, 0.05)), lambda: m.turban(CREAM, 1.0, cone=(TEAM, CLOTH, 0.08)), lambda: m.headcloth(CREAM, OCHRE)][n - 1]()
    m.quiver(_of((HIDE, linear(0x8C3A2A), DARK_HIDE, HIDE), n))
    m.bow(0.385, recurve=True)
    return m


def naffatun(n):
    m = Person(f"naffatun_ayyubid_{n}", FOOT, n)
    m.legs(FELT, DARK_HIDE, PLAIN, tall=0.20)
    m.skirt(0.23, FELT, PLAIN, trim=DARK_HIDE, flare=0.186, folds=4, depth=0.04)
    m.torso(FELT, PLAIN, bulk=1.14)
    m.tabard(TEAM, hem=0.34, wide=0.10)
    m.belt(DARK_HIDE, bulk=1.14, wide=0.05)
    m.arms(FELT, PLAIN, bulk=1.22, glove=DARK_HIDE)
    m.face(beard=0.5, hair=False)
    if n == 2:
        m.aventail(DARK_HIDE)
        m.nasal_helm(DARK_STEEL, tall=0.02)
    else:
        m.hood(FELT, PLAIN, peak=0.02)
        m.trunk_loft([(0.915, 0.066, 0.054, 0.034), (0.965, 0.074, 0.056, 0.038)], DARK_HIDE, LEATHER, 10)
    if n == 3:
        m.turban(DARK_HIDE, 0.98, surface=PLAIN, tail=False)
    for x, z in ((-0.150, 0.045), (0.150, 0.045), (0.158, -0.075)):
        m.ball((x, 0.525, z), (0.044, 0.050, 0.044), linear(0x9A4B2C), STONE, 8, 4)
        m.tube([(x, 0.565, z), (x, 0.605, z * 0.9)], 0.016, linear(0xD9B26A), PLAIN, 5)
    m.firepot(size=1.15)
    return m


def _knight_dress(m, trim, mail=True):
    m.legs(RING_MAIL, DARK_HIDE, MAIL)
    m.trunk_loft([(0.47, 0.205, 0.165, -0.01), (0.55, 0.165, 0.130), (0.61, 0.125, 0.097)], DYED, CLOTH, 14)
    m.torso(DYED, bulk=1.06)
    m.belt(DARK_HIDE, bulk=1.05)
    m.arms(RING_MAIL, MAIL, bulk=1.12, glove=trim)


def knight(n):
    m = Person(f"knight_crusader_{n}", HORSE, n, mounted=True)
    mounts.horse(m, _of(("bay", "grey", "chestnut", "black"), n), armour=TEAM, trim=CREAM)
    _knight_dress(m, RING_MAIL)
    if n == 2:
        m.face(beard=0.5, hair=False)
        m.coif()
        m.nasal_helm(trim=BRASS)
    else:
        m.coif()
        m.great_helm(trim=BRASS if n == 3 else DARK_STEEL)
    if n == 3:
        m.plume(1.10)
    m.spear(low=-0.62, high=1.56, head=0.16, pennon=TEAM, thick=0.017)
    m.shield("heater" if n == 4 else "kite", 1.05)
    return m


def turcopole(n):
    m = Person(f"turcopole_crusader_{n}", HORSE, n, mounted=True)
    mounts.horse(m, _of(("dun", "chestnut", "bay", "grey"), n), blanket=TEAM, trim=CREAM)
    m.legs(_of(HOSE, n), HIDE)
    m.trunk_loft([(0.47, 0.200, 0.160, -0.01), (0.55, 0.162, 0.128), (0.61, 0.124, 0.096)], LINEN, PLAIN, 14, fold=lambda a, t: 1 + 0.03 * abs(math.sin(a * 9)))
    m.quilt(LINEN, 1.04)
    m.tabard(TEAM, hem=0.50, wide=0.11)
    m.belt(DARK_HIDE, bulk=1.04, buckle=None)
    m.arms(LINEN, PLAIN, cuff=TEAM)
    m.face(beard=(0.8, 0.4, 1.0, 0)[n - 1])
    [lambda: m.kettle_hat(brim=0.125, band=TEAM), lambda: m.nasal_helm(trim=DARK_STEEL), lambda: m.cap(TEAM, tall=0.03, brim=CREAM), lambda: m.kettle_hat(DARK_STEEL, 0.13)][n - 1]()
    m.quiver(HIDE)
    m.bow(0.335)
    return m


def turkmen(n):
    m = Person(f"turkmen_ayyubid_{n}", HORSE, n, mounted=True)
    mounts.horse(m, _of(("dun", "bay", "white", "chestnut"), n), blanket=_of((linear(0x7D3B2A), linear(0x33565E), linear(0x8C7434), linear(0x7D3B2A)), n), trim=CREAM)
    m.legs(CREAM, linear(0x7A2E22) if n % 2 else HIDE)
    m.trunk_loft([(0.46, 0.210, 0.168, -0.01), (0.55, 0.165, 0.130), (0.61, 0.124, 0.096)], DYED, CLOTH, 14)
    m.torso(DYED)
    m.trunk_loft([(0.815, 0.176, 0.116), (0.858, 0.150, 0.106), (0.898, 0.076, 0.074)], linear(0x4A2F1C), LEATHER, 14, fold=lambda a, t: 1 + 0.05 * math.sin(a * 11))
    m.sash(OCHRE)
    m.arms(DYED, cuff=CREAM)
    m.face(beard=(0.3, 0.6, 0.0, 0.9)[n - 1])
    [m.fur_hat, lambda: m.fur_hat(linear(0x7A6A58)), lambda: m.fur_hat(linear(0x2A1C14), CREAM), lambda: m.turban(CREAM, 0.95, cone=(TEAM, CLOTH, 0.08))][n - 1]()
    m.quiver(linear(0x8C3A2A))
    m.bow(0.335, recurve=True)
    return m


def mamluk(n):
    m = Person(f"mamluk_ayyubid_{n}", HORSE, n, mounted=True)
    mounts.horse(m, _of(("black", "bay", "grey", "chestnut"), n), housing=True, trim=OCHRE)
    m.legs(CREAM, DARK_HIDE)
    m.trunk_loft([(0.47, 0.205, 0.165, -0.01), (0.55, 0.165, 0.130), (0.61, 0.125, 0.097)], DYED, CLOTH, 14)
    m.torso(DYED, bulk=1.04)
    m.scales(STEEL if n % 2 else linear(0x9C7A40), lace=BRASS, bulk=1.06)
    m.sash(CREAM, bulk=1.08, tail=False)
    m.arms(DYED, cuff=OCHRE, bulk=1.1, lower=STEEL, lower_surface=METAL)
    m.face(beard=(0.9, 0.6, 1.0, 0.5)[n - 1], hair=False)
    m.aventail()
    m.nasal_helm(tall=0.055, spike=0.035)
    if n != 2:
        m.plume(1.235, TEAM if n != 4 else CREAM, 0.13)
    [lambda: m.sword(0.56, curved=True), lambda: m.mace(long=0.42), lambda: m.sword(0.56, curved=True), lambda: m.axe(0.46)][n - 1]()
    m.shield("round", 1.0, rim=BRASS)
    return m


def chaplain(n):
    m = Person(f"chaplain_crusader_{n}", 0.90, n)
    habit = _of((linear(0x3A3029), CREAM, linear(0x6B5138)), n)
    m.legs(HIDE, HIDE)
    m.skirt(0.045, habit, PLAIN, flare=0.170, folds=8, depth=0.09)
    m.torso(habit, PLAIN, 1.04)
    m.tabard(TEAM, hem=0.14, wide=0.070)
    m.arms(habit, PLAIN, bulk=1.2)
    m.face(beard=(0, 1.0, 0.6)[n - 1])
    if n != 1:
        m.hood(habit, PLAIN)
    m.staff(0.74, "cross")
    return m


def imam(n):
    m = Person(f"imam_ayyubid_{n}", 0.90, n)
    robe = _of((CREAM, linear(0xC9B48A), linear(0x43545A)), n)
    m.legs(LINEN, HIDE)
    m.skirt(0.045, robe, PLAIN, flare=0.172, folds=9, depth=0.08)
    m.torso(robe, PLAIN, 1.04)
    m.tabard(TEAM, hem=0.12, wide=0.066, back=True)
    m.arms(robe, PLAIN, bulk=1.25)
    m.face(beard=1.35)
    m.turban(CREAM if n != 3 else TEAM, 1.24)
    m.staff(0.74, "crescent")
    return m


def commander(faction, n):
    m = Person(f"commander_{faction}_{n}", 0.99, n, mounted=True)
    if faction == "crusader":
        mounts.horse(m, "white", armour=TEAM, trim=BRASS)
        _knight_dress(m, BRASS)
        m.coif()
        m.great_helm(trim=BRASS)
        m.crown()
        m.cape(CREAM, trim=TEAM, wide=0.27)
        m.sword(0.62)
        m.shield("kite", 1.12, rim=BRASS)
    else:
        mounts.horse(m, "white", armour=TEAM, trim=BRASS)
        m.legs(CREAM, linear(0x7A2E22))
        m.trunk_loft([(0.47, 0.210, 0.170, -0.01), (0.55, 0.165, 0.130), (0.61, 0.125, 0.097)], DYED, CLOTH, 14)
        m.torso(DYED, bulk=1.05)
        m.scales(BRASS, lace=STEEL, bulk=1.07)
        m.sash(CREAM, bulk=1.08)
        m.arms(DYED, cuff=BRASS, bulk=1.12)
        m.face(beard=1.0)
        m.turban(CREAM, 1.18, cone=(BRASS, METAL, 0.12))
        m.plume(1.24, TEAM, 0.16)
        m.cape(linear(0xE0AE3C), trim=TEAM, wide=0.27)
        m.sword(0.62, curved=True)
        m.shield("round", 1.08, rim=BRASS)
    return m


def captain(faction, n):
    m = Person(f"captain_{faction}_{n}", 0.97, n)
    if faction == "crusader":
        m.legs(RING_MAIL, DARK_HIDE, MAIL, tall=0.09)
        m.skirt(0.23, DYED, trim=BRASS, flare=0.182, folds=5, split=True)
        m.torso(DYED, bulk=1.07)
        m.belt(DARK_HIDE, bulk=1.05)
        m.arms(RING_MAIL, MAIL, bulk=1.12, glove=HIDE)
        m.face(beard=0.8, hair=False)
        m.coif()
        m.nasal_helm(trim=BRASS)
        m.plume(1.13, TEAM if n != 2 else CREAM, 0.20)
        m.cape(TEAM, trim=CREAM)
        [m.sword, m.mace, m.axe][n - 1]()
        m.shield("kite", 1.14, rim=BRASS)
    else:
        m.legs(CREAM, linear(0x7A2E22), tall=0.2)
        m.skirt(0.22, DYED, trim=BRASS, flare=0.186, folds=6)
        m.torso(DYED, bulk=1.05)
        m.scales(_of((BRASS, STEEL, linear(0x9C7A40)), n), lace=BRASS, bulk=1.07)
        m.sash(CREAM, bulk=1.08)
        m.arms(DYED, cuff=BRASS, bulk=1.1)
        m.face(beard=1.0)
        m.turban(CREAM if n != 2 else TEAM, 1.10, cone=(STEEL, METAL, 0.15))
        m.plume(1.24, TEAM, 0.18)
        m.cape(TEAM, trim=OCHRE)
        [lambda: m.sword(0.56, curved=True), m.mace, m.axe][n - 1]()
        m.shield("round", 1.05, rim=BRASS)
    return m


def bearer(faction, n):
    m = Person(f"bearer_{faction}_{n}", 0.95, n)
    crusader = faction == "crusader"
    m.legs(RING_MAIL if crusader else CREAM, DARK_HIDE, MAIL if crusader else CLOTH)
    m.skirt(0.26, DYED, trim=CREAM, flare=0.178)
    m.torso(DYED, bulk=1.03)
    m.belt(DARK_HIDE) if crusader else m.sash(CREAM)
    m.arms(RING_MAIL if crusader else DYED, MAIL if crusader else CLOTH, bulk=1.05)
    m.face(beard=0.6 if n != 2 else 0)
    if crusader:
        m.coif()
        m.nasal_helm() if n == 1 else m.kettle_hat(band=TEAM)
    else:
        m.turban(CREAM, 1.08, cone=(TEAM, CLOTH, 0.07) if n == 2 else (STEEL, METAL, 0.12))
    m.standard(faction)
    return m


def settler(faction, sex, n):
    m = Person(f"settler_{sex}_{faction}_{n}", SETTLER if sex == "man" else 0.82, n * 7)
    crusader, wool = faction == "crusader", _of(WOOLS + DYES, n * 3 + (sex == "woman") + (faction == "ayyubid") * 2)
    if sex == "man":
        m.legs(_of(HOSE, n), HIDE, wraps=LINEN if crusader else None)
        m.skirt(0.32 if crusader else (0.12 if n % 2 else 0.24), wool, PLAIN, trim=scaled(wool, 0.7), flare=0.165)
        m.torso(DYED if n % 2 else wool, CLOTH if n % 2 else PLAIN)
        m.belt(HIDE, buckle=None) if crusader else m.sash(TEAM)
        m.arms(LINEN, PLAIN, bare=n != 3)
        m.face(beard=(0.8, 0, 1.1, 0.5)[n - 1])
        if crusader:
            [lambda: m.straw_hat(), lambda: m.hood(TEAM), lambda: m.cap(LINEN), lambda: m.cap(TEAM, tall=0.04)][n - 1]()
            if n in (1, 3):
                m.tabard(linear(0x7B5636), hem=0.36, wide=0.085, back=False, surface=LEATHER)
            if n in (1, 3, 4):
                m.trunk_loft([(0.822, 0.166, 0.110), (0.862, 0.140, 0.100), (0.898, 0.070, 0.070)], TEAM, CLOTH, 13)
        else:
            [lambda: m.turban(CREAM, 1.0), lambda: m.straw_hat(0.15), lambda: m.headcloth(CREAM, DARK_HIDE), lambda: m.turban(TEAM, 0.95)][n - 1]()
    else:
        dress = _of(DYES, n + (0 if crusader else 3))
        m.legs(LINEN, HIDE)
        m.skirt(0.045, dress, PLAIN, trim=CREAM, flare=0.186, folds=8, depth=0.075)
        m.torso(dress, PLAIN, 0.94, chest=1.10)
        m.belt(HIDE, bulk=0.94, buckle=None) if crusader else m.sash(TEAM, bulk=0.94)
        m.arms(LINEN if crusader else dress, PLAIN, bulk=0.84, bare=crusader and n % 2 == 0)
        m.face(woman=True)
        if crusader:
            m.tabard(CREAM, hem=0.18, wide=0.080, back=False, surface=PLAIN)
            if n == 2:
                m.tube([(0.02, 1.02, -0.10), (0.035, 0.90, -0.125), (0.02, 0.76, -0.125)], [0.030, 0.026, 0.010], m.hair, PLAIN, 7)
                m.trunk_loft([(1.030, 0.087, 0.093, -0.006), (1.060, 0.085, 0.092, -0.006)], TEAM, CLOTH, 11)
            else:
                m.headcloth(_of((CREAM, TEAM, TEAM, CREAM), n), None, 0.02)
            m.trunk_loft([(0.810, 0.158, 0.118), (0.858, 0.136, 0.102), (0.898, 0.066, 0.066)], TEAM, CLOTH, 13)
        else:
            m.headcloth(_of((TEAM, CREAM, TEAM, linear(0x33565E)), n - 1), None, 0.14)
    return m


def _kind(build, count, motion, tunic=0.95, caparison=0.0):
    return {"build": build, "variants": count, "motion": motion, "tunic": tunic, "caparison": caparison}


KINDS = {
    "levy_crusader": _kind(levy_crusader, 4, "spear", 0.85), "levy_ayyubid": _kind(levy_ayyubid, 4, "spear", 0.85),
    "sergeant_crusader": _kind(sergeant, 4, "sword"), "crossbowman_crusader": _kind(crossbowman, 4, "crossbow"),
    "knight_crusader": _kind(knight, 4, "lance", caparison=0.95), "turcopole_crusader": _kind(turcopole, 4, "horse_bow", caparison=0.0),
    "spear_guard_ayyubid": _kind(spear_guard, 4, "spear"), "archer_ayyubid": _kind(archer, 4, "bow"),
    "naffatun_ayyubid": _kind(naffatun, 3, "pot"), "mamluk_ayyubid": _kind(mamluk, 4, "sabre", caparison=0.95),
    "turkmen_ayyubid": _kind(turkmen, 4, "horse_bow", caparison=0.0), "chaplain_crusader": _kind(chaplain, 3, "staff", 0.25), "imam_ayyubid": _kind(imam, 3, "staff", 0.25),
}
for side in ("crusader", "ayyubid"):
    KINDS[f"commander_{side}"] = _kind(lambda n, s=side: commander(s, n), 1, "sabre", caparison=0.95)
    KINDS[f"captain_{side}"] = _kind(lambda n, s=side: captain(s, n), 3, "sword")
    KINDS[f"bearer_{side}"] = _kind(lambda n, s=side: bearer(s, n), 2, "staff", 0.95)
    for sex in ("man", "woman"):
        KINDS[f"settler_{sex}_{side}"] = _kind(lambda n, s=side, x=sex: settler(s, x, n), 4, "tool", 0.55)
