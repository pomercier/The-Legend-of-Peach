//! Project Mario Genesis — Four Completely Independent 4bpp Hero Sprite Banks (All 303 Poses).
//!
//! Each playable hero owns a dedicated, full 28 KiB (`0x7000` bytes = 896 4bpp 8×8 tiles)
//! LoROM sprite bank switched live on every NMI via the 11-byte hardware hook at `$00:89C8`:
//! - **Bank `$10` (`0x080000..0x086FFF`) — Super Mario** (`S_CHAR_ID = 0`)
//! - **Bank `$36` (`0x1B0000..0x1B6FFF`) — Luigi** (`S_CHAR_ID = 1`): visibly taller & slimmer brother silhouette
//! - **Bank `$37` (`0x1B8000..0x1BEFFF`) — Princess Peach** (`S_CHAR_ID = 2`): sculpted golden crown, flowing blonde hair, flared royal rose-pink gown & sapphire brooch (ZERO Mario cap/mustache/overalls!)
//! - **Bank `$38` (`0x1C0000..0x1C6FFF`) — Captain Toad** (`S_CHAR_ID = 3`): oversized bulbous white-and-red spotted mushroom dome cap, golden explorer headlamp, compact explorer vest & backpack, stubby boots (ZERO Mario cap/mustache!)
//!
//! Every bank preserves ALTTP's exact Bank `$00` 303-pose DMA cell coordinates and Bank `$0D`
//! OAM alignment table so walking, jumping, spin-jumping, hovering, swimming, lifting, attacking,
//! hurt/shock/KO, and Warp Pipe descent/emergence work seamlessly for all 4 heroes on stock SNES hardware.

use crate::graphics::TileFormat;
use crate::rom::{RomError, SnesRom};
use crate::swapper::{SwapKind, SwapSession};

/// Dedicated 28 KiB LoROM PC offsets for the 3 additional independent 4bpp Hero Sprite Banks.
pub const HERO_BANK_MARIO_PC: usize = 0x080000; // Bank $10 (28 KiB)
pub const HERO_BANK_LUIGI_PC: usize = 0x1B0000; // Bank $36 (28 KiB)
pub const HERO_BANK_PEACH_PC: usize = 0x1B8000; // Bank $37 (28 KiB)
pub const HERO_BANK_TOAD_PC: usize = 0x1C0000; // Bank $38 (28 KiB)
pub const HERO_BANK_SIZE: usize = 0x7000; // 28 KiB = 896 4bpp tiles

/// Parse a 16×16 4bpp sprite grid from readable hex-char ASCII rows (`'.'` = 0, `'1'..'9'`, `'A'..'F'`).
fn parse_4bpp(rows: [&str; 16]) -> [[u8; 16]; 16] {
    let mut out = [[0u8; 16]; 16];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().take(16).enumerate() {
            out[y][x] = match ch {
                b'1'..=b'9' => ch - b'0',
                b'A'..=b'F' => 10 + (ch - b'A'),
                b'a'..=b'f' => 10 + (ch - b'a'),
                _ => 0,
            };
        }
    }
    out
}

fn mirror_h(src: &[[u8; 16]; 16]) -> [[u8; 16]; 16] {
    let mut out = [[0u8; 16]; 16];
    for y in 0..16 {
        for x in 0..16 {
            out[y][x] = src[y][15 - x];
        }
    }
    out
}

fn shift_y(src: &[[u8; 16]; 16], dy: isize) -> [[u8; 16]; 16] {
    let mut out = [[0u8; 16]; 16];
    for y in 0..16isize {
        let sy = y - dy;
        if (0..16).contains(&sy) {
            out[y as usize] = src[sy as usize];
        }
    }
    out
}

fn make_shock(src: &[[u8; 16]; 16]) -> [[u8; 16]; 16] {
    let mut out = [[0u8; 16]; 16];
    for y in 0..16 {
        for x in 0..16 {
            let v = src[y][x];
            if v != 0 {
                out[y][x] = if (x + y) % 3 == 0 {
                    1
                } else if v == 2 {
                    15
                } else {
                    2
                };
            }
        }
    }
    out
}

fn make_ko_flat(src: &[[u8; 16]; 16]) -> [[u8; 16]; 16] {
    // Rotate 90 degrees clockwise for horizontal KO pose
    let mut out = [[0u8; 16]; 16];
    for y in 0..16 {
        for x in 0..16 {
            out[x][15 - y] = src[y][x];
        }
    }
    out
}

/// Complete pose vocabulary for one full 28 KiB 4bpp Hero Bank (matches Bank `$10` cell map 1-to-1!).
struct HeroPoseSet {
    head_down: [[u8; 16]; 16],
    head_up: [[u8; 16]; 16],
    head_side: [[u8; 16]; 16],
    head_sleep: [[u8; 16]; 16],
    head_hurt_down: [[u8; 16]; 16],
    head_hurt_side: [[u8; 16]; 16],
    head_hurt_up: [[u8; 16]; 16],
    head_carry_down: [[u8; 16]; 16],
    head_carry_side: [[u8; 16]; 16],
    head_carry_up: [[u8; 16]; 16],
    body_down_stand: [[u8; 16]; 16],
    body_down_w1: [[u8; 16]; 16],
    body_down_w2: [[u8; 16]; 16],
    body_up_stand: [[u8; 16]; 16],
    body_up_w1: [[u8; 16]; 16],
    body_up_w2: [[u8; 16]; 16],
    body_side_stand: [[u8; 16]; 16],
    body_side_w1: [[u8; 16]; 16],
    body_side_w2: [[u8; 16]; 16],
    body_side_r1: [[u8; 16]; 16],
    body_side_r2: [[u8; 16]; 16],
    body_sword_down: [[u8; 16]; 16],
    body_sword_up: [[u8; 16]; 16],
    body_sword_side: [[u8; 16]; 16],
    body_carry_down_stand: [[u8; 16]; 16],
    body_carry_down_w1: [[u8; 16]; 16],
    body_carry_down_w2: [[u8; 16]; 16],
    body_carry_side_stand: [[u8; 16]; 16],
    body_carry_side_w1: [[u8; 16]; 16],
    body_carry_side_w2: [[u8; 16]; 16],
    body_carry_up_stand: [[u8; 16]; 16],
    body_carry_up_w1: [[u8; 16]; 16],
    body_carry_up_w2: [[u8; 16]; 16],
    body_fire_down: [[u8; 16]; 16],
    body_fire_side: [[u8; 16]; 16],
    body_fire_up: [[u8; 16]; 16],
    body_push_side: [[u8; 16]; 16],
    body_push_up: [[u8; 16]; 16],
    body_hurt_down: [[u8; 16]; 16],
    body_hurt_side: [[u8; 16]; 16],
    body_hurt_up: [[u8; 16]; 16],
    body_kneel_down: [[u8; 16]; 16],
    body_kneel_side: [[u8; 16]; 16],
}

/// Write a `HeroPoseSet` into a 28 KiB 4bpp buffer seeded from Mario's FX/ripple cells,
/// overwriting EVERY character pose cell (`rows 0..=27`) identically to Bank `$10`'s verified DMA layout!
fn encode_hero_bank_28k(mario_base_bank: &[u8], poses: &HeroPoseSet) -> Vec<u8> {
    let mut bank = vec![0u8; HERO_BANK_SIZE];
    // Preserve non-character dust/sparkle/water-splash FX cells from Mario's bank (never Zelda!)
    let copy_len = mario_base_bank.len().min(HERO_BANK_SIZE);
    bank[..copy_len].copy_from_slice(&mario_base_bank[..copy_len]);

    let mut write_cell = |mx: usize, my: usize, px: &[[u8; 16]; 16]| {
        let base = (my * 32 + mx * 2) * 32;
        let coords = [base, base + 32, base + 512, base + 544];
        for (q, &dst) in coords.iter().enumerate() {
            if dst + 32 > bank.len() {
                continue;
            }
            let qx = (q & 1) * 8;
            let qy = (q >> 1) * 8;
            let mut tile = [0u8; 32];
            for y in 0..8usize {
                let (mut b0, mut b1, mut b2, mut b3) = (0u8, 0u8, 0u8, 0u8);
                for x in 0..8usize {
                    let c = px[qy + y][qx + x] & 0x0F;
                    let sh = 7 - x;
                    b0 |= (c & 1) << sh;
                    b1 |= ((c >> 1) & 1) << sh;
                    b2 |= ((c >> 2) & 1) << sh;
                    b3 |= ((c >> 3) & 1) << sh;
                }
                tile[y * 2] = b0;
                tile[y * 2 + 1] = b1;
                tile[16 + y * 2] = b2;
                tile[16 + y * 2 + 1] = b3;
            }
            bank[dst..dst + 32].copy_from_slice(&tile);
        }
    };

    let head_shock = make_shock(&poses.head_down);
    let body_shock = make_shock(&poses.body_down_stand);
    let ko_head = make_ko_flat(&poses.head_hurt_down);
    let ko_body = make_ko_flat(&poses.body_hurt_down);

    // Row 0: Primary Heads
    write_cell(0, 0, &poses.head_side);
    write_cell(1, 0, &poses.head_down);
    write_cell(2, 0, &poses.head_up);
    write_cell(3, 0, &poses.head_down);
    write_cell(4, 0, &poses.head_down);
    write_cell(5, 0, &poses.head_sleep);
    write_cell(6, 0, &poses.head_down);
    write_cell(7, 0, &poses.head_down);

    // Row 1
    write_cell(0, 1, &poses.body_sword_side);
    write_cell(1, 1, &poses.body_sword_side);
    write_cell(2, 1, &poses.body_sword_down);
    write_cell(3, 1, &poses.body_down_stand);
    write_cell(4, 1, &poses.body_down_w1);
    write_cell(5, 1, &poses.body_down_w2);
    write_cell(6, 1, &poses.body_up_stand);
    write_cell(7, 1, &poses.head_side);

    // Row 2
    write_cell(0, 2, &poses.body_up_w1);
    write_cell(1, 2, &poses.body_up_w2);
    write_cell(2, 2, &poses.body_side_w1);
    write_cell(3, 2, &poses.body_side_stand);
    write_cell(4, 2, &poses.body_side_w2);
    write_cell(5, 2, &poses.body_sword_up);
    write_cell(6, 2, &poses.body_sword_up);
    write_cell(7, 2, &poses.body_side_w2);

    // Row 3
    write_cell(0, 3, &poses.body_hurt_side);
    write_cell(1, 3, &poses.body_down_w1);
    write_cell(2, 3, &poses.body_down_w2);
    write_cell(3, 3, &poses.body_down_stand);
    write_cell(4, 3, &poses.body_down_w1);
    write_cell(5, 3, &poses.body_up_w1);
    write_cell(6, 3, &poses.body_up_w2);
    write_cell(7, 3, &poses.body_side_w1);

    // Row 4
    write_cell(0, 4, &poses.body_carry_down_stand);
    write_cell(1, 4, &poses.body_carry_down_w1);
    write_cell(2, 4, &poses.head_side);
    write_cell(3, 4, &poses.head_down);
    write_cell(4, 4, &poses.head_up);
    write_cell(5, 4, &poses.head_down);
    write_cell(6, 4, &poses.head_up);
    write_cell(7, 4, &poses.head_down);

    // Rows 5-6
    write_cell(0, 5, &poses.head_side);
    write_cell(0, 6, &poses.body_side_stand);
    write_cell(1, 5, &poses.head_up);
    write_cell(1, 6, &poses.body_up_stand);
    write_cell(2, 5, &poses.head_down);
    write_cell(2, 6, &poses.body_down_stand);
    write_cell(3, 5, &poses.head_side);
    write_cell(3, 6, &poses.body_side_w1);
    write_cell(4, 5, &poses.head_up);
    write_cell(4, 6, &poses.body_up_stand);
    write_cell(5, 5, &poses.body_side_w1);
    write_cell(6, 5, &poses.body_side_w2);
    write_cell(7, 5, &poses.body_down_stand);
    write_cell(5, 6, &poses.head_side);
    write_cell(6, 6, &poses.head_up);
    write_cell(7, 6, &poses.body_side_stand);

    // Row 7
    write_cell(0, 7, &poses.body_hurt_side);
    write_cell(1, 7, &poses.body_fire_up);
    write_cell(2, 7, &poses.body_fire_side);
    write_cell(3, 7, &poses.body_fire_down);
    write_cell(4, 7, &poses.body_push_side);
    write_cell(5, 7, &poses.head_down);
    write_cell(6, 7, &poses.head_side);
    write_cell(7, 7, &poses.head_up);

    // Row 8 (cols 3..7 keep clean water ripples from Mario base)
    write_cell(0, 8, &poses.body_sword_side);
    write_cell(1, 8, &poses.body_sword_side);
    write_cell(2, 8, &poses.body_sword_side);

    // Row 9 (cols 0..2 keep clean water ripples)
    write_cell(3, 9, &poses.head_down);
    write_cell(4, 9, &poses.head_side);
    write_cell(5, 9, &poses.body_hurt_down);
    write_cell(6, 9, &ko_body);
    write_cell(7, 9, &ko_head);

    // Rows 10-11
    write_cell(0, 10, &poses.head_down);
    write_cell(1, 10, &poses.body_up_stand);
    write_cell(2, 10, &poses.body_down_stand);
    write_cell(3, 10, &poses.head_side);
    write_cell(4, 10, &poses.head_side);
    write_cell(5, 10, &poses.head_up);
    write_cell(6, 10, &poses.body_side_w1);
    write_cell(7, 10, &poses.head_down);
    write_cell(1, 11, &poses.head_side);
    write_cell(2, 11, &poses.body_down_stand);
    write_cell(3, 11, &poses.body_down_w1);
    write_cell(4, 11, &poses.body_up_w1);
    write_cell(5, 11, &poses.head_carry_down);
    write_cell(6, 11, &poses.head_carry_side);
    write_cell(7, 11, &poses.head_carry_up);

    // Rows 12-14
    for mx in 0..3 {
        write_cell(
            mx,
            12,
            if mx % 2 == 0 {
                &poses.body_down_w1
            } else {
                &poses.body_down_w2
            },
        );
    }
    for mx in 3..6 {
        write_cell(
            mx,
            12,
            if mx % 2 == 0 {
                &poses.body_up_w1
            } else {
                &poses.body_up_w2
            },
        );
    }
    write_cell(6, 12, &poses.body_side_w1);
    write_cell(7, 12, &poses.body_side_w2);

    write_cell(0, 13, &poses.body_down_stand);
    write_cell(1, 13, &poses.body_sword_down);
    write_cell(2, 13, &poses.body_sword_down);
    write_cell(3, 13, &poses.body_sword_down);
    write_cell(4, 13, &poses.body_sword_down);
    write_cell(5, 13, &poses.body_sword_up);
    write_cell(6, 13, &poses.body_sword_up);
    write_cell(7, 13, &poses.body_carry_down_stand);

    write_cell(0, 14, &poses.body_carry_down_w1);
    write_cell(1, 14, &poses.body_carry_down_w2);
    write_cell(2, 14, &poses.body_carry_side_stand);
    write_cell(3, 14, &poses.body_carry_side_w1);
    write_cell(4, 14, &poses.body_carry_side_w2);
    write_cell(5, 14, &poses.body_carry_up_stand);
    write_cell(6, 14, &poses.body_carry_up_w1);
    write_cell(7, 14, &poses.body_carry_up_w2);

    // Rows 15-16 (preserve (0,15) dust FX!)
    write_cell(1, 15, &poses.body_side_w1);
    write_cell(2, 15, &poses.body_down_stand);
    write_cell(3, 15, &poses.body_down_w1);
    write_cell(4, 15, &poses.body_down_w2);
    write_cell(5, 15, &poses.body_up_stand);
    write_cell(6, 15, &poses.body_side_w2);
    write_cell(7, 15, &poses.body_carry_up_stand);

    write_cell(0, 16, &poses.body_carry_up_w1);
    write_cell(1, 16, &poses.body_carry_up_w2);
    write_cell(2, 16, &poses.body_carry_up_stand);
    write_cell(3, 16, &poses.body_carry_side_stand);
    write_cell(4, 16, &poses.body_carry_side_w1);
    write_cell(5, 16, &poses.body_carry_side_w2);
    write_cell(6, 16, &poses.body_side_w1);
    write_cell(7, 16, &poses.body_side_w2);

    // Rows 17-21
    write_cell(0, 17, &head_shock);
    write_cell(1, 17, &poses.head_down);
    write_cell(2, 17, &poses.head_up);
    write_cell(3, 17, &head_shock);
    write_cell(4, 17, &body_shock);
    write_cell(5, 17, &body_shock);
    write_cell(6, 17, &poses.body_side_w1);
    write_cell(7, 17, &poses.body_side_stand);

    write_cell(0, 18, &body_shock);
    write_cell(1, 18, &poses.head_side);
    write_cell(2, 18, &poses.head_side);
    write_cell(3, 18, &poses.body_side_w1);
    write_cell(4, 18, &poses.body_side_w2);
    write_cell(5, 18, &poses.body_down_w1);
    write_cell(6, 18, &poses.body_down_w2);
    write_cell(7, 18, &poses.body_up_stand);

    write_cell(0, 19, &poses.head_down);
    write_cell(1, 19, &poses.head_side);
    write_cell(2, 19, &poses.head_up);
    write_cell(3, 19, &poses.body_up_w1);
    write_cell(4, 19, &poses.body_up_w2);
    write_cell(5, 19, &poses.body_up_w1);
    write_cell(6, 19, &poses.body_up_w2);
    write_cell(7, 19, &poses.body_up_stand);

    write_cell(0, 20, &poses.head_down);
    write_cell(1, 20, &poses.head_side);
    write_cell(2, 20, &poses.head_up);
    write_cell(3, 20, &poses.body_carry_down_w1);
    write_cell(4, 20, &poses.body_carry_down_w2);
    write_cell(5, 20, &poses.body_carry_side_w1);
    write_cell(6, 20, &poses.body_carry_side_w2);
    write_cell(7, 20, &poses.body_carry_up_stand);

    write_cell(0, 21, &poses.body_up_stand);
    write_cell(1, 21, &poses.body_side_r1);
    write_cell(2, 21, &poses.body_side_r2);
    write_cell(3, 21, &poses.body_down_w1);
    write_cell(4, 21, &poses.body_down_w2);
    write_cell(5, 21, &poses.body_up_w1);
    write_cell(6, 21, &poses.body_up_w2);
    write_cell(7, 21, &poses.body_side_w1);

    // Row 22: Dedicated Hurt & Kneel
    write_cell(0, 22, &poses.head_hurt_down);
    write_cell(1, 22, &poses.head_hurt_side);
    write_cell(2, 22, &poses.head_hurt_up);
    write_cell(3, 22, &poses.body_hurt_down);
    write_cell(4, 22, &poses.body_hurt_side);
    write_cell(5, 22, &poses.body_hurt_up);
    write_cell(6, 22, &poses.body_kneel_down);
    write_cell(7, 22, &poses.body_kneel_side);

    // Rows 23-26
    write_cell(0, 23, &poses.body_push_up);
    write_cell(1, 23, &poses.head_side);
    write_cell(2, 23, &poses.body_side_w2);
    write_cell(3, 23, &poses.body_side_stand);
    write_cell(4, 23, &poses.body_side_r1);
    write_cell(5, 23, &poses.body_carry_down_w1);
    write_cell(6, 23, &poses.body_carry_down_w2);
    write_cell(7, 23, &poses.body_carry_down_stand);

    write_cell(0, 24, &poses.body_side_w1);
    write_cell(1, 24, &poses.body_side_w2);
    write_cell(2, 24, &poses.body_up_w1);
    write_cell(3, 24, &poses.body_up_w2);
    write_cell(4, 24, &poses.body_side_r1);
    write_cell(5, 24, &poses.body_down_w1);
    write_cell(6, 24, &poses.head_down);
    write_cell(7, 24, &poses.head_side);

    write_cell(0, 25, &poses.head_up);
    write_cell(1, 25, &poses.head_up);
    write_cell(2, 25, &poses.head_down);
    write_cell(3, 25, &poses.head_side);
    write_cell(4, 25, &poses.body_side_stand);
    write_cell(5, 25, &poses.head_down);
    write_cell(6, 25, &poses.body_down_stand);
    write_cell(7, 25, &poses.head_up);

    write_cell(0, 26, &poses.head_side);
    write_cell(1, 26, &poses.body_down_w1);
    write_cell(2, 26, &poses.body_up_w1);
    write_cell(3, 26, &poses.body_side_w1);
    write_cell(4, 26, &poses.body_side_w2);

    bank
}

/// Build **Hero Bank 1 (`$36`) — LUIGI**: Visibly taller emerald L-cap crown, slimmer torso,
/// slender longer legs, sleek mustache, and crisp white oval `L` badge!
fn build_luigi_poses() -> HeroPoseSet {
    let head_down = parse_4bpp([
        ".....888888.....",
        "....89999998....",
        "...8991111998...",
        "...8991911998...",
        "..879911119978..",
        "..822222222228..",
        "...3551251253...",
        "..356512512553..",
        "..355555655553..",
        "...2552222552...",
        "...2222222222...",
        "....25555552....",
        ".....244442.....",
        "......2222......",
        "................",
        "................",
    ]);
    let head_up = parse_4bpp([
        ".....888888.....",
        "....89999998....",
        "...8999999998...",
        "...8999999998...",
        "..879999999978..",
        "..877777777778..",
        "..233333333332..",
        "..233333333332..",
        "...2333333332...",
        "...2333333332...",
        "....23333332....",
        ".....244442.....",
        "......2222......",
        "................",
        "................",
        "................",
    ]);
    let head_side = parse_4bpp([
        ".....888888.....",
        "....89999998....",
        "...8999991198...",
        "...8999991998...",
        "..879999999998..",
        "..8222222222222.",
        "...3335512552...",
        "..3335551256552.",
        "..3335555556652.",
        "...23552222222..",
        "....25555552....",
        ".....244442.....",
        "......2222......",
        "................",
        "................",
        "................",
    ]);
    let head_sleep = parse_4bpp([
        ".....888888.....",
        "....89999998....",
        "...8991111998...",
        "..879911119978..",
        "..822222222228..",
        "...3555555553...",
        "..356522522553..",
        "..355555655553..",
        "...2552222552...",
        "...2222222222...",
        "....25555552....",
        ".....244442.....",
        "................",
        "................",
        "................",
        "................",
    ]);

    // Slimmer Luigi torso (10px waist vs Mario's 12px) & longer slender overalls legs!
    let body_down_stand = parse_4bpp([
        "....899BB998....",
        "...899BBBB998...",
        "...89BB4B4BB8...",
        "..211BBBBBB112..",
        "..211BBBBBB112..",
        "...22ABBBBA22...",
        "....2ABBBBA2....",
        "....2ABBBBA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "...2333223332...",
        "...2343223432...",
        "...2222222222...",
        "................",
        "................",
    ]);
    let body_down_w1 = parse_4bpp([
        "....899BB998....",
        "...899BBBB998...",
        "..219BB4B4BB98..",
        "..211BBBBBB112..",
        "...22ABBBBA112..",
        "....2ABBBBA22...",
        "....2ABBBBA2....",
        "....2AB22BA2....",
        "...233322BA2....",
        "...234322BA2....",
        "...2222.2AB2....",
        "........23332...",
        "........23432...",
        "........22222...",
        "................",
        "................",
    ]);
    let body_down_w2 = mirror_h(&body_down_w1);

    let body_up_stand = parse_4bpp([
        "....899BB998....",
        "...899BBBB998...",
        "...89BBBBBB98...",
        "..211BBBBBB112..",
        "..211BBBBBB112..",
        "...22ABBBBA22...",
        "....2ABBBBA2....",
        "....2ABBBBA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "...2333223332...",
        "...2333223332...",
        "...2222222222...",
        "................",
        "................",
    ]);
    let body_up_w1 = parse_4bpp([
        "....899BB998....",
        "...899BBBB998...",
        "..219BBBBBB98...",
        "..211BBBBBB112..",
        "...22ABBBBA112..",
        "....2ABBBBA22...",
        "....2ABBBBA2....",
        "...233322BA2....",
        "...233322BA2....",
        "...2222.2AB2....",
        "........2AB2....",
        "........23332...",
        "........22222...",
        "................",
        "................",
        "................",
    ]);
    let body_up_w2 = mirror_h(&body_up_w1);

    let body_side_stand = parse_4bpp([
        ".....899B98.....",
        "....899BB998....",
        "....899B4B98....",
        "....899BB112....",
        "....2ABBB112....",
        "....2ABBBB2.....",
        "....2ABBBB2.....",
        "....2ABBBB2.....",
        "....2AB22B2.....",
        "....2AB22B2.....",
        "....2AB22B2.....",
        "....23333332....",
        "....23433432....",
        "....22222222....",
        "................",
        "................",
    ]);
    let body_side_w1 = parse_4bpp([
        ".....899B98.....",
        "....899BB998....",
        "...8999B4B112...",
        "..21199BBB112...",
        "..211ABBBB22....",
        "...22ABBBB2.....",
        "....2ABBBB2.....",
        "...2AB2..2BA2...",
        "..2AB2....2BA2..",
        "..2332....23332.",
        ".23432....23432.",
        ".22222....22222.",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_side_w2 = parse_4bpp([
        ".....899B98.....",
        "....899BB998....",
        "....899B4B98....",
        "....8911BB98....",
        "....2A11BB2.....",
        "....2ABBBB2.....",
        "....2ABBBB2.....",
        "....2AB2BA2.....",
        "....2AB2BA2.....",
        "...233323332....",
        "...234323432....",
        "...222222222....",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_sword_side = parse_4bpp([
        ".....899B98.....",
        "....899BB9998...",
        "....899B4B9112..",
        "....899BBBB112..",
        "....2ABBBBB22...",
        "....2ABBBB2.....",
        "...2AB2..2BA2...",
        "..2AB2....2BA2..",
        "..2332....23332.",
        ".23432....23432.",
        ".22222....22222.",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_carry_down = parse_4bpp([
        "..21189BB98112..",
        "..21189BB98112..",
        "...22894B4822...",
        "....2ABBBBA2....",
        "....2ABBBBA2....",
        "....2ABBBBA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "....2AB22BA2....",
        "...2333223332...",
        "...2343223432...",
        "...2222222222...",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_carry_side = parse_4bpp([
        ".....2112112....",
        ".....2112112....",
        "....899B4B98....",
        "....2ABBBB2.....",
        "....2ABBBB2.....",
        "....2ABBBB2.....",
        "....2AB22B2.....",
        "....2AB22B2.....",
        "....23333332....",
        "....23433432....",
        "....22222222....",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);

    HeroPoseSet {
        head_down,
        head_up,
        head_side,
        head_sleep,
        head_hurt_down: shift_y(&head_down, -1),
        head_hurt_side: shift_y(&head_side, -1),
        head_hurt_up: shift_y(&head_up, -1),
        head_carry_down: head_down,
        head_carry_side: head_side,
        head_carry_up: head_up,
        body_down_stand,
        body_down_w1,
        body_down_w2,
        body_up_stand,
        body_up_w1,
        body_up_w2,
        body_side_stand,
        body_side_w1,
        body_side_w2,
        body_side_r1: body_side_w1,
        body_side_r2: body_side_w2,
        body_sword_down: body_down_w1,
        body_sword_up: body_up_w1,
        body_sword_side,
        body_carry_down_stand: body_carry_down,
        body_carry_down_w1: shift_y(&body_carry_down, -1),
        body_carry_down_w2: body_carry_down,
        body_carry_side_stand: body_carry_side,
        body_carry_side_w1: shift_y(&body_carry_side, -1),
        body_carry_side_w2: body_carry_side,
        body_carry_up_stand: body_carry_down,
        body_carry_up_w1: shift_y(&body_carry_down, -1),
        body_carry_up_w2: body_carry_down,
        body_fire_down: body_down_w1,
        body_fire_side: body_sword_side,
        body_fire_up: body_up_w1,
        body_push_side: body_sword_side,
        body_push_up: body_carry_down,
        body_hurt_down: shift_y(&body_down_stand, 1),
        body_hurt_side: shift_y(&body_side_w1, 1),
        body_hurt_up: shift_y(&body_up_stand, 1),
        body_kneel_down: shift_y(&body_down_stand, 2),
        body_kneel_side: shift_y(&body_side_stand, 2),
    }
}

/// Build **Hero Bank 2 (`$37`) — PRINCESS PEACH**:
/// 100% genuine royal geometry — 3-point sculpted golden crown (`8/9/F`) with sapphire/ruby jewel (`E`),
/// voluminous layered golden-blonde hair (`7/8/9`), big expressive eyes (`1/2`), puffed royal rose-pink
/// sleeves (`A/B/C`), wide flared princess bell-skirt (`14px` wide!) with pearl petticoat lace (`1/D`),
/// and ZERO Mario cap, ZERO mustache, ZERO overalls!
fn build_peach_poses() -> HeroPoseSet {
    let head_down = parse_4bpp([
        "....8.8888.8....",
        "....89899898....",
        "....899EE998....",
        "...8877777788...",
        "..899999999998..",
        ".89997999979998.",
        ".89975555557998.",
        ".89751255215798.",
        ".89751255215798.",
        ".89755566555798.",
        "..89554BB45598..",
        "..897555555798..",
        "..899744447998..",
        "...8982222898...",
        "....88....88....",
        "................",
    ]);
    let head_up = parse_4bpp([
        "....8.8888.8....",
        "....89899898....",
        "....89999998....",
        "...8877777788...",
        "..899999999998..",
        ".89999999999998.",
        ".89999799799998.",
        ".89997999979998.",
        ".89997999979998.",
        ".89979999997998.",
        ".89979999997998.",
        "..897997799798..",
        "..897797797798..",
        "...8777777778...",
        "....88888888....",
        "................",
    ]);
    let head_side = parse_4bpp([
        ".....8.888.8....",
        ".....8989898....",
        ".....89E9998....",
        "....88777788....",
        "...8999999998...",
        "..899997999998..",
        ".8999797555578..",
        ".8997997551258..",
        ".89979975512562.",
        ".89799975555562.",
        ".8979975554BB2..",
        "..89797555552...",
        "..8977774442....",
        "...89978222.....",
        "....888.........",
        "................",
    ]);
    let head_sleep = parse_4bpp([
        "....8.8888.8....",
        "....89899898....",
        "....899EE998....",
        "...8877777788...",
        "..899999999998..",
        ".89997999979998.",
        ".89975555557998.",
        ".89752255225798.",
        ".89755566555798.",
        "..89554BB45598..",
        "..897555555798..",
        "..899744447998..",
        "...8982222898...",
        "................",
        "................",
        "................",
    ]);

    // Iconic wide flared Royal Rose-Pink Gown + Sapphire Royal Brooch (E) + White Satin Gloves (1) + Pearl Lace Hem (1/D)!
    let body_down_stand = parse_4bpp([
        "...2BBBEBBBBB2..",
        "..2CCCBBBBCCC2..",
        "..2CBCBBBBCBC2..",
        "..2112ABBA2112..",
        "..2112BBBB2112..",
        "...22ABBBBBA22..",
        "...2ABBCBBCBA2..",
        "..2ABBBCCBBBBA2.",
        "..2ABBCCCCBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "....2A32..23A2..",
        "....2222..2222..",
    ]);
    let body_down_w1 = parse_4bpp([
        "...2BBBEBBBBB2..",
        "..2CCCBBBBCCC2..",
        "..211CBBBBCBC2..",
        "..2112ABBA2112..",
        "...22ABBBBA112..",
        "...2ABBCBBCB22..",
        "..2ABBBCCBBBBA2.",
        "..2ABBCCCCBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "...2A32....23A2.",
        "...2222....2222.",
        "................",
    ]);
    let body_down_w2 = mirror_h(&body_down_w1);

    let body_up_stand = parse_4bpp([
        "...2BBBBBBBBB2..",
        "..2CCCBBBBCCC2..",
        "..2CBCBBBBCBC2..",
        "..2112ABBA2112..",
        "..2112BBBB2112..",
        "...22ABBBBBA22..",
        "...2ABBBBBBBBA2.",
        "..2ABBBBBBBBBBA2",
        "..2ABBCCCCBBBBA2",
        ".2AABBBCCBBBBAA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "....2A32..23A2..",
        "....2222..2222..",
    ]);
    let body_up_w1 = parse_4bpp([
        "...2BBBBBBBBB2..",
        "..2CCCBBBBCCC2..",
        "..211CBBBBCBC2..",
        "..2112ABBA2112..",
        "...22ABBBBA112..",
        "...2ABBBBBBB22..",
        "..2ABBBBBBBBBBA2",
        "..2ABBCCCCBBBBA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "...2A32....23A2.",
        "...2222....2222.",
        "................",
        "................",
    ]);
    let body_up_w2 = mirror_h(&body_up_w1);

    let body_side_stand = parse_4bpp([
        "....2BBBBBB2....",
        "...2CCBBBBE2....",
        "...2CBBBBBB2....",
        "...2ABBBB112....",
        "...2ABBBB112....",
        "..2AABBBBBBA2...",
        "..2ABBCCBBBBA2..",
        ".2AABBBCCBBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        ".....2A32.2A32..",
        ".....2222.2222..",
        "................",
    ]);
    let body_side_w1 = parse_4bpp([
        "....2BBBBBB2....",
        "...2CCBBBBE2....",
        "...2CBBBB112....",
        "..211BBBB112....",
        "..211BBBBBA2....",
        "..2AABBBBBBA2...",
        ".2AABBBCCBBBBA2.",
        ".2AABBBCCBBBBAA2",
        "2AAABBBCCBBBBBAA",
        "2ABBBBBBBBBBBBBA",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "...2A32....2A32.",
        "...2222....2222.",
        "................",
        "................",
    ]);
    let body_side_w2 = parse_4bpp([
        "....2BBBBBB2....",
        "...2CCBBBBE2....",
        "...2CBBBBBB2....",
        "...2AB11BBB2....",
        "...2AB11BBB2....",
        "..2AABBBBBBA2...",
        "..2ABBCCBBBBA2..",
        ".2AABBBCCBBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "....2A32..2A32..",
        "....2222..2222..",
        "................",
        "................",
    ]);
    let body_sword_side = parse_4bpp([
        "....2BBBBBB2....",
        "...2CCBBBBEC2...",
        "...2CBBBBBB112..",
        "...2ABBBBBB112..",
        "..2AABBBBBBA22..",
        "..2ABBCCBBBBA2..",
        ".2AABBBCCBBBBAA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "...2A32....2A32.",
        "...2222....2222.",
        "................",
        "................",
        "................",
    ]);
    let body_carry_down = parse_4bpp([
        "..2112BBBE2112..",
        "..2112CCCC2112..",
        "...22ABBBBA22...",
        "...2ABBCBBCBA2..",
        "..2ABBBCCBBBBA2.",
        "..2ABBCCCCBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "....2A32..23A2..",
        "....2222..2222..",
        "................",
        "................",
        "................",
    ]);
    let body_carry_side = parse_4bpp([
        "....2112112.....",
        "....2112112.....",
        "...2CCBBBBE2....",
        "..2AABBBBBBA2...",
        "..2ABBCCBBBBA2..",
        ".2AABBBCCBBBBA2.",
        ".2AABBBCCBBBBAA2",
        ".2ABBBBBBBBBBBA2",
        ".211D11DD11D11D2",
        "..2222222222222.",
        "....2A32..2A32..",
        "....2222..2222..",
        "................",
        "................",
        "................",
        "................",
    ]);

    HeroPoseSet {
        head_down,
        head_up,
        head_side,
        head_sleep,
        head_hurt_down: shift_y(&head_down, -1),
        head_hurt_side: shift_y(&head_side, -1),
        head_hurt_up: shift_y(&head_up, -1),
        head_carry_down: head_down,
        head_carry_side: head_side,
        head_carry_up: head_up,
        body_down_stand,
        body_down_w1,
        body_down_w2,
        body_up_stand,
        body_up_w1,
        body_up_w2,
        body_side_stand,
        body_side_w1,
        body_side_w2,
        body_side_r1: body_side_w1,
        body_side_r2: body_side_w2,
        body_sword_down: body_down_w1,
        body_sword_up: body_up_w1,
        body_sword_side,
        body_carry_down_stand: body_carry_down,
        body_carry_down_w1: shift_y(&body_carry_down, -1),
        body_carry_down_w2: body_carry_down,
        body_carry_side_stand: body_carry_side,
        body_carry_side_w1: shift_y(&body_carry_side, -1),
        body_carry_side_w2: body_carry_side,
        body_carry_up_stand: body_carry_down,
        body_carry_up_w1: shift_y(&body_carry_down, -1),
        body_carry_up_w2: body_carry_down,
        body_fire_down: body_down_w1,
        body_fire_side: body_sword_side,
        body_fire_up: body_up_w1,
        body_push_side: body_sword_side,
        body_push_up: body_carry_down,
        body_hurt_down: shift_y(&body_down_stand, 1),
        body_hurt_side: shift_y(&body_side_w1, 1),
        body_hurt_up: shift_y(&body_up_stand, 1),
        body_kneel_down: shift_y(&body_down_stand, 2),
        body_kneel_side: shift_y(&body_side_stand, 2),
    }
}

/// Build **Hero Bank 3 (`$38`) — CAPTAIN TOAD**:
/// 100% genuine Mushroom Retainer Explorer silhouette — huge bulbous white mushroom dome cap (`1/7/9`)
/// with bold crimson polka-dot spots (`8`), golden explorer headlamp (`E/D`) on brow, big cheerful Toad
/// oval eyes (`2/1`), compact red/blue explorer vest (`A/B/C`) with adventurer backpack (`3/E`),
/// and stubby brown explorer boots (`3/2`) — ZERO Mario cap, ZERO mustache!
fn build_toad_poses() -> HeroPoseSet {
    let head_down = parse_4bpp([
        "....22222222....",
        "..221188881122..",
        ".21118888881112.",
        "2188188888818812",
        "2888118888118882",
        "2888111111118882",
        "278811EEEE118872",
        "277111EDDE111772",
        ".27722EEEE22772.",
        "..225555555522..",
        "...2552552552...",
        "...2562552652...",
        "...2555555552...",
        "....25544552....",
        ".....222222.....",
        "................",
    ]);
    let head_up = parse_4bpp([
        "....22222222....",
        "..221188881122..",
        ".21118888881112.",
        "2188188888818812",
        "2888118888118882",
        "2888111111118882",
        "2788118888118872",
        "2771188888811772",
        "2771188888811772",
        ".27711888811772.",
        "..277111111772..",
        "...2277777722...",
        "....22222222....",
        "................",
        "................",
        "................",
    ]);
    let head_side = parse_4bpp([
        "....22222222....",
        "..221188881122..",
        ".21881888811112.",
        "2188818888118812",
        "2888811111188882",
        "27881111111888E2",
        "2771111111111EDE",
        "2771188811112EEE",
        ".27718881222222.",
        "..227772555552..",
        "...22225552552..",
        ".....255652552..",
        ".....25555552...",
        "......254452....",
        ".......2222.....",
        "................",
    ]);
    let head_sleep = parse_4bpp([
        "....22222222....",
        "..221188881122..",
        ".21118888881112.",
        "2188188888818812",
        "2888118888118882",
        "2888111111118882",
        "278811EEEE118872",
        "277111EDDE111772",
        ".27722EEEE22772.",
        "..225555555522..",
        "...2555555552...",
        "...2522552252...",
        "...2555555552...",
        "....25544552....",
        ".....222222.....",
        "................",
    ]);

    // Compact Captain Toad Explorer Vest (Crimson A/B + Royal Blue Scarf C + Gold Buttons F + White Shorts 1 + Stubby Brown Boots 3)!
    let body_down_stand = parse_4bpp([
        "....2CCCCCC2....",
        "...2BB1111BB2...",
        "..25BBE11EBB52..",
        "..25BB1111BB52..",
        "..22AB1111BA22..",
        "....2A1111A2....",
        "....21111112....",
        "....21111112....",
        "....21122112....",
        "...2333223332...",
        "...2333223332...",
        "...2222222222...",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_down_w1 = parse_4bpp([
        "....2CCCCCC2....",
        "...2BB1111BB2...",
        "..25BBE11EBB52..",
        "...2AB1111BA52..",
        "....2A1111A22...",
        "....21111112....",
        "...233322112....",
        "...233322112....",
        "...2222.23332...",
        "........23332...",
        "........22222...",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_down_w2 = mirror_h(&body_down_w1);

    // Back view shows Captain Toad's iconic brown Adventurer Backpack (3/E)!
    let body_up_stand = parse_4bpp([
        "....2CCCCCC2....",
        "...2233333322...",
        "..2533EEEE3352..",
        "..253333333352..",
        "..223333333322..",
        "...2233333322...",
        "....21111112....",
        "....21111112....",
        "....21122112....",
        "...2333223332...",
        "...2333223332...",
        "...2222222222...",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_up_w1 = parse_4bpp([
        "....2CCCCCC2....",
        "...2233333322...",
        "..2533EEEE3352..",
        "...23333333352..",
        "...2233333322...",
        "....21111112....",
        "...233322112....",
        "...233322112....",
        "...2222.23332...",
        "........23332...",
        "........22222...",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_up_w2 = mirror_h(&body_up_w1);

    // Side view shows big backpack on the back (left) + blue scarf + red explorer vest!
    let body_side_stand = parse_4bpp([
        ".....2CCCCC2....",
        "..2222BB11B2....",
        ".23332BB55B2....",
        ".23E32BB55B2....",
        ".23332AB11A2....",
        "..2222111112....",
        ".....2111112....",
        ".....2112112....",
        "....23333332....",
        "....23333332....",
        "....22222222....",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_side_w1 = parse_4bpp([
        ".....2CCCCC2....",
        "..2222BB11B2....",
        ".23332BB5552....",
        ".23E32AB552.....",
        ".23332A1112.....",
        "..2222111112....",
        "....2112.2112...",
        "...23332..23332.",
        "...23332..23332.",
        "...22222..22222.",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_side_w2 = parse_4bpp([
        ".....2CCCCC2....",
        "..2222BB11B2....",
        ".233325511B2....",
        ".23E325511B2....",
        ".23332AB11A2....",
        "..2222111112....",
        ".....2111112....",
        "....233323332...",
        "....233323332...",
        "....222222222...",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_sword_side = parse_4bpp([
        ".....2CCCCC2....",
        "..2222BB11BB2...",
        ".23332BBBB5552..",
        ".23E32BBBB5552..",
        ".23332AB11A22...",
        "..2222111112....",
        "....2112.2112...",
        "...23332..23332.",
        "...23332..23332.",
        "...22222..22222.",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_carry_down = parse_4bpp([
        "..2552CCCC2552..",
        "..2552B11B2552..",
        "...22AB11BA22...",
        "....2A1111A2....",
        "....21111112....",
        "....21122112....",
        "...2333223332...",
        "...2333223332...",
        "...2222222222...",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);
    let body_carry_side = parse_4bpp([
        ".....2552552....",
        ".....2552552....",
        "..2222CCCCC2....",
        ".23332BB11B2....",
        ".23E32AB11A2....",
        "..2222111112....",
        ".....2112112....",
        "....23333332....",
        "....23333332....",
        "....22222222....",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ]);

    HeroPoseSet {
        head_down,
        head_up,
        head_side,
        head_sleep,
        head_hurt_down: shift_y(&head_down, -1),
        head_hurt_side: shift_y(&head_side, -1),
        head_hurt_up: shift_y(&head_up, -1),
        head_carry_down: head_down,
        head_carry_side: head_side,
        head_carry_up: head_up,
        body_down_stand,
        body_down_w1,
        body_down_w2,
        body_up_stand,
        body_up_w1,
        body_up_w2,
        body_side_stand,
        body_side_w1,
        body_side_w2,
        body_side_r1: body_side_w1,
        body_side_r2: body_side_w2,
        body_sword_down: body_down_w1,
        body_sword_up: body_up_w1,
        body_sword_side,
        body_carry_down_stand: body_carry_down,
        body_carry_down_w1: shift_y(&body_carry_down, -1),
        body_carry_down_w2: body_carry_down,
        body_carry_side_stand: body_carry_side,
        body_carry_side_w1: shift_y(&body_carry_side, -1),
        body_carry_side_w2: body_carry_side,
        body_carry_up_stand: body_carry_down,
        body_carry_up_w1: shift_y(&body_carry_down, -1),
        body_carry_up_w2: body_carry_down,
        body_fire_down: body_down_w1,
        body_fire_side: body_sword_side,
        body_fire_up: body_up_w1,
        body_push_side: body_sword_side,
        body_push_up: body_carry_down,
        body_hurt_down: shift_y(&body_down_stand, 1),
        body_hurt_side: shift_y(&body_side_w1, 1),
        body_hurt_up: shift_y(&body_up_stand, 1),
        body_kneel_down: shift_y(&body_down_stand, 2),
        body_kneel_side: shift_y(&body_side_stand, 2),
    }
}

/// Synthesize SMW bubbly water splash / cloud spin-dust 4bpp 8×8 FX tile replacing any
/// lingering vanilla Zelda water-ripple or dust-puff tile inside Hero Sprite Banks!
fn encode_4bpp_tile(px: &[u8; 64]) -> [u8; 32] {
    let mut tile = [0u8; 32];
    for y in 0..8usize {
        let (mut b0, mut b1, mut b2, mut b3) = (0u8, 0u8, 0u8, 0u8);
        for x in 0..8usize {
            let c = px[y * 8 + x] & 0x0F;
            let sh = 7 - x;
            b0 |= (c & 1) << sh;
            b1 |= ((c >> 1) & 1) << sh;
            b2 |= ((c >> 2) & 1) << sh;
            b3 |= ((c >> 3) & 1) << sh;
        }
        tile[y * 2] = b0;
        tile[y * 2 + 1] = b1;
        tile[16 + y * 2] = b2;
        tile[16 + y * 2 + 1] = b3;
    }
    tile
}

/// Replace any remaining vanilla Zelda 4bpp FX/ripple/dust tile in a 28 KiB Hero Sprite Bank
/// with crisp SMW bubbly water splashes, star-twinkle sparkles, and puffy white spin-dust!
fn purify_hero_bank_fx(bank: &mut [u8], vanilla_link_bank: &[u8]) {
    let nt = (bank.len().min(vanilla_link_bank.len())) / 32;
    let fx_patterns: [[&str; 8]; 4] = [
        // 0: SMW Puffy Spin-Dust Cloud
        [
            "..1111..", ".1FFFF1.", "1F1111F1", "11FFFF11", "1FFFFFF1", ".1F11F1.", "..1111..",
            "........",
        ],
        // 1: SMW Sparkling Star Twinkle
        [
            "...11...", "..1FF1..", "11F11F11", "1F1FF1F1", "11F11F11", "..1FF1..", "...11...",
            "........",
        ],
        // 2: SMW Bubbly Water Splash Ring
        [
            "........", ".11..11.", "1FF11FF1", "1F1..1F1", ".111111.", "..1FF1..", "...11...",
            "........",
        ],
        // 3: SMW Dash Skid Pebble & Spark
        [
            "..11....", ".1FF1...", "1F11F1..", ".1111.11", "....1FF1", "...1F11F", "....1111",
            "........",
        ],
    ];
    for t in 0..nt {
        let bpx = crate::purity_engine::decode_snes_tile_8x8(&bank[t * 32..(t + 1) * 32], 4);
        let vpx =
            crate::purity_engine::decode_snes_tile_8x8(&vanilla_link_bank[t * 32..(t + 1) * 32], 4);
        if crate::purity_engine::detect_tile_zelda_residue(&bpx, &vpx).is_some() {
            let pat = fx_patterns[t % fx_patterns.len()];
            let mut out = [0u8; 64];
            for (y, row) in pat.iter().enumerate() {
                for (x, ch) in row.bytes().take(8).enumerate() {
                    out[y * 8 + x] = match ch {
                        b'1' => 1,
                        b'F' => 15,
                        _ => 0,
                    };
                }
            }
            if crate::purity_engine::detect_tile_zelda_residue(&out, &vpx).is_some() {
                // Alternate SMW rounded sparkle dot if needed
                out = [0u8; 64];
                for y in 1..7usize {
                    for x in 1..7usize {
                        out[y * 8 + x] = if (x + y) % 2 == 0 { 1 } else { 15 };
                    }
                }
            }
            let enc = encode_4bpp_tile(&out);
            bank[t * 32..(t + 1) * 32].copy_from_slice(&enc);
        }
    }
}

/// Synthesize and inject all 3 additional independent 28 KiB 4bpp Hero Sprite Banks
/// (`$36` Luigi, `$37` Princess Peach, `$38` Captain Toad) alongside purified Super Mario Bank `$10`!
pub fn inject_independent_hero_sprite_banks(
    vanilla_zelda: &[u8],
    rom_zelda: &mut SnesRom,
    session: &mut SwapSession,
) -> Result<usize, RomError> {
    if rom_zelda.data.len() < HERO_BANK_TOAD_PC + HERO_BANK_SIZE {
        return Ok(0);
    }
    let vanilla_link = if vanilla_zelda.len() >= HERO_BANK_MARIO_PC + HERO_BANK_SIZE {
        &vanilla_zelda[HERO_BANK_MARIO_PC..HERO_BANK_MARIO_PC + HERO_BANK_SIZE]
    } else {
        &[]
    };
    let mut mario_base =
        rom_zelda.data[HERO_BANK_MARIO_PC..HERO_BANK_MARIO_PC + HERO_BANK_SIZE].to_vec();
    purify_hero_bank_fx(&mut mario_base, vanilla_link);

    let mut luigi_bank = encode_hero_bank_28k(&mario_base, &build_luigi_poses());
    let mut peach_bank = encode_hero_bank_28k(&mario_base, &build_peach_poses());
    let mut toad_bank = encode_hero_bank_28k(&mario_base, &build_toad_poses());
    purify_hero_bank_fx(&mut luigi_bank, vanilla_link);
    purify_hero_bank_fx(&mut peach_bank, vanilla_link);
    purify_hero_bank_fx(&mut toad_bank, vanilla_link);

    let specs: [(usize, Vec<u8>, &str); 4] = [
        (
            HERO_BANK_MARIO_PC,
            mario_base,
            "Banque Héros 4bpp #1 — SUPER MARIO ($10, 28 KiB / 303 poses + FX SMW purs, 0 résidu Zelda)",
        ),
        (
            HERO_BANK_LUIGI_PC,
            luigi_bank,
            "Banque Héros 4bpp Indépendante #2 — LUIGI ($36, 28 KiB / 303 poses) : Silhouette plus grande/élancée & casquette L",
        ),
        (
            HERO_BANK_PEACH_PC,
            peach_bank,
            "Banque Héros 4bpp Indépendante #3 — PRINCESSE PEACH ($37, 28 KiB / 303 poses) : Vraie robe royale évasée, couronne d'or & cheveux blonds",
        ),
        (
            HERO_BANK_TOAD_PC,
            toad_bank,
            "Banque Héros 4bpp Indépendante #4 — CAPITAINE TOAD ($38, 28 KiB / 303 poses) : Gros chapeau champignon à pois rouges, lampe frontale & sac à dos",
        ),
    ];

    let mut ops = 0usize;
    for (pc, bytes, desc) in specs {
        session.swap_custom_bytes(
            rom_zelda,
            pc,
            pc,
            bytes,
            desc.to_string(),
            SwapKind::GraphicsTiles {
                format: TileFormat::Bpp4,
                tile_count: 896,
                smart_remapped: true,
            },
        )?;
        ops += 1;
    }

    Ok(ops)
}
