macro_rules! u8_enum {
    ($(#[$em:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident = $val:literal),+ $(,)? } default $def:ident) => {
        $(#[$em])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
        #[repr(u8)]
        pub enum $name {
            $($(#[$vm])* $variant = $val),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn from_u8(v: u8) -> Option<$name> {
                match v {
                    $($val => Some($name::$variant),)+
                    _ => None,
                }
            }
        }

        impl Default for $name {
            fn default() -> Self { $name::$def }
        }
    };
}

pub(crate) use u8_enum;

u8_enum!(Faction { Ayyubid = 0, Crusader = 1 } default Ayyubid);

u8_enum!(DamageType { Slash = 0, Pierce = 1, Blunt = 2, Siege = 3, Bolt = 4 } default Slash);

u8_enum!(ArmorClass { Unarmored = 0, Leather = 1, Mail = 2, Stone = 3 } default Unarmored);

u8_enum!(Difficulty { Easy = 0, Normal = 1, Hard = 2 } default Normal);

u8_enum!(Persona { Raider = 0, Besieger = 1, Steward = 2, Zealot = 3 } default Steward);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_survives_its_number() {
        for &f in Faction::ALL {
            assert_eq!(Faction::from_u8(f as u8), Some(f));
        }
        assert_eq!(Persona::from_u8(250), None);
    }
}
