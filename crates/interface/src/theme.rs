//! The look of the interface: Levantine marquetry (walnut, brass and
//! mother-of-pearl) for what is worked with, vellum for what is read.

use bevy::prelude::*;
use saladin_sim::{Faction, MAX_PLAYERS, rules::PLAYER_COLORS};
use serde::{Deserialize, Serialize};

const fn hex(v: u32) -> Color {
    Color::srgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const INK: Color = hex(0x14100d);
pub const WALNUT_DARK: Color = hex(0x1d1612);
pub const WALNUT: Color = hex(0x33261d);
pub const WALNUT_LIGHT: Color = hex(0x4c3828);
pub const BRASS: Color = hex(0xc79a4b);
pub const BRASS_LIGHT: Color = hex(0xf2d28b);
pub const PEARL: Color = hex(0xf4ebda);
pub const PEARL_DIM: Color = hex(0xc9bba2);
pub const PEARL_FAINT: Color = hex(0x978873);
pub const VELLUM: Color = hex(0xeedfbd);
pub const SCRIPT: Color = hex(0x2b1b11);
pub const SCRIPT_DIM: Color = hex(0x65492f);
/// Behind words that must not wait.
pub const ALARM: Color = hex(0x7c2418);
pub const RUBRIC: Color = hex(0xa62c20);
pub const GOOD: Color = hex(0x9ccb74);
pub const WARN: Color = hex(0xf0ae48);
pub const BAD: Color = hex(0xf26a50);
pub const WATER: Color = hex(0x6db9e0);
pub const NIGHT: Color = hex(0x0d0b0c);

/// Gaps and paddings are taken from here and nowhere else.
pub mod space {
    pub const HAIR: f32 = 2.;
    pub const TIGHT: f32 = 4.;
    pub const SMALL: f32 = 8.;
    pub const BASE: f32 = 12.;
    pub const WIDE: f32 = 18.;
    pub const HUGE: f32 = 28.;
}

/// Seconds a thing takes to arrive, by how much it matters.
pub mod pace {
    pub const QUICK: f32 = 0.12;
    pub const CALM: f32 = 0.22;
    pub const GRAND: f32 = 0.45;
    pub const STATELY: f32 = 0.9;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// Names of things under icons, units, asides.
    Small,
    Body,
    Strong,
    /// Amounts that are read at a glance.
    Figure,
    FigureLarge,
    /// Panel headings, in small capitals.
    Heading,
    Title,
    Display,
    /// A voice: counsel, letters, terms.
    Voice,
}

impl Type {
    pub fn px(self) -> f32 {
        match self {
            Type::Small => 15.5,
            Type::Body => 17.,
            Type::Strong => 17.,
            Type::Figure => 20.,
            Type::FigureLarge => 30.,
            Type::Heading => 19.,
            Type::Title => 32.,
            Type::Display => 104.,
            Type::Voice => 19.,
        }
    }
}

/// How one side's things differ: dye, corner and strapwork.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Livery {
    pub faction: Faction,
    pub accent: Color,
    pub accent_light: Color,
    pub accent_deep: Color,
}

impl Livery {
    pub fn of(faction: Faction) -> Livery {
        match faction {
            Faction::Ayyubid => Livery {
                faction,
                accent: hex(0x1f7a66),
                accent_light: hex(0x6fcdb2),
                accent_deep: hex(0x12463c),
            },
            Faction::Crusader => Livery {
                faction,
                accent: hex(0xa3301f),
                accent_light: hex(0xf09a80),
                accent_deep: hex(0x5e1a12),
            },
        }
    }

    /// Corners are cut as an eight-pointed star is for one side, and scooped
    /// as a quatrefoil is for the other.
    pub fn corner(&self) -> f32 {
        match self.faction {
            Faction::Ayyubid => 1.,
            Faction::Crusader => 2.,
        }
    }
}

impl Default for Livery {
    fn default() -> Livery {
        Livery::of(Faction::Ayyubid)
    }
}

/// Which colours the seats wear. Every seat also has its own mark on its
/// shield, so nobody is told apart by colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dyes {
    #[default]
    Heraldic,
    /// Spaced in lightness as well as hue, for red-green blindness.
    RedGreen,
    /// For blue-yellow blindness.
    BlueYellow,
    /// Mine, my allies' and the enemy's, and nothing else.
    Sides,
}

impl Dyes {
    pub const ALL: [Dyes; 4] = [Dyes::Heraldic, Dyes::RedGreen, Dyes::BlueYellow, Dyes::Sides];

    pub fn label(self) -> &'static str {
        match self {
            Dyes::Heraldic => "Heraldic",
            Dyes::RedGreen => "Red-green safe",
            Dyes::BlueYellow => "Blue-yellow safe",
            Dyes::Sides => "By side",
        }
    }

    pub fn of(self, seat: u8, side: Side) -> Color {
        const SAFE_RG: [u32; MAX_PLAYERS] =
            [0x0072b2, 0xe69f00, 0x56b4e9, 0xd55e00, 0xf0e442, 0xcc79a7, 0xffffff, 0x4b4b4b];
        const SAFE_BY: [u32; MAX_PLAYERS] =
            [0xd81b60, 0x00897b, 0xff8a80, 0x004d40, 0xffffff, 0x880e4f, 0x80cbc4, 0x4b4b4b];
        let i = usize::from(seat) % MAX_PLAYERS;
        match self {
            Dyes::Heraldic => hex(PLAYER_COLORS[i]).lighter(0.04),
            Dyes::RedGreen => hex(SAFE_RG[i]),
            Dyes::BlueYellow => hex(SAFE_BY[i]),
            Dyes::Sides => match side {
                Side::Mine => hex(0x3b8edb),
                Side::Ally => hex(0xe9c542),
                Side::Enemy => hex(0xd8452f),
                Side::Nobody => PEARL_DIM,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    Mine,
    Ally,
    Enemy,
    #[default]
    Nobody,
}

/// A dye dark enough to carry pearl lettering or a pearl device.
pub fn field_of(dye: Color) -> Color {
    let l = dye.to_linear();
    let light = 0.2126 * l.red + 0.7152 * l.green + 0.0722 * l.blue;
    let by = (0.30 / light).min(1.);
    LinearRgba::rgb(l.red * by, l.green * by, l.blue * by).with_alpha(l.alpha).into()
}

/// The same dye, light enough to be read on walnut.
pub fn text_of(dye: Color) -> Color {
    dye.mix(&PEARL, 0.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(c: Color) -> f32 {
        let l = c.to_linear();
        0.2126 * l.red + 0.7152 * l.green + 0.0722 * l.blue
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn everything_written_can_be_read() {
        for ink in [PEARL, PEARL_DIM, GOOD, WARN, BAD, WATER, BRASS_LIGHT] {
            assert!(contrast(ink, WALNUT) >= 4.5, "{ink:?} on walnut {}", contrast(ink, WALNUT));
        }
        for ink in [SCRIPT, SCRIPT_DIM, RUBRIC] {
            assert!(contrast(ink, VELLUM) >= 4.5, "{ink:?} on vellum {}", contrast(ink, VELLUM));
        }
        for dyes in Dyes::ALL {
            for seat in 0..MAX_PLAYERS as u8 {
                for side in [Side::Mine, Side::Ally, Side::Enemy] {
                    let dye = dyes.of(seat, side);
                    assert!(contrast(text_of(dye), WALNUT) >= 3.0, "{dyes:?} {seat} name");
                    assert!(contrast(PEARL, field_of(dye)) >= 2.2, "{dyes:?} {seat} shield {}", contrast(PEARL, field_of(dye)));
                }
            }
        }
    }
}
