use bevy::prelude::*;

/// Ground and water colours for one climate, as sRGB hex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub lush: u32,
    pub dry: u32,
    pub soil: u32,
    pub sand: u32,
    pub rock: u32,
    pub shallow: u32,
    pub deep: u32,
}

const SNOW: u32 = 0xDDE3EA;

const fn palette(c: [u32; 7]) -> Palette {
    Palette { lush: c[0], dry: c[1], soil: c[2], sand: c[3], rock: c[4], shallow: c[5], deep: c[6] }
}

const LEVANT: Palette = palette([0x7C8F4A, 0xB9A462, 0x9A7350, 0xDCC592, 0xB8A88C, 0x4FA39A, 0x1E5468]);
const CRESCENT: Palette = palette([0x86964A, 0xC2A85E, 0x94694A, 0xD6BC85, 0xA8957A, 0x5E9C86, 0x2A5560]);
const ARABIA: Palette = palette([0x8E8F4E, 0xCBAE6C, 0xB07A4C, 0xE3C48C, 0xB4855F, 0x57ACA6, 0x1C5670]);
const ANATOLIA: Palette = palette([0x72864A, 0xAE9E60, 0x86664B, 0xCDB88E, 0x9C948A, 0x4F9096, 0x22495F]);
const NILE: Palette = palette([0x6F9444, 0xC4AA62, 0x6E5140, 0xE0C894, 0xC0A680, 0x6A9A7C, 0x2C5A58]);
const MAGHREB: Palette = palette([0x7E9048, 0xC0A45C, 0xA8663F, 0xDDBE86, 0xB58E6C, 0x4AA8A6, 0x1B4F6B]);
const AEGEAN: Palette = palette([0x77894C, 0xB8A66A, 0x98755A, 0xE2D3AC, 0xC4BBAA, 0x46AEB2, 0x174B70]);
const CAUCASUS: Palette = palette([0x647C4C, 0x9A935F, 0x6B5844, 0xBFB392, 0x8A8C8C, 0x4B8588, 0x1F3F55]);

impl Default for Palette {
    fn default() -> Self {
        LEVANT
    }
}

impl Palette {
    /// `None` when the climate has no palette of its own yet.
    pub fn for_climate(id: &str) -> Option<Self> {
        Some(match id {
            "levant" => LEVANT,
            "crescent" => CRESCENT,
            "arabia" => ARABIA,
            "anatolia" => ANATOLIA,
            "nile" => NILE,
            "maghreb" => MAGHREB,
            "aegean" => AEGEAN,
            "caucasus" => CAUCASUS,
            _ => return None,
        })
    }

    /// In the order `FrameParams::palette` documents.
    pub fn linear(self) -> [Vec4; 8] {
        [self.lush, self.dry, self.soil, self.sand, self.rock, self.shallow, self.deep, SNOW].map(linear)
    }
}

pub fn linear(hex: u32) -> Vec4 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::srgb_u8(r, g, b).to_linear().to_vec4()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_climate_the_simulation_rolls_has_its_own_palette() {
        let palettes: Vec<_> = saladin_sim::climate::CLIMATES
            .iter()
            .map(|climate| Palette::for_climate(climate.id).unwrap_or_else(|| panic!("{} has no palette", climate.id)))
            .collect();
        for (i, a) in palettes.iter().enumerate() {
            assert!(palettes[i + 1..].iter().all(|b| a != b));
        }
    }

    #[test]
    fn sunlit_sand_is_lighter_than_soil_and_deep_water_is_darkest() {
        let luminance = |c: Vec4| c.truncate().dot(Vec3::new(0.2126, 0.7152, 0.0722));
        for climate in saladin_sim::climate::CLIMATES {
            let c = Palette::for_climate(climate.id).unwrap().linear().map(luminance);
            assert!(c[3] > c[2] && c[7] > c[3], "{}", climate.id);
            assert!(c[..6].iter().all(|other| *other > c[6]), "{}", climate.id);
        }
    }
}
