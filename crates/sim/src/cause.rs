use crate::enums::u8_enum;

/// Everyone starts here, in tenths; at zero a host dissolves.
pub const CAUSE_START: i32 = 10_000;
/// Falling below each of these brings an offer of help.
pub const CAUSE_CALLS: [i32; 3] = [7_500, 5_000, 2_500];
pub const CALL_TICKS: u64 = 45 * 20;

u8_enum!(Call {
    Fleet = 0, Loan = 1, Masons = 2, Vow = 3, Pilgrims = 4,
    Emirs = 5, WaterTrain = 6, Guides = 7, Fidais = 8, Alms = 9,
} default Fleet);

u8_enum!(Grant { Demesne = 0, Fief = 1, Endowment = 2 } default Demesne);

u8_enum!(Moment { KeepTwo = 0, HolyCity = 1, KeepThree = 2 } default KeepTwo);

u8_enum!(Choice { First = 0, Second = 1 } default First);
