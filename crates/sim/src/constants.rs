use crate::math::Fx;

/// World is a square of `WORLD_SIZE` tiles.
pub const WORLD_SIZE: i32 = 384;

pub const ECONOMY_DT: Fx = crate::fx!("2");

/// Buildings must rise within this range of an existing own building — towns
/// grow outward instead of teleporting structures across the map.
pub const TOWN_RADIUS: Fx = crate::fx!("28");

/// Builders past this add nothing — a foundation only has so many edges.
pub const MAX_BUILDERS: i32 = 8;
/// Work rate in hundredths per builder count (index == builders, clamped to
/// MAX_BUILDERS). A table, so the diminishing-returns curve never costs an
/// `fx_sqrt` in a per-tick loop.
pub const BUILDER_RATE: [i32; 9] = [0, 100, 175, 235, 285, 325, 355, 375, 385];

// Farms. Soil sets how big a harvest is and labour how fast it comes in; the
// season itself is `farming.rs`.
pub const FARM_MIN_FERTILITY: Fx = crate::fx!("0.11");
/// Standing crop the poorest ground that clears the gate carries, and what the
/// richest carries.
pub const FARM_CAP_MIN: i32 = 55;
pub const FARM_CAP_MAX: i32 = 190;
/// Soil at or above this carries a full harvest. Measured p99 fertility is
/// 0.44-0.56 and the world maximum 0.60-0.74, so pinning higher would spend most
/// of the range on ground no seed grows.
pub const FARM_SOIL_RICH: Fx = crate::fx!("0.60");
/// Seconds ONE pair of hands takes to bring a full field in from bare furrows.
pub const FARM_TEND_TIME: Fx = crate::fx!("60");
/// Rain-fed growth per economy tick on a field nobody is working — slow, but a
/// neglected farm is never worthless and never deleted.
pub const FARM_REGEN_IDLE: i32 = 1;
/// A new field is sown at `cap / this`, so the first season pays back fast
/// without handing over a free harvest the moment the plot is finished.
pub const FARM_SOW_DIVISOR: i32 = 4;
/// Standing crop lost per economy tick once it lodges, as `cap / this` rounded
/// UP: 60 to 100 s from a full field to a bare one whatever the soil,
/// salvageable at any point along it.
pub const FARM_LODGE_DIVISOR: i32 = 50;
/// Economy ticks a ripe crop may stand uncut before it starts to lodge
/// (30 x 2 s = 60 s of grace, then a slow visible bleed).
pub const FARM_RIPE_GRACE: i32 = 30;
