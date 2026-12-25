//! The colours of blocks on maps. The server says which number a block state has
//! (`map_color` of its `block_state_info`), this module what that number looks like.

/// The colours from number 1 on, as the format of map files is publicly described. Number 0 is
/// what one can look through.
const COLORS: [u32; 61] = [
    0x7f_b238, 0xf7_e9a3, 0xc7_c7c7, 0xff_0000, 0xa0_a0ff, 0xa7_a7a7, 0x00_7c00, 0xff_ffff,
    0xa4_a8b8, 0x97_6d4d, 0x70_7070, 0x40_40ff, 0x8f_7748, 0xff_fcf5, 0xd8_7f33, 0xb2_4cd8,
    0x66_99d8, 0xe5_e533, 0x7f_cc19, 0xf2_7fa5, 0x4c_4c4c, 0x99_9999, 0x4c_7f99, 0x7f_3fb2,
    0x33_4cb2, 0x66_4c33, 0x66_7f33, 0x99_3333, 0x19_1919, 0xfa_ee4d, 0x5c_dbd5, 0x4a_80ff,
    0x00_d93a, 0x81_5631, 0x70_0200, 0xd1_b1a1, 0x9f_5224, 0x95_576c, 0x70_6c8a, 0xba_8524,
    0x67_7535, 0xa0_4d4e, 0x39_2923, 0x87_6b62, 0x57_5c5c, 0x7a_4958, 0x4c_3e5c, 0x4c_3223,
    0x4c_522a, 0x8e_3c2e, 0x25_1610, 0xbd_3031, 0x94_3f61, 0x5c_191d, 0x16_7e86, 0x3a_8e8c,
    0x56_2c3e, 0x14_b485, 0x64_6464, 0xd8_af93, 0x7f_a796,
];

/// Number of water.
pub const WATER: u32 = 12;

/// The colour of a number as red, green and blue; `None` for 0, which is nothing on a map, and for
/// numbers there are not.
///
/// ```
/// use soulkit::map_color;
///
/// assert_eq!(map_color::of(map_color::WATER), Some([0x40, 0x40, 0xff]));
/// assert_eq!(map_color::of(0), None);
/// assert_eq!(map_color::of(62), None);
/// ```
pub fn of(number: u32) -> Option<[u8; 3]> {
    let place = usize::try_from(number).ok()?.checked_sub(1)?;
    let [_, red, green, blue] = COLORS.get(place)?.to_be_bytes();
    Some([red, green, blue])
}
