"""Draws the interface's icons and packs them into one sheet.

    python3 draw.py        writes sheet.png and ../../src/art/icon.rs

Every icon lives on a 64 by 64 grid. Goods carry their own colours; all others
are white, so the interface can tint them.
"""
import pathlib
import subprocess

HERE = pathlib.Path(__file__).parent
CELL, PAD, COLS = 128, 8, 12
INK = "#1c130d"

masks = []


def f(d, fill="#fff"):
    return f'<path d="{d}" fill="{fill}"/>'


def s(d, w=5, stroke="#fff"):
    return (f'<path d="{d}" fill="none" stroke="{stroke}" stroke-width="{w}" '
            'stroke-linecap="round" stroke-linejoin="round"/>')


def c(x, y, r, fill="#fff"):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}"/>'


def ring(x, y, r, w=5, stroke="#fff"):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="none" stroke="{stroke}" stroke-width="{w}"/>'


def at(shape, x=0, y=0, k=1.0, turn=0):
    return f'<g transform="translate({x} {y}) rotate({turn} {32 * k} {32 * k}) scale({k})">{shape}</g>'


def cut(shape, *away):
    """The shape with others taken out of it."""
    name = f"m{len(masks)}"
    black = "".join(a.replace("#fff", "#000") for a in away)
    masks.append(f'<mask id="{name}" maskUnits="userSpaceOnUse" x="-32" y="-32" width="128" height="128">'
                 f'<rect x="-32" y="-32" width="128" height="128" fill="#fff"/>{black}</mask>')
    return f'<g mask="url(#{name})">{shape}</g>'


def o(d, fill, w=3.2):
    """A coloured part with an ink outline."""
    return f'<path d="{d}" fill="{fill}" stroke="{INK}" stroke-width="{w}" stroke-linejoin="round"/>'


def oc(x, y, r, fill, w=3.2):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}" stroke="{INK}" stroke-width="{w}"/>'


def oe(x, y, rx, ry, fill, w=3.2):
    return f'<ellipse cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" fill="{fill}" stroke="{INK}" stroke-width="{w}"/>'


def ear(x, y, turn):
    grains = "".join(
        f'<ellipse cx="{sx * 4.6}" cy="{-8 * i}" rx="4.2" ry="6.4" transform="rotate({sx * 24} {sx * 4.6} {-8 * i})" '
        f'fill="{"#f3c14b" if sx < 0 else "#dd9a2c"}" stroke="{INK}" stroke-width="2"/>'
        for i in range(4) for sx in (-1, 1))
    tip = f'<ellipse cx="0" cy="-33" rx="4" ry="7" fill="#f6cf69" stroke="{INK}" stroke-width="2"/>'
    return (f'<g transform="translate({x} {y}) rotate({turn})">'
            f'<path d="M0 -4V28" stroke="{INK}" stroke-width="6" stroke-linecap="round"/>'
            f'<path d="M0 -4V28" stroke="#c98a2b" stroke-width="3" stroke-linecap="round"/>{grains}{tip}</g>')


def log(x, y):
    return (o(f"M{x} {y - 9}h26a9 9 0 0 1 0 18h-26z", "#8a5a33")
            + s(f"M{x + 8} {y - 3}h18M{x + 12} {y + 4}h12", 1.8, "#5d3a20")
            + oe(x, y, 7.5, 9, "#e2b57c") + f'<ellipse cx="{x}" cy="{y}" rx="3" ry="4" fill="none" stroke="#a97443" stroke-width="1.8"/>')


def ingot(x, y, top="#aeb9c4", front="#7c8894", side="#5b6671"):
    return (o(f"M{x} {y}l5 -9h20l5 9z", top) + o(f"M{x} {y}h30l-3 10h-24z", front)
            + s(f"M{x + 6} {y - 3.6}h14", 2, "#dfe7ee"))


def coin(x, y):
    return (o(f"M{x - 13} {y}v6a13 6.5 0 0 0 26 0v-6z", "#b9791f") + oe(x, y, 13, 6.5, "#f4c84f")
            + f'<ellipse cx="{x}" cy="{y}" rx="7.5" ry="3.2" fill="none" stroke="#b9791f" stroke-width="1.8"/>')


horse = ("M22 58c1-10-1-15-6-19l-6 3c-3 1-6-1-7-4l-1-4L16 18c1-3 3-5 6-7l1-8 6 6c12 2 20 11 22 24 1 9 1 17-1 25z")
horse_eye = c(22, 21, 2.4)
mane = s("M31 13c9 5 13 14 13 26", 3)
sword = f("M30 4l4 0 2 5v31h-8V9z") + s("M21 42h22", 5) + s("M32 44v10", 5) + c(32, 57, 4)
blade = f("M3 3l9 2 32 32-7 7L5 12z") + s("M29 48L48 29", 5) + s("M43 43l12 12", 6) + c(57, 57, 4.6)
crossed = blade + cut(f'<g transform="translate(64 0) scale(-1 1)">{blade}</g>', s("M3 3l52 52", 14))
heater = "M8 8q24 7 48 0v20q-2 20-24 30Q10 48 8 28z"
spear = f("M32 2l7 13-5 5h-4l-5-5z") + s("M32 18V61", 4)
bow = s("M22 5c26 12 26 42 0 54", 5) + s("M22 5v54", 2)
arrow_shaft = s("M6 32h46", 3.6) + f("M60 32l-13-7 3 7-3 7z") + s("M6 32l-3-6M6 32l-3 6M13 32l-3-6M13 32l-3 6", 2.6)
tower = f("M14 6h8v7h6V6h8v7h6V6h8v16l-5 4v32H19V26l-5-4z")
flame = "M33 3c3 12 17 18 17 36 0 12-8 21-18 21S14 52 14 40c0-9 6-13 8-21 4 3 6 6 6 10 5-6 7-15 5-26z"
drop = "M32 4c10 14 18 23 18 35a18 18 0 0 1-36 0C14 27 22 18 32 4z"
house = "M32 7L5 31h7v26h40V31h7z"
flag = s("M16 5v55", 5) + f("M19 8c12-6 20 6 36 0v26c-16 6-24-6-36 0z")
person = c(32, 17, 11) + f("M10 58c0-17 9-26 22-26s22 9 22 26z")
gear = "".join(f'<rect x="27" y="3" width="10" height="13" rx="2" fill="#fff" transform="rotate({a} 32 32)"/>' for a in range(0, 360, 45))
eye = "M3 32q29-36 58 0q-29 36-58 0z"
bubble = "M6 10h52v34H30L18 56V44H6z"
crown = "M8 50L4 18l15 13L32 9l13 22 15-13-4 32z"
star8 = "M32 2l9 12 14-5-5 14 12 9-12 9 5 14-14-5-9 12-9-12-14 5 5-14L2 32l12-9L9 9l14 5z"


def men(rows):
    return "".join(c(x, y, 5) for x, y in rows)


ICONS = {
    # Goods
    "Wood": log(14, 47) + log(26, 47) + log(18, 26),
    "Stone": (o("M4 54l3-19 14-6 12 6 2 19z", "#a7a296") + o("M30 54l2-24 14-7 13 9 2 22z", "#8b867b")
              + o("M15 31l5-17 15-6 12 6 1 10-15 6-2 5-10-6z", "#d3cec0")
              + s("M21 17l12-5", 2.4, "#f3efe4") + s("M10 38l8-3", 2.2, "#cfcabd")),
    "Iron": ingot(2, 45) + ingot(32, 45) + ingot(17, 24),
    "Gold": coin(21, 47) + coin(21, 39) + coin(43, 48) + coin(43, 40) + coin(43, 32) + coin(24, 24) ,
    "Grain": ear(20, 38, -20) + ear(44, 38, 20) + ear(32, 37, 0) + o("M20 47q12 6 24 0v6q-12 5-24 0z", "#a8432f", 2.4),
    "Flour": (o("M14 22C4 34 4 60 14 60h36c10 0 10-26 0-38z", "#e9dcc0") + o("M18 6l5 14h18l5-14q-14 7-28 0z", "#f7eeda")
              + s("M17 22h30", 4.5, "#a8432f") + s("M14 34c-3 7-3 13-1 19", 2.4, "#fbf5e8")
              + s("M32 34v16M32 40l-6-4M32 40l6-4M32 47l-6-4M32 47l6-4", 2.6, "#b58a45")),
    "Food": (o("M5 42c0-16 12-26 27-26s27 10 27 26c0 9-5 12-12 12H17C10 54 5 51 5 42z", "#c9802f")
             + s("M12 37c2-9 8-14 15-15", 3.4, "#eeb968")
             + s("M25 25l5 11M36 23l5 11M47 28l4 9", 3.4, "#f5d9a2")),
    "Arms": (o("M9 5l33 33-7 7L4 11z", "#d5dee6") + o("M55 5L22 38l7 7L60 11z", "#aebac5")
             + s("M10 8l25 27", 1.8, "#f7fbff")
             + s("M44 30L30 47", 8, INK) + s("M20 30l14 17", 8, INK)
             + s("M44 30L30 47", 4, "#d99f3c") + s("M20 30l14 17", 4, "#d99f3c")
             + s("M41 44l11 12M23 44L12 56", 9, INK) + s("M41 44l10 11M23 44L13 55", 4.6, "#8c4a2a")
             + oc(53, 57, 4, "#d99f3c", 2.4) + oc(11, 57, 4, "#d99f3c", 2.4)),
    "Pitch": (o("M12 14c-5 12-5 26 0 40q20 9 40 0c5-14 5-28 0-40z", "#7a4a2b") + s("M10 25q22 8 44 0M10 45q22 8 44 0", 4.5, "#4c5661")
              + oe(32, 14, 20, 8, "#15110f") + s("M22 12q8-4 16-2", 2.6, "#5f6d8a")
              + o("M42 17c2 6 0 8 0 17a4 4 0 0 0 8 0c0-8-1-9 0-19z", "#15110f", 2)),

    # What a company does
    "Hold": cut(f(heater), ring(32, 29, 12, 4), c(32, 29, 4.5)),
    "March": s("M6 50q14-6 20-16", 5) + f("M20 34L58 8 44 50 36 38z"),
    "Advance": f("M58 32L34 10v13H6v18h28v13z"),
    "Attack": crossed,
    "Patrol": s("M12 30a21 21 0 0 1 38-9M52 34a21 21 0 0 1-38 9", 5.5) + f("M55 6v20H36zM9 58V38h19z"),
    "Guard": cut(f("M32 3l25 9v18c0 16-10 26-25 31C17 56 7 46 7 30V12z"), f("M32 12l17 6v13c0 11-7 18-17 22z")),
    "Occupy": s("M4 58h56", 5) + at(tower, 6, 0, .82),
    "Fill": f("M4 40h14q14 18 28 0h14v18H4z") + s("M32 4v22", 6) + f("M32 38L20 23h24z"),
    "Withdraw": s("M50 12c10 22-6 38-32 34", 6) + f("M24 30v30L3 45z"),
    "Brace": "".join(at(spear, x, 6, .86, 32) for x in (-10, 5, 20)) + s("M4 60h56", 4),
    "Charge": f("M4 14h20L42 32 24 50H4l18-18z") + f("M30 14h12l18 18-18 18H30l18-18z"),
    "Feign": s("M58 14H26a14 14 0 0 0 0 28h16", 6) + f("M38 26v32l20-16z"),
    "Halt": f("M20 4h24l16 16v24L44 60H20L4 44V20z"),

    # How it stands
    "Line": men([(8 + 12 * i, y) for i in range(5) for y in (25, 39)]),
    "Column": men([(x, 8 + 12 * i) for i in range(5) for x in (25, 39)]),
    "Wedge": men([(32, 10), (25, 23), (39, 23), (18, 36), (32, 36), (46, 36), (11, 49), (25, 49), (39, 49), (53, 49)]),
    "Square": men([(x, y) for x in (12, 25, 39, 52) for y in (12, 25, 39, 52) if x in (12, 52) or y in (12, 52)]),
    "Split": men([(10, 20), (22, 20), (10, 34), (22, 34)]) + men([(42, 20), (54, 20), (42, 34), (54, 34)]) + s("M32 8v38", 3) + s("M20 54H6M44 54h14", 4) + f("M11 46v16L2 54zM53 46v16l9-8z"),
    "Merge": men([(8, 20), (20, 20), (8, 34), (20, 34), (44, 20), (56, 20), (44, 34), (56, 34)]) + s("M6 54h16M58 54H42", 4) + f("M20 46v16l9-8zM44 46v16l-9-8z"),
    "Refill": men([(12, 14), (26, 14), (12, 28), (26, 28), (12, 42), (26, 42)]) + s("M48 30v26M35 43h26", 6),
    "Disband": men([(14, 16), (28, 12), (12, 34)]) + ring(46, 20, 4, 2.6) + ring(30, 40, 4, 2.6) + ring(50, 42, 4, 2.6) + ring(20, 54, 4, 2.6) + ring(42, 56, 4, 2.6),
    "Dismiss": s("M52 12L12 52", 5) + s("M30 8a24 24 0 0 1 26 26", 7) + at(spear, -4, 4, .9, -45),

    # Companies
    "Levy": at(spear, 9, 0, 1, 14) + s("M20 60V28M10 6v12q0 10 10 10t10-10V6M20 6v22", 4.4),
    "Sergeants": cut(f("M4 14q19 6 38 0v17q-2 18-19 27Q6 49 4 31z"), s("M23 23v24M13 33h20", 5)) + at(sword, 22, 1, .95, 12),
    "Crossbows": s("M6 26C16 6 48 6 58 26", 6) + s("M6 26l26 12 26-12", 2.4) + s("M32 6v54", 6) + f("M32 0l6 11H26z") + s("M25 48h14", 4),
    "Knights": cut(f(horse), horse_eye, mane, s("M14 40l24 6", 3)) + s("M50 2l10 58", 4) + f("M47 1l8 9 2-1z") + f("M46 2l14 5-2 11-10-3z"),
    "Turcopoles": cut(f(horse), horse_eye, mane) + s("M52 6c12 12 12 34 2 46", 4) + s("M52 6l2 46", 1.8),
    "SpearGuard": at(spear, 12, -1, 1, 16) + cut(c(28, 38, 22), s("M46 3L36 62", 9), ring(28, 38, 14, 3), c(28, 38, 5)) + at(spear, 12, -1, 1, 16),
    "Archers": at(bow, 10, 0) + at(arrow_shaft, 0, 0),
    "Turkmens": cut(f(horse), horse_eye, mane) + s("M46 4c10 0 4 14 11 24-7 10-1 24-11 24", 4) + s("M46 4v48", 1.6),
    "Mamluks": cut(f(horse), horse_eye, mane, s("M14 40l24 6", 3)) + s("M45 4c12 8 17 24 14 44", 5) + s("M53 50l10-3M58 50l1 9", 4),
    "Naffatun": at(f(flame), 14, -4, .56) + cut(f("M22 28h20v6c10 4 14 10 14 16 0 7-10 12-24 12S8 57 8 50c0-6 4-12 14-16z"), s("M14 48q18 8 36 0", 3)),
    "Ram": f("M4 26L32 6l28 20v5H4z") + s("M10 30v22M54 30v22", 5) + s("M2 42h50", 7) + c(56, 42, 7) + ring(15, 56, 5, 4) + ring(49, 56, 5, 4),
    "Mangonel": s("M4 50h56", 6) + s("M14 50L30 26l16 24", 5) + s("M42 44L12 12", 5) + f("M2 8c4-8 16-8 18 2l-7 9C6 20 0 16 2 8z") + ring(14, 56, 5, 4) + ring(50, 56, 5, 4) + f("M38 38l14 2v12H40z"),
    "Galley": f("M2 40h52l8-5c-2 14-10 21-20 21H18C9 56 4 50 2 40z") + s("M12 46L4 62M24 46l-8 16M36 46l-8 16M48 46l-8 16", 3) + s("M28 4v36", 4) + f("M32 6c14 6 20 16 22 28H32z"),
    "RoundShip": f("M4 30h12v8h30v-10h14v12c0 12-8 20-18 20H22C12 60 4 52 4 40z") + s("M22 4v34M42 8v30", 4) + f("M25 6c8 4 12 12 13 24H25z") + f("M45 10c6 3 9 9 10 15H45z") + f("M20 8v20H8c2-9 6-15 12-20z"),
    "FireGalley": f("M2 42h44l8-5c-2 14-8 20-16 20H18C9 57 4 52 2 42z") + s("M12 48L6 62M24 48l-6 14M36 48l-6 14", 3) + s("M20 8v34", 4) + f("M16 12v24H4c2-10 6-18 12-24z") + f("M50 34c-8-5-9-12-5-18 1 4 3 5 4 5-1-7 1-12 6-17 0 7 7 11 7 20 0 6-5 10-12 10z"),
    "Barge": f("M2 40h60c-3 12-10 18-18 18H20C12 58 5 52 2 40z") + s("M30 6v34", 4) + f("M34 8c12 4 20 14 20 26H34z") + f("M26 14v20H10c2-9 8-16 16-20z"),
    "Commander": cut(f("M12 34C10 14 20 6 32 3c12 3 22 11 20 31v10c0 10-10 17-20 17S12 54 12 44z"), f("M18 32h12v5H18zM34 32h12v5H34z"), s("M32 30v24", 2.6), s("M22 48h4M38 48h4", 2.4)) + s("M32 3V-1", 3),
    "Emir": cut(f("M32 1c3 7 9 10 13 16H19c4-6 10-9 13-16z") + f("M10 28c0-9 10-13 22-13s22 4 22 13c0 6-4 9-8 9H18c-4 0-8-3-8-9z") + f("M16 40h32c1 14-6 22-16 22S15 54 16 40z"), s("M12 30c12 4 26-2 32-13M20 36c14 0 24-4 32-12", 2.6), s("M22 46h7M35 46h7", 3)),
    "Standard": s("M32 4v57", 4.5) + s("M14 14h36", 4) + cut(f("M15 16h34v30l-17-7-17 7z"), c(32, 27, 6)),
    "Relic": f("M27 4h10v14h14v10H37v32H27V28H13V18h14z"),

    # Its record and its state
    "Steady": f("M6 58V34h12V22h12V10h4v12h12v12h12v24z"),
    "HardRiders": cut(s("M14 58C2 30 12 6 32 6s30 24 18 52", 10), "".join(c(x, y, 2.4) for x, y in ((13, 40), (15, 24), (26, 12), (38, 12), (49, 24), (51, 40)))),
    "Frugal": cut(f("M20 18C4 30 6 60 20 60h24c14 0 16-30 0-42z"), c(32, 40, 8)) + f("M18 4l6 12h16l6-12q-14 6-28 0z"),
    "Thirst": cut(f(drop), s("M22 40a10 10 0 0 0 9 10", 4)),
    "Hunger": f("M4 32h56c0 14-9 24-20 26H24C13 56 4 46 4 32z") + s("M22 24c-6-6 4-9-1-17M34 24c-6-6 4-9-1-17M46 24c-6-6 4-9-1-17", 3.4),
    "Broken": s("M20 5v55", 5) + f("M23 8c12-5 18 4 30 0l-9 9 9 8-11 4 4 8c-9 1-14-4-23-1z"),
    "Nerve": cut(f("M32 58C8 42 3 30 5 19 8 5 25 3 32 16 39 3 56 5 59 19c2 11-3 23-27 39z"), s("M34 14l-8 14 12 5-8 15", 3.6)),
    "Heart": f("M32 58C8 42 3 30 5 19 8 5 25 3 32 16 39 3 56 5 59 19c2 11-3 23-27 39z"),
    "Supply": f("M10 32h38v9H10z") + f("M12 30c0-9 5-13 10-13s9 4 9 13zM30 30c0-11 4-16 8-16s8 5 8 16z") + s("M46 37h15", 5) + cut(c(28, 47, 13), c(28, 47, 8)) + s("M28 36v22M17 47h22", 3) + c(28, 47, 3.4),
    "Man": person,
    "People": at(person, 16, 12, .8) + at(cut(person, at(person, 14, 10, 1.05)), 0, 2, .8),
    "Garrison": tower,
    "Honour": f("M32 3l8 19 21 1-16 14 5 21-18-11-18 11 5-21L3 23l21-1z"),
    "Skull": cut(f("M32 4C15 4 6 15 6 29c0 9 4 14 10 17v13h32V46c6-3 10-8 10-17C58 15 49 4 32 4z"), c(21, 30, 6.5), c(43, 30, 6.5), f("M32 38l4 8h-8z"), s("M26 60v-7M38 60v-7", 3)),
    "Captive": ring(18, 18, 11, 6) + ring(46, 46, 11, 6) + s("M26 26l12 12", 6),

    # Places
    "City": cut(f("M4 58V34h7v-6h8v6h2q0-13 11-17Q43 21 43 34h2v-6h8v6h7v24z"), f("M27 58V48a5 5 0 0 1 10 0v10z")) + s("M32 14V4", 3) + c(32, 4, 3),
    "Village": f("M2 34L18 18l16 16v22H2z") + cut(f("M28 34L46 14l17 20v22H28z"), f("M42 56V42h9v14z"), s("M28 34v22", 4)),
    "Well": s("M10 30V10M54 30V10", 5) + f("M32 1L4 12v5h56v-5z") + s("M32 14v14", 3) + cut(f("M6 34h52v8H6zM9 45h46l-3 15H12z"), s("M24 46v14M40 46v14M10 53h44", 2)),
    "Khan": cut(f("M3 58V20h6v-6h8v6h30v-6h8v6h6v38z"), f("M21 58V42a11 11 0 0 1 22 0v16z"), s("M10 30h6M48 30h6", 4)),
    "Caravan": f("M6 58l2-20c-4-3-6-8-6-14l4-9c-3-6 5-11 9-7l5 2-1 5-6 1 1 9c2 4 6 5 9 4 2-11 8-17 13-17s9 6 11 16c6 1 11 6 11 14l3 16h-5l-6-14-4 1 1 13h-6l-2-14H22l-3 14h-5l1-15-3 15z"),
    "Seat": tower + f("M4 60h56v-6H4z"),
    "Ship": f("M2 40h60c-3 12-10 18-18 18H20C12 58 5 52 2 40z") + s("M30 6v34", 4) + f("M34 8c12 4 20 14 20 26H34z"),
    "Demesne": s("M32 60V24", 4) + "".join(f(f"M32 {y}c-3-8-9-10-15-10 0 8 6 13 15 14zM32 {y}c3-8 9-10 15-10 0 8-6 13-15 14z") for y in (44, 31, 18)) + f("M32 2c5 5 5 10 0 15-5-5-5-10 0-15z"),
    "Fief": at(sword, -12, 0) + cut(c(44, 42, 15), ring(44, 42, 8, 3)),
    "Endowment": cut(f("M6 60V30C6 14 18 8 32 2c14 6 26 12 26 28v30z"), f("M16 60V32c0-9 7-14 16-19 9 5 16 10 16 19v28z")) + f("M32 26l4 7 8 1-6 6 2 8-8-4-8 4 2-8-6-6 8-1z"),

    # Callings and trades
    "Farming": s("M20 6C48 0 62 22 48 42 52 22 40 12 20 14z", 3) + f("M20 6C48 0 62 22 48 42 52 22 40 12 20 14z") + s("M20 10L16 40l-6 20", 6),
    "Woodcutting": s("M38 10L16 60", 6) + f("M30 6l18-4c9 8 12 18 11 28-8-6-18-8-26-6z"),
    "Quarrying": s("M32 14v46", 6) + s("M4 24C18 8 46 8 60 24", 7),
    "Crafting": f("M4 20h14v-6h42v10c-10 0-14 6-16 12h-2v8h8v12H20V44h8v-8h-6C12 34 6 28 4 20z"),
    "Building": s("M40 24L14 58", 6) + f("M26 12L54 4 60 34 44 32z"),
    "Hammer": s("M30 24L10 58", 7) + f("M16 10l12-7 32 18-7 12L38 25l-6 3-14-8z"),
    "Hearth": cut(f(house), at(f(flame), 20, 26, .4)),
    "Industry": f("M4 20h14v-6h42v10c-10 0-14 6-16 12h-2v8h8v12H20V44h8v-8h-6C12 34 6 28 4 20z"),
    "War": crossed,
    "Castle": cut(f("M3 58V20h7v7h6v-7h6V6h6v6h8V6h6v14h6v7h6v-7h7v38z"), f("M25 58V44a7 7 0 0 1 14 0v14z")),
    "Road": cut(f("M22 4h20l18 56H4z"), s("M32 6v10M32 24v12M32 46v12", 4)),
    "Ditch": f("M2 22h15l7 24h16l7-24h15v36H2z") + s("M26 34q3-4 6 0t6 0", 3),
    "PitchTrench": f("M2 34h15l6 16h18l6-16h15v26H2z") + at(f(flame), 17, 4, .46),
    "Postern": cut(f("M2 58C6 30 18 14 32 14s26 16 30 44z"), f("M22 58V40a10 10 0 0 1 20 0v18z")) + s("M29 38v20M35 38v20", 2.4),
    "Sap": s("M12 8L52 48", 6) + f("M34 2c14 2 24 12 26 26-8-8-16-14-26-26z") + f("M2 60c4-12 10-18 18-18s14 6 18 18z"),
    "Upgrade": f("M32 4L8 28h13v14h22V28h13z") + f("M21 48h22v10H21z"),
    "Demolish": f("M4 58l4-14 12-4 2-12 12 4 6 12 12 2 8 12z") + s("M40 22l12-12M44 30l14-4M30 20L28 6", 4),
    "Rally": flag,
    "Gate": cut(f("M6 60V12h8V5h8v7h20V5h8v7h8v48z"), f("M20 60V38a12 12 0 0 1 24 0v22z")) + s("M26 34v26M32 30v30M38 34v26M20 44h24M20 53h24", 2.4),
    "GateOpen": cut(f("M6 60V12h8V5h8v7h20V5h8v7h8v48z"), f("M20 60V38a12 12 0 0 1 24 0v22z")),
    "GateShut": cut(f("M6 60V12h8V5h8v7h20V5h8v7h8v48z"), s("M20 60V38a12 12 0 0 1 24 0v22M32 26v34", 3)),
    "Fire": cut(f(flame), at(f(flame), 20, 30, .42)),
    "House": cut(f(house), f("M26 57V40h12v17z")),
    "Mood": cut(c(32, 32, 28), c(22, 26, 4), c(42, 26, 4), s("M18 38q14 14 28 0", 4.5)),
    "MoodLow": cut(c(32, 32, 28), c(22, 26, 4), c(42, 26, 4), s("M20 46q12-11 24 0", 4.5)),
    "Trade": s("M10 22h38M54 42H16", 6) + f("M44 8v28l17-14zM20 28v28L3 42z"),
    "Coin": cut(c(32, 32, 28), ring(32, 32, 19, 3), s("M32 20v24M24 27h16M24 37h16", 4)),

    # Council, calls and terms
    "Council": cut(f("M12 6h36c8 0 12 4 12 10H50v32c0 8-4 12-10 12H14C6 60 4 54 4 48h10V16c0-6-6-10-2-10z"), s("M22 20h20M22 30h20M22 40h14", 4)),
    "Horn": f("M4 22c16 6 30 2 44-16l12 16C44 44 22 50 8 38z") + s("M18 42c0 14 22 14 24-6", 3.6),
    "Seal": cut(f("M32 2l9 6 11-1 3 10 8 7-4 10 1 11-11 3-6 9-11-3-11 3-6-9L4 45l1-11-4-10 8-7 3-10 11 1z"), ring(32, 30, 14, 3), f("M32 21l3 6 7 1-5 5 1 7-6-3-6 3 1-7-5-5 7-1z")),
    "WhiteFlag": s("M14 5v55", 5) + s("M17 10c12-6 20 6 36 0v24c-16 6-24-6-36 0", 4),
    "Mind": cut(f("M32 4C15 4 6 15 6 29c0 10 6 15 8 20v11h26v-8h8c6 0 6-6 6-10l6-3-6-12C53 13 46 4 32 4z"), ring(30, 26, 10, 3.6), s("M30 12v4M30 36v4M16 26h4M40 26h4", 3.6)),
    "Crown": f(crown) + s("M10 57h44", 5),
    "Star": f(star8),

    # Signals, notices and the rest
    "SignalAttack": f("M26 4h12l-3 36h-6z") + c(32, 52, 7),
    "SignalHelp": f("M4 30c18 4 28-2 38-16l10 14C40 46 22 52 8 42z") + s("M50 6l12 18", 6) + s("M16 40c2 14 18 12 20 2", 3.6) + s("M6 14h12M8 4l10 5", 4),
    "SignalLook": cut(f(eye), c(32, 32, 11)) + c(32, 32, 6),
    "Gift": f("M4 20h56v12H4zM8 36h20v24H8zM36 36h20v24H36z") + s("M32 18C16 18 14 2 24 4c6 1 8 8 8 14 0-6 2-13 8-14 10-2 8 14-8 14", 4),
    "Bell": f("M32 4c14 2 18 12 18 24 0 10 4 14 8 18H6c4-4 8-8 8-18C14 16 18 6 32 4z") + f("M24 50h16a8 8 0 0 1-16 0z"),
    "Chat": cut(f(bubble), s("M16 22h32M16 32h22", 4)),
    "Clock": cut(c(32, 32, 28), s("M32 14v18l12 8", 5)),
    "Pause": f("M12 6h14v52H12zM38 6h14v52H38z"),
    "Play": f("M14 4l42 28-42 28z"),
    "Fast": f("M4 8l28 24L4 56zM32 8l28 24-28 24z"),
    "Rewind": f("M60 8L32 32l28 24zM32 8L4 32l28 24z"),
    "Menu": f("M6 10h52v9H6zM6 28h52v9H6zM6 46h52v9H6z"),
    "Gear": cut(c(32, 32, 21) + gear, c(32, 32, 9)),
    "Close": s("M14 14l36 36M50 14L14 50", 8),
    "Back": s("M58 32H14", 7) + f("M28 10v44L4 32z"),
    "Forward": s("M6 32h44", 7) + f("M36 10v44l24-22z"),
    "Up": f("M32 14l24 32H8z"),
    "Down": f("M32 50L8 18h48z"),
    "Check": s("M8 34l16 16L56 14", 9),
    "Plus": f("M26 6h12v20h20v12H38v20H26V38H6V26h20z"),
    "Minus": f("M6 26h52v12H6z"),
    "Lock": cut(f("M10 28h44v32H10z"), c(32, 41, 5), s("M32 42v9", 4)) + s("M18 28V18a14 14 0 0 1 28 0v10", 6),
    "Eye": cut(f(eye), c(32, 32, 11)) + c(32, 32, 6),
    "Home": cut(f(house), f("M26 57V40h12v17z")),
    "Dice": cut(f("M12 6h40a6 6 0 0 1 6 6v40a6 6 0 0 1-6 6H12a6 6 0 0 1-6-6V12a6 6 0 0 1 6-6z"), c(19, 19, 5), c(45, 19, 5), c(32, 32, 5), c(19, 45, 5), c(45, 45, 5)),
    "Sound": f("M4 22h12L34 6v52L16 42H4z") + s("M42 20q8 12 0 24M51 12q14 20 0 40", 5),
    "Keyboard": cut(f("M4 14h56v36H4z"), s("M12 24h1M22 24h1M32 24h1M42 24h1M52 24h1M12 33h1M22 33h1M32 33h1M42 33h1M52 33h1M20 42h24", 5)),
    "Screen": cut(f("M4 8h56v38H4z"), f("M10 14h44v26H10z")) + f("M24 48h16l4 10H20z"),
    "Hand": f("M14 34V16a4 4 0 0 1 8 0v12V8a4 4 0 0 1 8 0v18V6a4 4 0 0 1 8 0v20V11a4 4 0 0 1 8 0v27l5-7c4-4 10-1 8 4L48 54c-4 6-9 8-16 8-12 0-18-8-18-18z"),
    "Net": c(32, 12, 8) + c(12, 50, 8) + c(52, 50, 8) + s("M32 12L12 50h40z", 4),
    "Copy": f("M22 4h34v40H22z") + s("M44 52v8H8V18h8", 5),
    "Link": s("M26 38l12-12M22 28l-8 8a11 11 0 0 0 15 15l7-7M42 36l8-8a11 11 0 0 0-15-15l-7 7", 6),
    "Book": cut(f("M4 10q16-6 28 2q12-8 28-2v44q-16-6-28 2Q20 48 4 54z"), s("M32 14v40", 3)),
    "Pin": cut(f("M32 2c13 0 21 9 21 21 0 15-13 24-21 39C24 47 11 38 11 23 11 11 19 2 32 2z"), c(32, 23, 8)),
    "Overlay": s("M10 50L30 30M36 28l18-16", 4) + c(10, 50, 8) + c(33, 29, 8) + c(54, 12, 8),
}


def main():
    names = list(ICONS)
    rows = -(-len(names) // COLS)
    k = (CELL - 2 * PAD) / 64
    body = "".join(
        f'<g transform="translate({(i % COLS) * CELL + PAD} {(i // COLS) * CELL + PAD}) scale({k})">{ICONS[n]}</g>'
        for i, n in enumerate(names))
    size = f'width="{COLS * CELL}" height="{rows * CELL}"'
    sheet = HERE / "sheet.svg"
    sheet.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" {size}><defs>{"".join(masks)}</defs>{body}</svg>')
    subprocess.run(["rsvg-convert", sheet, "-o", HERE / "sheet.png"], check=True)
    sheet.unlink()
    out = HERE.parent.parent / "src/art/icon.rs"
    out.parent.mkdir(exist_ok=True)
    listed = "\n".join(f"    {n}," for n in names)
    out.write_text(
        "//! Written by assets/icons/draw.py together with sheet.png.\n\n"
        f"pub const COLUMNS: u32 = {COLS};\npub const CELL: u32 = {CELL};\n\n"
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n#[repr(u8)]\n"
        f"pub enum Icon {{\n{listed}\n}}\n\nimpl Icon {{\n"
        f"    pub const ALL: [Icon; {len(names)}] = [\n"
        + "\n".join(f"        Icon::{n}," for n in names) + "\n    ];\n}\n")
    print(len(names), "icons")


if __name__ == "__main__":
    main()
