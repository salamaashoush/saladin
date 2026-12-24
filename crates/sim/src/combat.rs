use crate::enums::{ArmorClass, DamageType};
use crate::math::Fx;

/// Attack multiplier per (damage type, armour class). Slash glances off mail,
/// blunt ignores it, and only siege weapons crack stone.
pub const DAMAGE_MATRIX: [[Fx; 4]; 4] = [
    // Unarmored          Leather            Mail               Stone
    [crate::fx!("1.25"), crate::fx!("1.0"), crate::fx!("0.6"), crate::fx!("0.25")], // Slash
    [crate::fx!("1.0"), crate::fx!("1.15"), crate::fx!("0.55"), crate::fx!("0.2")], // Pierce
    [crate::fx!("0.9"), crate::fx!("1.0"), crate::fx!("1.25"), crate::fx!("0.5")],  // Blunt
    [crate::fx!("0.4"), crate::fx!("0.5"), crate::fx!("0.7"), crate::fx!("2.5")],   // Siege
];

/// Damage of one blow, floored to whole hit points and never below 1.
pub fn blow(attack: i32, kind: DamageType, armor: ArmorClass, multiplier: Fx) -> i32 {
    let raw = Fx::from_num(attack) * DAMAGE_MATRIX[kind as usize][armor as usize] * multiplier;
    raw.floor().to_num::<i32>().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_siege_weapons_crack_stone() {
        let hit = |d| blow(20, d, ArmorClass::Stone, Fx::ONE);
        for soft in [DamageType::Slash, DamageType::Pierce, DamageType::Blunt] {
            assert!(hit(DamageType::Siege) >= 4 * hit(soft));
        }
        assert_eq!(blow(1, DamageType::Pierce, ArmorClass::Stone, Fx::ONE), 1);
    }
}
