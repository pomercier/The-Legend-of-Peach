//! Super Mario World Total World Conversion: Toad Town NPCs, Full SMW Bestiary,
//! and Mushroom Kingdom / Dark World / Bowser's Castle Tilesets (v13).
//!
//! Uses exact unshifted ALTTP GFX table indices (`raw_idx = bg_id` for BG sheets `0x00..=0x72`,
//! `raw_idx = 0x73 + sp_id` for Sprite sheets) via `patch_alttp_raw_sheet_pub`, keeping
//! `0x08A000..0x08A2FF` and `0x100000..0x117FFF` 100% untouched and staying strictly within
//! 32 KB LoROM bank boundaries in Banks `$23..$3F`.

use crate::mixer::{
    flip_h_16x16_pub, load_smw_3bpp_sheet, patch_alttp_raw_sheet_pub, read_3bpp_16x16,
    remap_16x16_pub, write_3bpp_16x16_pub, write_3bpp_8x8_pub,
};
use crate::rom::{RomError, SnesRom};
use crate::swapper::SwapSession;

// =============================================================================
// MINI 3BPP CANVAS HELPER (16x16 & 32x32)
// =============================================================================

struct Grid {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Grid {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![0u8; w * h],
        }
    }
    #[inline]
    fn set(&mut self, x: isize, y: isize, c: u8) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[(y as usize) * self.w + (x as usize)] = c & 7;
        }
    }
    fn rect(&mut self, x0: isize, y0: isize, w: isize, h: isize, c: u8) {
        for y in y0..(y0 + h) {
            for x in x0..(x0 + w) {
                self.set(x, y, c);
            }
        }
    }
    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: u8) {
        for y in ((cy - ry - 1.0).floor() as isize)..=((cy + ry + 1.0).ceil() as isize) {
            for x in ((cx - rx - 1.0).floor() as isize)..=((cx + rx + 1.0).ceil() as isize) {
                let dx = (x as f32 + 0.5 - cx) / rx;
                let dy = (y as f32 + 0.5 - cy) / ry;
                if dx * dx + dy * dy <= 1.0 {
                    self.set(x, y, c);
                }
            }
        }
    }
    fn ellipse_o(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, fill: u8, b: u8) {
        self.ellipse(cx, cy, rx, ry, b);
        if rx > 1.2 && ry > 1.2 {
            self.ellipse(cx, cy, rx - 1.1, ry - 1.1, fill);
        }
    }
    fn tri(&mut self, x0: isize, y0: isize, x1: isize, y1: isize, x2: isize, y2: isize, c: u8) {
        let edge = |ax: isize, ay: isize, bx: isize, by: isize, px: isize, py: isize| {
            (px - ax) * (by - ay) - (py - ay) * (bx - ax)
        };
        for y in y0.min(y1).min(y2)..=y0.max(y1).max(y2) {
            for x in x0.min(x1).min(x2)..=x0.max(x1).max(x2) {
                let e0 = edge(x0, y0, x1, y1, x, y);
                let e1 = edge(x1, y1, x2, y2, x, y);
                let e2 = edge(x2, y2, x0, y0, x, y);
                if (e0 >= 0 && e1 >= 0 && e2 >= 0) || (e0 <= 0 && e1 <= 0 && e2 <= 0) {
                    self.set(x, y, c);
                }
            }
        }
    }
    fn outline(&mut self, col: u8) {
        let orig = self.px.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                if orig[y * self.w + x] != 0 {
                    continue;
                }
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < self.w && (ny as usize) < self.h {
                        let v = orig[(ny as usize) * self.w + (nx as usize)];
                        if v != 0 && v != col {
                            self.px[y * self.w + x] = col;
                            break;
                        }
                    }
                }
            }
        }
    }
    fn to_16x16(&self) -> [[u8; 16]; 16] {
        let mut out = [[0u8; 16]; 16];
        for y in 0..16.min(self.h) {
            for x in 0..16.min(self.w) {
                out[y][x] = self.px[y * self.w + x];
            }
        }
        out
    }
    fn slice_16x16(&self, ox: usize, oy: usize) -> [[u8; 16]; 16] {
        let mut out = [[0u8; 16]; 16];
        for y in 0..16 {
            for x in 0..16 {
                if ox + x < self.w && oy + y < self.h {
                    out[y][x] = self.px[(oy + y) * self.w + (ox + x)];
                }
            }
        }
        out
    }
}

/// Standard SMW -> ALTTP 3bpp Sprite LUT (universal across Pal 1 Red, Pal 3 Blue, Pal 4/6 Green/Gold):
/// SMW: 0=trans, 1=white, 2=outline, 3=light, 4=mid, 5=accent, 6=dark, 7=highlight
/// ALTTP: 0=trans, 1=white, 2=accent/red/blue, 3=orange/shade, 4=skin/gold, 5=outline, 6=primary, 7=dark primary
const LUT_SMW_STD: [u8; 8] = [0, 1, 5, 4, 6, 2, 7, 3];
const LUT_SMW_ALT: [u8; 8] = [0, 1, 5, 6, 4, 3, 7, 2];

fn smw_tile(sheet: &[u8], tx: usize, ty: usize, lut: &[u8; 8]) -> [[u8; 16]; 16] {
    remap_16x16_pub(&read_3bpp_16x16(sheet, tx, ty), lut)
}

// =============================================================================
// PART A: TOAD TOWN (KAKARIKO VILLAGE & WORLDWIDE NPCs — 6 VANILLA SHEETS!)
//   VERIFIED LIVE ALTTP NPC CGRAM PALETTES (NEVER USE INDEX 2 ON TOAD FACES!):
//   - Pal 3 (`PalRow[02]` @ 0x0DD254, Red Toads):
//       1=Pure White (#F8F8F8), 2=Lime-Yellow (#D0D850 - AVOID ON FACE!),
//       3=Warm Tan/Boots (#D08048), 4=Peach Skin (#F8C088),
//       5=Charcoal Outline (#484848), 6=Vibrant Red (#F83030), 7=Deep Crimson (#B81010)
//   - Pal 4 (`PalRow[03]` @ 0x0DD272, Blue Toads & SMW Kamek!):
//       1=Pure White (#F8F8F8), 2=Pink Magic Gem (#F888B0),
//       3=Warm Tan (#D07840), 4=Golden-Yellow Snout (#F8D080),
//       5=Crisp Black Outline (#303030), 6=SMW Royal Blue (#4090F8), 7=Deep Royal Blue (#0048A8)
// =============================================================================

#[derive(Clone, Copy)]
enum ToadStyle {
    ClassicFront,
    ClassicSide,
    ClassicBack,
    ToadetteFront,
    ToadetteSide,
    ToadsworthFront,
    ShopkeeperFront,
}

/// Museum-grade 16-bit Nintendo SMAS / Super Mario RPG Toad Head (16x16, BUG 05 OVERHAUL!).
/// - Plump, genuinely rounded shaded mushroom dome (NOT blocky/flat-top!)
/// - 3D shaded red/blue cap spots (`6` bright + `7` shaded underside!)
/// - Cute rounded peach face with shiny vertical Nintendo oval eyes (`5` pupil + `1` top glint!)
/// - Warm subtle smile (`3` warm tan — ZERO lime-green `2` mouth artifact!)
fn build_toad_head_16x16(style: ToadStyle) -> [[u8; 16]; 16] {
    let (cap_bg, spot_hi, spot_lo, face_col) = match style {
        ToadStyle::ToadetteFront | ToadStyle::ToadetteSide => (6u8, 1u8, 1u8, 4u8),
        ToadStyle::ToadsworthFront => (4u8, 3u8, 7u8, 4u8),
        ToadStyle::ShopkeeperFront => (1u8, 6u8, 7u8, 4u8),
        _ => (1u8, 6u8, 7u8, 4u8),
    };
    let rows: [&str; 16] = match style {
        ToadStyle::ClassicBack => [
            ".....555555.....",
            "...55CCSSCC55...",
            "..5CCSSSSSSCC5..",
            ".5SCCSSSSSSCCS5.",
            "5SSCCCSSSSCCCSS5",
            "5SSCCCDDDDCCCSS5",
            "5SDCCCCCCCCCCDS5",
            "5DCCCCCCCCCCCCD5",
            ".5CCCCCCCCCCCC5.",
            ".53CCCCCCCCCC35.",
            "..55CCSSSSCC55..",
            "...5CCSDDSCC5...",
            "....55CCCC55....",
            ".....555555.....",
            "................",
            "................",
        ],
        ToadStyle::ClassicSide | ToadStyle::ToadetteSide => [
            ".....555555.....",
            "...55CCSSCC55...",
            "..5CCSSSSSSCC5..",
            ".5SSCCSSSSCCCS5.",
            "5SSCCCSSSSCCCSS5",
            "5SDCCCCDDCCCCDS5",
            "5DCCCCCCCCCCCCD5",
            ".5CCCCCCCCCCCC5.",
            ".535555555553C5.",
            "..53FFFFFFFF55..",
            "..5FF15FFFFF5...",
            "..5FF55FFFFF5...",
            "..5FFFFFFFFF5...",
            "...53FF33FF5....",
            "....55FFFF5.....",
            "......5555......",
        ],
        ToadStyle::ToadsworthFront => [
            ".....555555.....",
            "...55CCSSCC55...",
            "..5CCSSSSSSCC5..",
            ".5SCCSSSSSSCCS5.",
            "5SSCCCSSSSCCCSS5",
            "5SDCCCCDDCCCCDS5",
            "5DCCCCCCCCCCCCD5",
            ".5CCCCCCCCCCCC5.",
            ".53555555555535.",
            "..53FFFFFFFF35..",
            "..5F155FF551F5..",
            "..5F515FF515F5..",
            "..5FF111111FF5..",
            "...53F1111F35...",
            "....55FFFF55....",
            "......5555......",
        ],
        _ => [
            ".....555555.....",
            "...55CCSSCC55...",
            "..5CCSSSSSSCC5..",
            ".5SCCSSSSSSCCS5.",
            "5SSCCCSSSSCCCSS5",
            "5SDCCCCDDCCCCDS5",
            "5DCCCCCCCCCCCCD5",
            ".5CCCCCCCCCCCC5.",
            ".53555555555535.",
            "..53FFFFFFFF35..",
            "..5FF15FF51FF5..",
            "..5FF55FF55FF5..",
            "..5FFFFFFFFFF5..",
            "...53FF33FF35...",
            "....55FFFF55....",
            "......5555......",
        ],
    };
    let mut px = [[0u8; 16]; 16];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().take(16).enumerate() {
            px[y][x] = match ch {
                b'.' => 0,
                b'C' => cap_bg,
                b'S' => spot_hi,
                b'D' => spot_lo,
                b'F' => face_col,
                b'1' => 1,
                b'3' => 3,
                b'5' => 5,
                _ => 0,
            };
        }
    }
    if matches!(style, ToadStyle::ToadetteFront | ToadStyle::ToadetteSide) {
        // Adorable shaded twin Toadette pigtails
        for &(cx, cy) in &[(1usize, 10usize), (14, 10)] {
            px[cy][cx] = 6;
            px[cy + 1][cx] = 7;
            px[cy.saturating_sub(1)][cx] = 5;
            px[cy + 2][cx] = 5;
            if cx > 0 {
                px[cy][cx - 1] = 5;
                px[cy + 1][cx - 1] = 5;
            }
            if cx + 1 < 16 {
                px[cy][cx + 1] = 5;
                px[cy + 1][cx + 1] = 5;
            }
        }
    }
    px
}

/// Museum-grade 16-bit Nintendo SMAS / Super Mario RPG Toad Body (16x16, BUG 05 OVERHAUL!).
/// Tailored shaded open vest (`6`/`7`) with golden-tan trim (`3`) over crisp white shirt (`1`),
/// adorable peach arms (`4`), plump white Toad shorts (`1`), and tidy chestnut boots (`3`).
fn build_toad_body_16x16(vest_hi: u8, vest_lo: u8, stride: isize, dress: bool) -> [[u8; 16]; 16] {
    let rows: [&str; 16] = if dress {
        [
            "................",
            "....55555555....",
            "...5VV3113VV5...",
            "..54VV3113VV45..",
            "..545V3113V545..",
            "...55VD11DV55...",
            "...5VVD11DVV5...",
            "..5VVVD11DVVV5..",
            "..5VDD1111DDV5..",
            "..511111111115..",
            "...5555555555...",
            "...5335..5335...",
            "..53335..53335..",
            "..55555..55555..",
            "................",
            "................",
        ]
    } else if stride != 0 {
        [
            "................",
            "....55555555....",
            "...5VV3113VV5...",
            "..54VV3113VV45..",
            "..545V3113V545..",
            "...55VD11DV55...",
            "...5VVD11DVV5...",
            "...5111111115...",
            "...5111111115...",
            "...5111551115...",
            "..53335..5335...",
            "..53335...5335..",
            "..55555...5555..",
            "................",
            "................",
            "................",
        ]
    } else {
        [
            "................",
            "....55555555....",
            "...5VV3113VV5...",
            "..54VV3113VV45..",
            "..545V3113V545..",
            "...55VD11DV55...",
            "...5VVD11DVV5...",
            "...5111111115...",
            "...5111111115...",
            "...5111551115...",
            "..53335..53335..",
            "..53335..53335..",
            "..55555..55555..",
            "................",
            "................",
            "................",
        ]
    };
    let mut px = [[0u8; 16]; 16];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().take(16).enumerate() {
            px[y][x] = match ch {
                b'.' => 0,
                b'V' => vest_hi,
                b'D' => vest_lo,
                b'1' => 1,
                b'3' => 3,
                b'4' => 4,
                b'5' => 5,
                _ => 0,
            };
        }
    }
    px
}

/// Transparent ground tile for `Sprite 0x35` (`raw 0xBD (6,0)` = `$86`, drawn mirrored at `dy=+15`).
/// Replaces the v0.5.0 bug where Toad's Back Head sat in `(6,0)` and rendered as a massive dark-grey lump,
/// letting ALTTP's clean native sprite ground shadow render beneath Toad's shoes with zero double-shadowing!
fn build_toad_ground_shadow_16x16() -> [[u8; 16]; 16] {
    [[0u8; 16]; 16]
}

/// Authentic Super Mario World Blue Magikoopa **Kamek** (BUG 04 OVERHAUL!).
/// Calibrated strictly to Global Sprite Pal 4 (`PalRow[03]` @ 0x0DD272):
/// - `1` = Pure White (`#F8F8F8`): Round glasses lenses, crisp wizard robe trim, magic sparkle core
/// - `2` = Magic Pink (`#F888B0`): Glowing wand crystal & floating magic sparkles!
/// - `3` = Warm Tan (`#D07840`): Beak underside shade & wooden wand staff
/// - `4` = Golden Yellow (`#F8D080`): Iconic SMW Koopa snout & collar clasp
/// - `5` = Crisp Black (`#303030`): Bold 16-bit Nintendo outline, spectacles frame & pupils
/// - `6` = Vibrant SMW Royal Blue (`#4090F8`): Pointed Magikoopa wizard hat & flowing robe!
/// - `7` = Deep SMW Royal Blue (`#0048A8`): Hat brim shadow & deep robe pleats!
pub fn build_kamek_magikoopa_smw_16x16(frame: usize) -> ([[u8; 16]; 16], [[u8; 16]; 16]) {
    // 1. Kamek Head (16x16): Authentic SMW GFX03 tilted pointed blue wizard hat, big round white
    //    spectacles, expressive dark pupils, and friendly-wicked yellow Koopa snout!
    let head_rows: [&str; 16] = [
        "........555.....",
        ".......56665....",
        "......566675....",
        ".....5666675....",
        "....56666775....",
        "...566666775....",
        "..55777777755...",
        ".5666666666775..",
        ".5555555555555..",
        "..55115551155...",
        "..511555511545..",
        "..5115555115445.",
        "..5555444444445.",
        "...54444444335..",
        "....533333335...",
        ".....5555555....",
    ];
    // 2. Kamek Robe & Magic Wand (16x16): Flowing royal-blue wizard cloak with crisp white trim,
    //    golden chest clasp, cute boots, and glowing SMW magic wand (Frame 0 ready, Frame 1 raised + sparkle!)
    let body_rows: [&str; 16] = if frame == 0 {
        [
            ".....555555.....",
            "....51144115....",
            "...5661661665...",
            "..566616616665..",
            ".56676167167665.",
            ".54566177166545.",
            "..5566177166552.",
            "...5661771665315",
            "...566177166532.",
            "..5667177176635.",
            "..566717717665..",
            "..511111111115..",
            "...5555555555...",
            "...5335..5335...",
            "...5555..5555...",
            "................",
        ]
    } else {
        [
            ".....555555..1..",
            "....51144115121.",
            "...566166166525.",
            "..5666166166635.",
            ".56676167167635.",
            ".54566177166545.",
            "..556617716655..",
            "...5661771665...",
            "...5661771665...",
            "..566717717665..",
            "..566717717665..",
            "..511111111115..",
            "...5555555555...",
            "...5335..5335...",
            "...5555..5555...",
            "................",
        ]
    };
    let parse = |rows: [&str; 16]| -> [[u8; 16]; 16] {
        let mut px = [[0u8; 16]; 16];
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.bytes().take(16).enumerate() {
                px[y][x] = match ch {
                    b'.' => 0,
                    b'1' => 1,
                    b'2' => 2,
                    b'3' => 3,
                    b'4' => 4,
                    b'5' => 5,
                    b'6' => 6,
                    b'7' => 7,
                    _ => 0,
                };
            }
        }
        px
    };
    (parse(head_rows), parse(body_rows))
}

fn build_kamek_magikoopa_16x16(frame: usize) -> ([[u8; 16]; 16], [[u8; 16]; 16]) {
    build_kamek_magikoopa_smw_16x16(frame)
}

fn build_starman_fairy_16x16(frame: usize) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    // Gleaming SMW Super Star Fairy with cute vertical eyes & wing sparkles!
    g.tri(8, 1, 5, 8, 11, 8, 4);
    g.tri(1, 6, 15, 6, 8, 11, 4);
    g.tri(8, 7, 3, 14, 8, 11, 4);
    g.tri(8, 7, 13, 14, 8, 11, 4);
    g.ellipse(8.0, 8.0, 3.2, 3.0, if frame == 0 { 1 } else { 4 });
    g.rect(6, 6, 1, 3, 5);
    g.rect(9, 6, 1, 3, 5);
    g.outline(5);
    g.to_16x16()
}

fn build_baby_yoshi_cute_16x16(hop: isize) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    g.ellipse_o(8.0, (8 - hop) as f32, 5.5, 5.2, 6, 5);
    g.ellipse(10.5, (7 - hop) as f32, 3.5, 3.2, 6); // round cute snout
    g.ellipse(6.5, (10 - hop) as f32, 3.2, 2.8, 1); // white belly
                                                    // Big cute Yoshi eyes on top of head!
    g.rect(6, 2 - hop, 3, 4, 1);
    g.rect(7, 3 - hop, 2, 3, 5);
    g.set(7, 3 - hop, 1);
    // Tiny red back crests & boots
    g.rect(2, 5 - hop, 2, 2, 2);
    g.rect(2, 8 - hop, 2, 2, 2);
    g.ellipse_o(6.0, 13.5, 2.2, 1.8, 2, 5);
    g.ellipse_o(10.5, 13.5, 2.2, 1.8, 2, 5);
    g.outline(5);
    g.to_16x16()
}

fn patch_toad_town_npcs(
    rom_z: &mut SnesRom,
    sess: &mut SwapSession,
    free_cursor: &mut usize,
    free_end: usize,
) -> Result<usize, RomError> {
    let mut ops = 0usize;
    let th_f = build_toad_head_16x16(ToadStyle::ClassicFront);
    let th_s = build_toad_head_16x16(ToadStyle::ClassicSide);
    let th_b = build_toad_head_16x16(ToadStyle::ClassicBack);
    let tt_f = build_toad_head_16x16(ToadStyle::ToadetteFront);
    let tt_s = build_toad_head_16x16(ToadStyle::ToadetteSide);
    let tw_f = build_toad_head_16x16(ToadStyle::ToadsworthFront);
    let ts_f = build_toad_head_16x16(ToadStyle::ShopkeeperFront);

    let tb_1 = build_toad_body_16x16(6, 7, 0, false);
    let tb_2 = build_toad_body_16x16(6, 7, 1, false);
    let tb_alt = build_toad_body_16x16(7, 6, 0, false);
    let td_1 = build_toad_body_16x16(6, 7, 0, true);
    let td_2 = build_toad_body_16x16(7, 6, 1, true);
    let toad_shadow = build_toad_ground_shadow_16x16();
    let (km_h0, km_b0) = build_kamek_magikoopa_16x16(0);
    let (km_h1, km_b1) = build_kamek_magikoopa_16x16(1);
    let sf0 = build_starman_fairy_16x16(0);
    let sf1 = build_starman_fairy_16x16(1);
    let by0 = build_baby_yoshi_cute_16x16(0);
    let by1 = build_baby_yoshi_cute_16x16(1);

    // 1. Kakariko Villagers Main (sp:4F -> raw 0xC2): Exact verified vanilla Head/Body cell layout!
    //    Row 0: (0)=HeadF, (2)=HeadS, (4)=HeadF, (6)=BODY, (8)=HeadS, (10)=BODY, (12)=ToadetteF, (14)=ToadetteS
    //    Row 2: (0)=BODY, (2)=ToadsworthF, (4)=ToadetteF, (6)=HeadB, (8)=ToadetteS, (10)=HeadF, (12)=HeadB, (14)=HeadS
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xC2,
        "Village Cocorico → TOAD TOWN 1/4 (sp:4F) : Toads, Toadettes & Papy Champi 16-bit SMAS/SMRPG",
        free_cursor,
        free_end,
        &|raw| {
            let row0 = [&th_f, &th_s, &th_f, &tb_1, &th_s, &tb_2, &tt_f, &tt_s];
            let row2 = [&tb_1, &tw_f, &tt_f, &th_b, &tt_s, &th_f, &th_b, &th_s];
            for i in 0..8 {
                write_3bpp_16x16_pub(raw, i * 2, 0, row0[i]);
                write_3bpp_16x16_pub(raw, i * 2, 2, row2[i]);
            }
        },
    )? {
        ops += 1;
    }

    // 2. Room 0x0103 Toad (`Sprite 0x35`) & Villagers 2 (sp:4A -> raw 0xBD):
    //    EXACT VERIFIED `Sprite 0x35` OAM MAP ($05:E543):
    //      Row 0: (0)=HeadF ($80), (2)=BodyF1 ($82), (4)=BodyF2 ($84), (6)=SubtleGroundShadow ($86!),
    //             (8)=HeadF ($88), (10)=Body1 ($8A), (12)=Body2 ($8C)
    //      Row 2: (0)=Body1, (2)=Body2, (4)=Body1, (6)=Body2, (8)=HeadS, (10)=BodyAlt, (12)=ShopHeadF
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xBD,
        "Maison Toad 0x0103 & Villageois 2/4 (sp:4A) : Toad 16-bit exact ($80 tête, $82/$84 corps, $86 ombre douce)",
        free_cursor,
        free_end,
        &|raw| {
            let row0 = [&th_f, &tb_1, &tb_2, &toad_shadow, &th_f, &tb_1, &tb_2];
            let row2 = [&tb_1, &tb_2, &tb_1, &tb_2, &th_s, &tb_alt, &ts_f];
            for i in 0..7 {
                write_3bpp_16x16_pub(raw, i * 2, 0, row0[i]);
                write_3bpp_16x16_pub(raw, i * 2, 2, row2[i]);
            }
        },
    )? {
        ops += 1;
    }

    // 2b. Surgical OAM & Palette Patches for BUG 04 (SMW Blue Kamek Shopkeeper) & BUG 05 (Toad Alignment):
    //     - Shopkeeper (`Sprite 0xBB` @ 0x030BF9): ORA #$0C (Green) -> ORA #$08 (Global Pal 4 = SMW Royal Blue!)
    //     - Shopkeeper (`$1E:EF54` @ 0x0F6F54):    LDA #$07 -> LDA #$09 (Pal 4 + NT 1 = SMW Royal Blue!)
    //     - Shopkeeper OAM Table (`$05:F8F5` @ 0x02F8F5, 32B):
    //         Frame 0: Head tile $00 @ (0, -12, pal 4 Blue), Body tile $06 @ (0, +2, pal 4 Blue) — ZERO digit overlap!
    //         Frame 1: Head tile $00 @ (0, -11, pal 4 Blue), Body tile $26 @ (0, +2, pal 4 Blue) — wand raised!
    //     - Room 0x0103 Toad (`Sprite 0x35` @ 0x02E544): Head dy = -4 (0xFC) -> dy = -9 (0xF7) (clean 13px separation!)
    //     - Innkeeper Toad (`Sprite 0xBC` @ 0x0D7866 & 0x0D787E): Head dy = -9 (0xF7) -> dy = -11 (0xF5)!
    if 0x030BFA < rom_z.data.len() && rom_z.data[0x030BF9] == 0x09 && rom_z.data[0x030BFA] == 0x0C {
        sess.swap_custom_bytes(
            rom_z,
            0x030BFA,
            0x030BFA,
            vec![0x08],
            "Palette Marchand Kamek (0x030BFA) : Vert 0x0C -> Bleu Royal SMW 0x08 (PalRow 3)"
                .into(),
            crate::swapper::SwapKind::CodePatch { byte_count: 1 },
        )?;
        ops += 1;
    }
    if 0x0F6F55 < rom_z.data.len() && rom_z.data[0x0F6F53] == 0xA9 && rom_z.data[0x0F6F54] == 0x07 {
        sess.swap_custom_bytes(
            rom_z,
            0x0F6F54,
            0x0F6F54,
            vec![0x09],
            "Palette Marchand Kamek État 0 (0x0F6F54) : Bleu Royal SMW 0x09 (Pal 4 + NT1)".into(),
            crate::swapper::SwapKind::CodePatch { byte_count: 1 },
        )?;
        ops += 1;
    }
    if 0x02F915 <= rom_z.data.len() && rom_z.data[0x02F8F9] == 0x00 && rom_z.data[0x02F901] == 0x10
    {
        // NOTE: `Sprite_DrawMultiple_quantity_preset` ($05:DF6F) executes `EOR $05` (where $05 = $0F50,X = 0x09)!
        // Keeping table `flags = 0x00` computes `0x00 ^ 0x09 = 0x09` => OBJ Pal 4 (0x0DD272 SMW Royal Blue) + NT1!
        #[rustfmt::skip]
        let kamek_oam: Vec<u8> = vec![
            // Frame 0: Head (x=0, y=-12, tile=$00, flags=$00 -> ^$09 = Pal 4 Blue), Body (x=0, y=+2, tile=$06, flags=$00)
            0x00, 0x00, 0xF4, 0xFF, 0x00, 0x00, 0x00, 0x02,
            0x00, 0x00, 0x02, 0x00, 0x06, 0x00, 0x00, 0x02,
            // Frame 1: Head (x=0, y=-11, tile=$00, flags=$00 -> ^$09 = Pal 4 Blue), Body (x=0, y=+2, tile=$26 wand up, flags=$00)
            0x00, 0x00, 0xF5, 0xFF, 0x00, 0x00, 0x00, 0x02,
            0x00, 0x00, 0x02, 0x00, 0x26, 0x00, 0x00, 0x02,
        ];
        sess.swap_custom_bytes(
            rom_z,
            0x02F8F5,
            0x02F8F5,
            kamek_oam,
            "Table OAM Marchand Kamek ($05:F8F5, 32 B) : Robe propre $06/$26 (0 chiffres, flags=0x00 ^ 0x09 = Bleu Royal SMW)".into(),
            crate::swapper::SwapKind::CodePatch { byte_count: 32 },
        )?;
        ops += 1;
    }
    if 0x02E544 < rom_z.data.len() && rom_z.data[0x02E544] == 0xFC && rom_z.data[0x02E545] == 0x80 {
        sess.swap_custom_bytes(
            rom_z,
            0x02E544,
            0x02E544,
            vec![0xF7], // Head dy = -9px (Body at +4px -> crisp 13px separation!)
            "Alignement OAM Tête Toad Room 0x0103 ($05:E544) : dy=-4 -> dy=-9 (proportions 16-bit propres)".into(),
            crate::swapper::SwapKind::CodePatch { byte_count: 1 },
        )?;
        ops += 1;
    }
    for &inn_y in &[0x0D7866usize, 0x0D787Eusize] {
        if inn_y < rom_z.data.len() && rom_z.data[inn_y] == 0xF7 {
            sess.swap_custom_bytes(
                rom_z,
                inn_y,
                inn_y,
                vec![0xF5], // Head dy = -11px above body at 0px
                format!("Alignement OAM Tête Toad Aubergiste (0x{inn_y:06X}) : dy=-9 -> dy=-11"),
                crate::swapper::SwapKind::CodePatch { byte_count: 1 },
            )?;
            ops += 1;
        }
    }

    // 3. Shopkeeper / Fortune Teller / Chest Game (sp:4D -> raw 0xC0) — keep sign at col 2..3 intact!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xC0,
        "Boutiques & Maisons Toad (sp:4D) ← Toad Marchand & Magikoopa Voyant SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &ts_f);
            write_3bpp_16x16_pub(raw, 0, 2, &tb_alt);
            write_3bpp_16x16_pub(raw, 4, 0, &th_f);
            write_3bpp_16x16_pub(raw, 4, 2, &tb_1);
            write_3bpp_16x16_pub(raw, 6, 0, &km_h0);
            write_3bpp_16x16_pub(raw, 6, 2, &km_b0);
            write_3bpp_16x16_pub(raw, 8, 0, &km_h1);
            write_3bpp_16x16_pub(raw, 8, 2, &km_b1);
            write_3bpp_16x16_pub(raw, 10, 0, &tt_f);
            write_3bpp_16x16_pub(raw, 10, 2, &td_1);
            write_3bpp_16x16_pub(raw, 12, 0, &tw_f);
            write_3bpp_16x16_pub(raw, 12, 2, &tb_2);
            write_3bpp_16x16_pub(raw, 14, 0, &th_s);
            write_3bpp_16x16_pub(raw, 14, 2, &tb_1);
        },
    )? {
        ops += 1;
    }

    // 4. Flute Boy & Woodland Animals (sp:4E -> raw 0xC1) -> Flute Toad & Baby Yoshis!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xC1,
        "Bosquet Flûte & Animaux (sp:4E) ← Toad Musicien & Bébés Yoshis SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &th_f);
            write_3bpp_16x16_pub(raw, 0, 2, &tb_1);
            write_3bpp_16x16_pub(raw, 2, 0, &th_s);
            write_3bpp_16x16_pub(raw, 2, 2, &tb_2);
            write_3bpp_16x16_pub(raw, 4, 0, &tt_f);
            write_3bpp_16x16_pub(raw, 4, 2, &td_1);
            write_3bpp_16x16_pub(raw, 6, 0, &by0);
            write_3bpp_16x16_pub(raw, 6, 2, &by1);
            write_3bpp_16x16_pub(raw, 8, 0, &by0);
            write_3bpp_16x16_pub(raw, 10, 0, &by1);
            write_3bpp_16x16_pub(raw, 12, 0, &flip_h_16x16_pub(&by0));
            write_3bpp_16x16_pub(raw, 14, 0, &flip_h_16x16_pub(&by1));
            write_3bpp_16x16_pub(raw, 8, 2, &by1);
            write_3bpp_16x16_pub(raw, 10, 2, &by0);
            write_3bpp_16x16_pub(raw, 12, 2, &sf0);
            write_3bpp_16x16_pub(raw, 14, 2, &sf1);
        },
    )? {
        ops += 1;
    }

    // 5. Running Boy, Sweeping Lady (Room 0x0103!) & Town Scouts (sp:50 -> raw 0xC3): Exact verified vanilla layout!
    //    Row 0: (0)=HeadF, (2)=BODY, (4)=HeadF, (6)=HeadB, (8)=HeadS, (10)=BODY_SWEEP, (12)=BODY_S1, (14)=BODY_S2
    //    Row 2: (0)=HeadB, (2)=HeadS, (4)=BODY_W1, (6)=BODY_W2, (8)=BODY_S, (10)=BabyYoshi0, (12)=BabyYoshi1, (14)=BODY
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xC3,
        "Village Cocorico → TOAD TOWN 3/4 (sp:50) : Toads Aubergistes & Éclaireurs SMW (layout OAM exact)",
        free_cursor,
        free_end,
        &|raw| {
            let row0 = [&tw_f, &tb_1, &th_f, &th_b, &th_s, &tb_1, &tb_2, &td_1];
            let row2 = [&th_b, &th_s, &tb_1, &tb_2, &tb_alt, &by0, &by1, &td_2];
            for i in 0..8 {
                write_3bpp_16x16_pub(raw, i * 2, 0, row0[i]);
                write_3bpp_16x16_pub(raw, i * 2, 2, row2[i]);
            }
        },
    )? {
        ops += 1;
    }

    // 6. Witch & Great Fairy Assistants (sp:4C -> raw 0xBF) -> Magikoopa Alchemist & Super Star Fairy!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0xBF,
        "Alchimiste & Fée Étoile (sp:4C) ← Magikoopa Kamek & Fée Super Étoile SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &km_h0);
            write_3bpp_16x16_pub(raw, 0, 2, &km_b0);
            write_3bpp_16x16_pub(raw, 2, 0, &km_h1);
            write_3bpp_16x16_pub(raw, 2, 2, &km_b1);
            write_3bpp_16x16_pub(raw, 12, 0, &sf0);
            write_3bpp_16x16_pub(raw, 12, 2, &sf1);
        },
    )? {
        ops += 1;
    }

    Ok(ops)
}

// =============================================================================
// PART B: MASSIVE SMW BESTIARY EXPANSION (16 FULL VANILLA SHEETS!)
// =============================================================================

fn build_chain_chomp_16x16(open: bool) -> [[u8; 16]; 16] {
    // Iconic jet-black SMW Chain Chomp with razor-sharp white teeth & fierce eyes!
    let mut g = Grid::new(16, 16);
    g.ellipse_o(8.0, 8.0, 6.8, 6.8, 5, 5);
    g.ellipse(5.5, 5.0, 2.2, 1.8, 7); // glossy dark-steel shine
    g.set(5, 4, 1);
    // Fierce wide eyes
    g.rect(4, 5, 3, 3, 1);
    g.rect(9, 5, 3, 3, 1);
    g.set(5, 6, 5);
    g.set(10, 6, 5);
    // Saw-toothed chomping jaws!
    if open {
        g.rect(2, 9, 12, 5, 2); // crimson mouth interior
        for &tx in &[3isize, 6, 9, 12] {
            g.set(tx, 9, 1);
            g.set(tx, 10, 1);
            g.set(tx + 1, 13, 1);
        }
    } else {
        g.rect(3, 10, 10, 2, 1);
        g.set(5, 10, 5);
        g.set(8, 11, 5);
        g.set(11, 10, 5);
    }
    g.outline(5);
    g.to_16x16()
}

fn build_bill_blaster_turret_16x16(angle: usize) -> [[u8; 16]; 16] {
    // Iconic SMW Bill Blaster Cannon Turret (replacing Beamos laser eye!)
    let mut g = Grid::new(16, 16);
    g.rect(2, 2, 12, 12, 5);
    g.rect(3, 3, 10, 10, 7);
    g.rect(4, 3, 2, 10, 1); // metallic sheen
                            // Round cannon muzzle pointing in direction `angle % 4`
    let (mx, my) = match angle % 4 {
        0 => (8.0, 10.0),
        1 => (10.5, 8.0),
        2 => (8.0, 5.5),
        _ => (5.5, 8.0),
    };
    g.ellipse_o(mx, my, 3.6, 3.6, 5, 1);
    g.set(mx as isize, my as isize, 2); // glowing fuse core!
                                        // Skull crest emblem on top
    g.rect(6, 2, 4, 2, 4);
    g.outline(5);
    g.to_16x16()
}

fn build_monty_mole_16x16(pop: bool) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    if pop {
        g.ellipse_o(8.0, 9.0, 6.0, 5.8, 3, 5);
        g.ellipse(8.0, 11.0, 4.2, 3.5, 4); // tan belly & muzzle
        g.rect(5, 6, 2, 3, 1);
        g.set(6, 7, 5);
        g.rect(9, 6, 2, 3, 1);
        g.set(9, 7, 5);
        g.rect(7, 9, 2, 2, 2); // pink mole nose!
        g.rect(6, 12, 4, 1, 1); // buck teeth
        g.rect(2, 9, 2, 3, 4); // digging claws
        g.rect(12, 9, 2, 3, 4);
    } else {
        // Peeking out of dirt mound!
        g.ellipse_o(8.0, 11.5, 6.2, 3.5, 3, 5);
        g.ellipse_o(8.0, 7.0, 4.0, 3.2, 4, 5);
        g.set(6, 6, 5);
        g.set(10, 6, 5);
        g.set(8, 8, 2);
    }
    g.outline(5);
    g.to_16x16()
}

fn build_swooper_bat_16x16(flap: bool) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    // Iconic cute round SMW Swooper cave bat!
    if flap {
        g.tri(1, 3, 7, 7, 3, 12, 6);
        g.tri(15, 3, 9, 7, 13, 12, 6);
    } else {
        g.tri(1, 10, 7, 7, 4, 14, 6);
        g.tri(15, 10, 9, 7, 12, 14, 6);
    }
    g.ellipse_o(8.0, 8.5, 4.0, 4.2, 6, 5);
    g.tri(5, 3, 4, 6, 7, 6, 6); // ears
    g.tri(11, 3, 9, 6, 12, 6, 6);
    g.rect(6, 7, 2, 2, 1);
    g.set(6, 8, 5);
    g.rect(9, 7, 2, 2, 1);
    g.set(10, 8, 5);
    g.set(7, 10, 1);
    g.set(9, 10, 1); // fangs
    g.outline(5);
    g.to_16x16()
}

fn build_sparky_firebar_16x16(frame: usize) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    g.ellipse_o(8.0, 8.0, 5.5, 5.5, 2, 5);
    g.ellipse(8.0, 8.0, 3.8, 3.8, 4);
    // Electric/Flame spikes
    let off = if frame == 0 { 0isize } else { 2 };
    for &(x, y) in &[
        (8, 1),
        (8, 14),
        (1, 8),
        (14, 8),
        (3 + off, 3),
        (13 - off, 13),
    ] {
        g.set(x, y, 1);
    }
    // Cute SMW Hothead / Sparky eyes!
    g.rect(5, 6, 2, 3, 1);
    g.set(6, 7, 5);
    g.rect(9, 6, 2, 3, 1);
    g.set(9, 7, 5);
    g.outline(5);
    g.to_16x16()
}

fn build_ninji_16x16(jump: bool) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    let dy = if jump { -1isize } else { 0 };
    // Classic jet-black star-shaped SMB2/SMW Ninji!
    g.tri(8, 1 + dy, 3, 11 + dy, 13, 11 + dy, 5);
    g.tri(2, 6 + dy, 14, 6 + dy, 8, 12 + dy, 5);
    g.rect(5, 6 + dy, 2, 2, 1);
    g.rect(9, 6 + dy, 2, 2, 1);
    g.rect(7, 9 + dy, 2, 2, 2); // red ninja buttons!
    g.rect(4, 12, 3, 2, 2);
    g.rect(9, 12, 3, 2, 2);
    g.outline(1);
    g.to_16x16()
}

fn build_ice_koopa_16x16(step: bool) -> [[u8; 16]; 16] {
    let mut g = Grid::new(16, 16);
    // Cool SMW Frost/Blue Koopa Troopa & Ice Thwomp look!
    g.ellipse_o(8.0, 5.5, 4.2, 3.8, 4, 5);
    g.rect(5, 4, 2, 3, 1);
    g.set(6, 5, 5);
    g.rect(9, 4, 2, 3, 1);
    g.set(9, 5, 5);
    g.ellipse_o(8.0, 10.5, 5.2, 3.8, 6, 5); // icy blue shell
    g.ellipse(8.0, 10.5, 3.5, 2.2, 1); // crystal rim
    let dx = if step { 1isize } else { 0 };
    g.ellipse_o((5 + dx) as f32, 14.0, 2.2, 1.6, 2, 5);
    g.ellipse_o((11 - dx) as f32, 14.0, 2.2, 1.6, 2, 5);
    g.outline(5);
    g.to_16x16()
}

fn patch_smw_bestiary_expansion(
    rom_z: &mut SnesRom,
    donor: &SnesRom,
    sess: &mut SwapSession,
    free_cursor: &mut usize,
    free_end: usize,
) -> Result<usize, RomError> {
    let mut ops = 0usize;

    // Decompress official SMW enemy donor sheets directly from `roms/super_mario_world.sfc`!
    let g03 = load_smw_3bpp_sheet(&donor.data, 0x03).map(|(d, _, _)| d); // Thwomp, Magikoopa
    let g04 = load_smw_3bpp_sheet(&donor.data, 0x04).map(|(d, _, _)| d); // Buzzy, Blargg, Piranha, SpikeTop
    let _g06 = load_smw_3bpp_sheet(&donor.data, 0x06).map(|(d, _, _)| d); // Cheep Cheep, Urchin
    let g09 = load_smw_3bpp_sheet(&donor.data, 0x09).map(|(d, _, _)| d); // Sumo Bro, Pokey
    let g11 = load_smw_3bpp_sheet(&donor.data, 0x11).map(|(d, _, _)| d); // Big Boo, Eerie
    let g13 = load_smw_3bpp_sheet(&donor.data, 0x13).map(|(d, _, _)| d); // Chargin' Chuck, Hammer Bro
    let g20 = load_smw_3bpp_sheet(&donor.data, 0x20).map(|(d, _, _)| d); // Rex, Mega Mole
    let g23 = load_smw_3bpp_sheet(&donor.data, 0x23).map(|(d, _, _)| d); // Dino Rhino, Dino Torch
    let g24 = load_smw_3bpp_sheet(&donor.data, 0x24).map(|(d, _, _)| d); // Mechakoopa, Bowser Fire

    let chomp0 = build_chain_chomp_16x16(false);
    let chomp1 = build_chain_chomp_16x16(true);
    let turret0 = build_bill_blaster_turret_16x16(0);
    let turret1 = build_bill_blaster_turret_16x16(1);
    let turret2 = build_bill_blaster_turret_16x16(2);
    let turret3 = build_bill_blaster_turret_16x16(3);
    let mole0 = build_monty_mole_16x16(true);
    let mole1 = build_monty_mole_16x16(false);
    let bat0 = build_swooper_bat_16x16(true);
    let bat1 = build_swooper_bat_16x16(false);
    let spark0 = build_sparky_firebar_16x16(0);
    let spark1 = build_sparky_firebar_16x16(1);
    let ninji0 = build_ninji_16x16(false);
    let ninji1 = build_ninji_16x16(true);
    let ice0 = build_ice_koopa_16x16(false);
    let ice1 = build_ice_koopa_16x16(true);
    let (km_h0, km_b0) = build_kamek_magikoopa_16x16(0);
    let (km_h1, km_b1) = build_kamek_magikoopa_16x16(1);

    // v0.30.0 USER BUG #3 & #4 PERMANENT FIXES:
    // Hand-crafted, 100% centered, tile-aligned 16x16 SMW sprites replacing ALL bad/sliced donor crops:
    //   - `spiny_w0/w1/curl`: Ultra-crisp SMW Red Spinies for Vanilla Dome Deadrock (0x27, SP_Pal=6!)
    //   - `cheep_c0/c1`: Full 16x16 SMW Cheep Cheeps (replaces broken floating eyeballs!)
    //   - `podoboo0/1`: Centered round 16x16 SMW Podoboo Fireballs (fixes Room 0x077 Kodongo split flame!)
    //   - `firedino0/1`: Centered 16x16 SMW Fire Dino-Torch (fixes Room 0x077 Kodongo + broken torch blobs!)
    //   - `chuck_hd/bd`: Clean 16x16 SMW Chargin' Chuck (fixes sliced fragments in raw 0x86!)
    let parse_3bpp_16 = |rows: [&str; 16]| -> [[u8; 16]; 16] {
        let mut g = [[0u8; 16]; 16];
        for (y, r) in rows.iter().enumerate() {
            for (x, ch) in r.bytes().take(16).enumerate() {
                g[y][x] = match ch {
                    b'1'..=b'7' => ch - b'0',
                    _ => 0,
                };
            }
        }
        g
    };

    // Crisp SMW Red Spiny (SP_Pal=6: 5=black outline, 1=snow-white spikes/rim/eyes, 6=bright red shell, 7=deep red shade, 4=gold face/boots, 3=amber shade!)
    let spiny_w0 = parse_3bpp_16([
        "......5..5......",
        ".....515515.....",
        "...5511551155...",
        "..515666666515..",
        ".51156666675115.",
        "..556666667755..",
        ".56666666677765.",
        "5666666667777765",
        "5111111111111115",
        ".54451544515445.",
        ".54455544555335.",
        "..544444443355..",
        "..55444444355...",
        "..5345...5345...",
        ".53445...5345...",
        ".55555...5555...",
    ]);
    let spiny_w1 = parse_3bpp_16([
        "......5..5......",
        ".....515515.....",
        "...5511551155...",
        "..515666666515..",
        ".51156666675115.",
        "..556666667755..",
        ".56666666677765.",
        "5666666667777765",
        "5111111111111115",
        ".54451544515445.",
        ".54455544555335.",
        "..544444443355..",
        "...5544444355...",
        "...5345.5345....",
        "...5344553445...",
        "...5555555555...",
    ]);
    let spiny_curl = parse_3bpp_16([
        "......5..5......",
        ".....515515.....",
        "...5511551155...",
        "..515666666515..",
        ".51156666675115.",
        ".55666666677755.",
        "5156661166777515",
        "5115666667775115",
        ".55666666777755.",
        ".51566677777515.",
        "..551567775155..",
        "...5115555115...",
        "....55155155....",
        "......5..5......",
        "................",
        "................",
    ]);

    // Crisp SMW Cheep Cheep (16x16 complete swimming fish — ZERO floating eyeballs!)
    let cheep_c0 = parse_3bpp_16([
        "......55555.....",
        "....554444455...",
        "...54466666645..",
        "..5666611666665.",
        ".566661516666655",
        "5446661516666115",
        "5446666116661115",
        "5566666666661115",
        ".56666666666115.",
        ".56666444666655.",
        "..56644444665...",
        "..51111111115...",
        "...511111115....",
        "....5511155.....",
        "......555.......",
        "................",
    ]);
    let cheep_c1 = parse_3bpp_16([
        "......55555.....",
        "....554444455...",
        "...54466666645..",
        "..5666611666665.",
        ".566661516666655",
        "5446661516666655",
        "544666611666665.",
        "55666666666665..",
        ".5666611666655..",
        ".5666111166645..",
        "..56611114665...",
        "..51111111115...",
        "...511111115....",
        "....5511155.....",
        "......555.......",
        "................",
    ]);

    // Crisp 100% CENTERED 16x16 SMW Podoboo Fireballs (2 animated flame frames — fixes Room 0x077 split flame!)
    let podoboo0 = parse_3bpp_16([
        ".......5........",
        "......565.......",
        "....5.5465.5....",
        "...5654466565...",
        "...5644144665...",
        "..564411144665..",
        "..564111114665..",
        ".56441511514665.",
        ".56441511514665.",
        ".56441111114665.",
        "..564411114465..",
        "..566444444665..",
        "...5664444665...",
        "....56666665....",
        ".....555555.....",
        "................",
    ]);
    let podoboo1 = parse_3bpp_16([
        ".....5....5.....",
        "....565..565....",
        "....54655645....",
        "...5644664465...",
        "..564414414465..",
        "..564111111465..",
        ".56441111114465.",
        ".56411511511465.",
        ".56411511511465.",
        ".56441111114465.",
        "..564411114465..",
        "..566444444665..",
        "...5664444665...",
        "....56666665....",
        ".....555555.....",
        "................",
    ]);

    // Crisp 100% CENTERED 16x16 SMW Fire Dino-Torch (2 animated frames — fixes Room 0x077 Kodongo & torch blobs!)
    let firedino0 = parse_3bpp_16([
        ".....5555.......",
        "....5446655.....",
        "...546666665....",
        "..56611666665...",
        ".5666156666665..",
        "56666116666775..",
        "56666666667745..",
        ".5555666667445..",
        "....511666645...",
        "...5111666665...",
        "...5111666675...",
        "....51166675....",
        "....56655665....",
        "...5445..5445...",
        "...5555..5555...",
        "................",
    ]);
    let firedino1 = parse_3bpp_16([
        ".....5555.......",
        "....5446655.....",
        "...546666665....",
        "..56611666665...",
        ".5666156666665..",
        "56666116666775..",
        "56666666667745..",
        ".5555666667445..",
        "....511666645...",
        "...5111666665...",
        "...5111666675...",
        "....51166675....",
        ".....566665.....",
        "....54455445....",
        "....55555555....",
        "................",
    ]);

    // Crisp 16x16 SMW Chargin' Chuck head & armored body (replaces sliced raw 0x86 fragments!)
    let chuck_clean_h = parse_3bpp_16([
        "....55555555....",
        "..556661166655..",
        ".56666111166665.",
        ".56666611666665.",
        "5666666666666665",
        "5555555555555555",
        "5115441551445115",
        "5154445445444515",
        "5154444444444515",
        ".55445555554455.",
        "..544444444445..",
        "...5544444455...",
        ".....555555.....",
        "................",
        "................",
        "................",
    ]);
    let chuck_clean_b = parse_3bpp_16([
        "..555555555555..",
        ".51116666661115.",
        "5111166116611115",
        "5111566116651115",
        "5555566666655555",
        "..566666666665..",
        "..566666666665..",
        "..511111111115..",
        "..511115511115..",
        "..51115..51115..",
        "..56665..56665..",
        ".534445..544435.",
        ".555555..555555.",
        "................",
        "................",
        "................",
    ]);

    // Extract 100% VISUALLY VERIFIED 16x16 SMW donor enemy frames from `smw_donors.png`
    // (ZERO `[X]` placeholder tiles — every single `(tx, ty)` coordinate verified pixel-by-pixel!)
    let buzzy1 = g04
        .as_deref()
        .map(|g| smw_tile(g, 0, 0, &LUT_SMW_STD))
        .unwrap_or(ice0);
    let buzzy2 = g04
        .as_deref()
        .map(|g| smw_tile(g, 2, 0, &LUT_SMW_STD))
        .unwrap_or(ice1);
    let piranha1 = g04
        .as_deref()
        .map(|g| smw_tile(g, 0, 6, &LUT_SMW_STD))
        .unwrap_or(chomp1);
    let piranha2 = g04
        .as_deref()
        .map(|g| smw_tile(g, 2, 6, &LUT_SMW_STD))
        .unwrap_or(chomp0);
    let blargg1 = podoboo0;
    let blargg2 = podoboo1;
    let spiketop1 = g04
        .as_deref()
        .map(|g| smw_tile(g, 12, 0, &LUT_SMW_STD))
        .unwrap_or(buzzy1);
    let spiketop2 = g04
        .as_deref()
        .map(|g| smw_tile(g, 14, 0, &LUT_SMW_STD))
        .unwrap_or(buzzy2);
    let cheep1 = cheep_c0;
    let cheep2 = cheep_c1;
    let sumo1 = g09
        .as_deref()
        .map(|g| smw_tile(g, 0, 0, &LUT_SMW_STD))
        .unwrap_or(mole0);
    let sumo2 = g09
        .as_deref()
        .map(|g| smw_tile(g, 2, 0, &LUT_SMW_STD))
        .unwrap_or(mole1);
    let pokey_h = g09
        .as_deref()
        .map(|g| smw_tile(g, 10, 0, &LUT_SMW_ALT))
        .unwrap_or(spark0);
    let pokey_b = g09
        .as_deref()
        .map(|g| smw_tile(g, 12, 0, &LUT_SMW_ALT))
        .unwrap_or(spark1);
    let boo1 = g11
        .as_deref()
        .map(|g| smw_tile(g, 8, 2, &LUT_SMW_STD))
        .unwrap_or(chomp0);
    let boo2 = g11
        .as_deref()
        .map(|g| smw_tile(g, 10, 2, &LUT_SMW_STD))
        .unwrap_or(chomp1);
    let chuck_h = chuck_clean_h;
    let chuck_b = chuck_clean_b;
    let hbro_h = g13
        .as_deref()
        .map(|g| smw_tile(g, 14, 0, &LUT_SMW_STD))
        .unwrap_or(km_h0);
    let hbro_b = g13
        .as_deref()
        .map(|g| smw_tile(g, 14, 2, &LUT_SMW_STD))
        .unwrap_or(km_b0);
    let rex_h = g20
        .as_deref()
        .map(|g| smw_tile(g, 10, 0, &LUT_SMW_STD))
        .unwrap_or(mole0);
    let rex_b = g20
        .as_deref()
        .map(|g| smw_tile(g, 10, 2, &LUT_SMW_STD))
        .unwrap_or(mole1);
    let rex_sq = g20
        .as_deref()
        .map(|g| smw_tile(g, 12, 2, &LUT_SMW_STD))
        .unwrap_or(mole0);
    let dino_h = g23
        .as_deref()
        .map(|g| smw_tile(g, 0, 4, &LUT_SMW_STD))
        .unwrap_or(rex_h);
    let dino_b = g23
        .as_deref()
        .map(|g| smw_tile(g, 2, 4, &LUT_SMW_STD))
        .unwrap_or(rex_b);
    let torch1 = firedino0;
    let torch2 = firedino1;
    let mecha1 = g24
        .as_deref()
        .map(|g| smw_tile(g, 0, 0, &LUT_SMW_STD))
        .unwrap_or(buzzy1);
    let mecha2 = g24
        .as_deref()
        .map(|g| smw_tile(g, 0, 4, &LUT_SMW_STD))
        .unwrap_or(buzzy2);
    let thwomp1 = g03
        .as_deref()
        .map(|g| smw_tile(g, 8, 4, &LUT_SMW_STD))
        .unwrap_or(turret0);
    let thwomp2 = g03
        .as_deref()
        .map(|g| smw_tile(g, 10, 4, &LUT_SMW_STD))
        .unwrap_or(turret1);

    // USER BUG #3 PALETTE FIX: Reassign Vanilla Dome Deadrock (Sprite 0x27) Props3 at PC 0x06B2E0
    // from 0x1B (purple/pink stone palette SP_Pal=5!) to 0x17 (GLOBAL SP_Pal=3: 1=white, 2=yellow, 3=orange,
    // 4=skin, 5=dark outline, 6=red #FF3131, 7=deep red #BD1010 — identical in every area!).
    // Pass 1 proved SP_Pal=6 is the area-dependent aux row (renders GREY in Vanilla Dome), so it was rejected.
    const DEADROCK_PROPS3_PC: usize = 0x06B2B9 + 0x27;
    if DEADROCK_PROPS3_PC < rom_z.data.len() && rom_z.data[DEADROCK_PROPS3_PC] == 0x1B {
        sess.swap_custom_bytes(
            rom_z,
            DEADROCK_PROPS3_PC,
            DEADROCK_PROPS3_PC,
            vec![0x17],
            "Patch Palette Deadrock 0x27 (0x06B2E0 : 0x1B -> 0x17) : Spiny Rouge SMW (palette globale 3, piques blanches)".into(),
            crate::swapper::SwapKind::CodePatch { byte_count: 1 },
        )?;
        ops += 1;
    }

    // Build 32x32 SMW Spiked Iron Bowser Rolling Boulder (4 quadrants -> replaces vanilla Zelda boulder at 0x83 (12..15,0..3)!)
    let mut boulder32 = [[0u8; 32]; 32];
    for y in 0..32isize {
        for x in 0..32isize {
            let dx = x - 15;
            let dy = y - 15;
            let d2 = dx * dx + dy * dy;
            if d2 <= 215 {
                let c = if d2 >= 180 {
                    5 // crisp dark iron/charcoal outline
                } else if (dx + 5) * (dx + 5) + (dy + 5) * (dy + 5) <= 22
                    || (((dx.abs() <= 1 && dy.abs() <= 13) || (dy.abs() <= 1 && dx.abs() <= 13))
                        && ((x + y) & 1) == 0)
                {
                    1 // bright white specular metallic highlight & iron rivet studs
                } else if dx + dy < -2 {
                    4 // lit stone/iron upper facet
                } else {
                    5 // deep shaded dark iron sphere
                };
                boulder32[y as usize][x as usize] = c;
            }
        }
    }
    // Add 4 white metallic spikes on N/S/E/W rim!
    for &(sx, sy) in &[(15, 1), (15, 29), (1, 15), (29, 15)] {
        for dy in -1..=1isize {
            for dx in -1..=1isize {
                let px = (sx + dx).clamp(0, 31) as usize;
                let py = (sy + dy).clamp(0, 31) as usize;
                boulder32[py][px] = if dx == 0 && dy == 0 { 1 } else { 5 };
            }
        }
    }
    let slice_boulder = |ox: usize, oy: usize| -> [[u8; 16]; 16] {
        let mut q = [[0u8; 16]; 16];
        for y in 0..16 {
            for x in 0..16 {
                q[y][x] = boulder32[oy + y][ox + x];
            }
        }
        q
    };

    // 1. sp:10 (raw 0x83) — Vanilla Dome Mountain: SMW Red Spinies (Deadrock 0x27!), Cheep Cheeps, Boos & 32x32 Spiked Bowser Boulder!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x83,
        "Bestiaire Montagne/Eau (sp:10) ← Spinies Rouges SMW (Bug #3), Cheep Cheeps, Boos & Rocher Épineux 32x32",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &dino_h);
            write_3bpp_16x16_pub(raw, 0, 2, &dino_b);
            write_3bpp_16x16_pub(raw, 2, 0, &spiny_w0);
            write_3bpp_16x16_pub(raw, 4, 0, &spiny_w1);
            write_3bpp_16x16_pub(raw, 6, 0, &cheep1);
            write_3bpp_16x16_pub(raw, 8, 0, &cheep2);
            write_3bpp_16x16_pub(raw, 10, 0, &boo1);
            write_3bpp_16x16_pub(raw, 2, 2, &spiny_curl);
            write_3bpp_16x16_pub(raw, 4, 2, &flip_h_16x16_pub(&spiny_w0));
            write_3bpp_16x16_pub(raw, 6, 2, &flip_h_16x16_pub(&cheep1));
            write_3bpp_16x16_pub(raw, 8, 2, &boo2);
            write_3bpp_16x16_pub(raw, 10, 2, &boo1);
            // Replace 32x32 vanilla Zelda rolling boulder at (12..15, 0..3) with Spiked Iron Bowser Boulder!
            write_3bpp_16x16_pub(raw, 12, 0, &slice_boulder(0, 0));
            write_3bpp_16x16_pub(raw, 14, 0, &slice_boulder(16, 0));
            write_3bpp_16x16_pub(raw, 12, 2, &slice_boulder(0, 16));
            write_3bpp_16x16_pub(raw, 14, 2, &slice_boulder(16, 16));
        },
    )? {
        ops += 1;
    }

    // 2. sp:12 (raw 0x85) — Desert Vulture, Geldman, Leever -> Swoopers, Pokey Stacks & Monty Moles!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x85,
        "Bestiaire Désert (sp:12) ← Swoopers, Pokeys & Monty Moles SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &bat0);
            write_3bpp_16x16_pub(raw, 2, 0, &bat1);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&bat0));
            write_3bpp_16x16_pub(raw, 0, 2, &mole0);
            write_3bpp_16x16_pub(raw, 2, 2, &mole1);
            write_3bpp_16x16_pub(raw, 4, 2, &mole0);
            write_3bpp_16x16_pub(raw, 10, 0, &pokey_h);
            write_3bpp_16x16_pub(raw, 10, 2, &pokey_b);
        },
    )? {
        ops += 1;
    }

    // 3. sp:13 (raw 0x86) — Dark World Guards/Soldiers -> Chargin' Chucks & Hammer Bros (GFX13)!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x86,
        "Bestiaire Monde des Ténèbres 1/6 (sp:13) ← Chargin' Chucks & Hammer Bros SMW (GFX13)",
        free_cursor,
        free_end,
        &|raw| {
            for col in (0..8).step_by(2) {
                let h = if col % 4 == 0 {
                    chuck_h
                } else {
                    flip_h_16x16_pub(&chuck_h)
                };
                let b = if col % 4 == 0 {
                    chuck_b
                } else {
                    flip_h_16x16_pub(&chuck_b)
                };
                write_3bpp_16x16_pub(raw, col, 0, &h);
                write_3bpp_16x16_pub(raw, col, 2, &b);
            }
            for col in (8..16).step_by(2) {
                let h = if col % 4 == 0 {
                    hbro_h
                } else {
                    flip_h_16x16_pub(&hbro_h)
                };
                let b = if col % 4 == 0 {
                    hbro_b
                } else {
                    flip_h_16x16_pub(&hbro_b)
                };
                write_3bpp_16x16_pub(raw, col, 0, &h);
                write_3bpp_16x16_pub(raw, col, 2, &b);
            }
        },
    )? {
        ops += 1;
    }

    // 4. sp:16 (raw 0x89) — Dark World Moblin / Taros -> Rex Dinosaur (GFX20) & Dino Torch (GFX23)!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x89,
        "Bestiaire Monde des Ténèbres 2/6 (sp:16) ← Rex & Dino Torch SMW (GFX20/23)",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &rex_h);
            write_3bpp_16x16_pub(raw, 0, 2, &rex_b);
            write_3bpp_16x16_pub(raw, 2, 0, &flip_h_16x16_pub(&rex_h));
            write_3bpp_16x16_pub(raw, 2, 2, &flip_h_16x16_pub(&rex_b));
            write_3bpp_16x16_pub(raw, 4, 0, &rex_sq);
            write_3bpp_16x16_pub(raw, 4, 2, &rex_b);
            write_3bpp_16x16_pub(raw, 6, 0, &dino_h);
            write_3bpp_16x16_pub(raw, 6, 2, &dino_b);
            write_3bpp_16x16_pub(raw, 8, 0, &torch1);
            write_3bpp_16x16_pub(raw, 10, 0, &torch2);
            write_3bpp_16x16_pub(raw, 8, 2, &flip_h_16x16_pub(&torch1));
            write_3bpp_16x16_pub(raw, 10, 2, &flip_h_16x16_pub(&torch2));
            write_3bpp_16x16_pub(raw, 12, 0, &rex_h);
            write_3bpp_16x16_pub(raw, 12, 2, &rex_b);
            write_3bpp_16x16_pub(raw, 14, 0, &torch1);
            write_3bpp_16x16_pub(raw, 14, 2, &torch2);
        },
    )? {
        ops += 1;
    }

    // 5. sp:17 (raw 0x8A) — Dark World Ropa / Snapdragon -> Piranha Plants & Ninjis!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x8A,
        "Bestiaire Monde des Ténèbres 3/6 (sp:17) ← Plantes Piranha & Ninjis SMW",
        free_cursor,
        free_end,
        &|raw| {
            for col in (2..10).step_by(2) {
                write_3bpp_16x16_pub(
                    raw,
                    col,
                    0,
                    if col % 4 == 0 { &piranha1 } else { &piranha2 },
                );
                write_3bpp_16x16_pub(raw, col, 2, if col % 4 == 0 { &ninji0 } else { &ninji1 });
            }
            write_3bpp_16x16_pub(raw, 10, 0, &piranha1);
            write_3bpp_16x16_pub(raw, 12, 0, &piranha2);
            write_3bpp_16x16_pub(raw, 10, 2, &ninji0);
            write_3bpp_16x16_pub(raw, 12, 2, &ninji1);
            write_3bpp_16x16_pub(raw, 14, 0, &flip_h_16x16_pub(&piranha1));
            write_3bpp_16x16_pub(raw, 14, 2, &flip_h_16x16_pub(&piranha2));
        },
    )? {
        ops += 1;
    }

    // 6. sp:18 (raw 0x8B) — Dark World Sluggula / Swamola -> Spike Tops (GFX04) & Big Boos (GFX11)!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x8B,
        "Bestiaire Monde des Ténèbres 4/6 (sp:18) ← Spike Tops & Big Boos SMW (GFX04/11)",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &spiketop1);
            write_3bpp_16x16_pub(raw, 2, 0, &spiketop2);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&spiketop1));
            write_3bpp_16x16_pub(raw, 6, 0, &flip_h_16x16_pub(&spiketop2));
            write_3bpp_16x16_pub(raw, 0, 2, &spark0);
            write_3bpp_16x16_pub(raw, 2, 2, &spark1);
            write_3bpp_16x16_pub(raw, 4, 2, &spiketop1);
            write_3bpp_16x16_pub(raw, 6, 2, &spiketop2);
            write_3bpp_16x16_pub(raw, 8, 0, &boo1);
            write_3bpp_16x16_pub(raw, 10, 0, &boo2);
            write_3bpp_16x16_pub(raw, 12, 0, &flip_h_16x16_pub(&boo1));
            write_3bpp_16x16_pub(raw, 8, 2, &boo2);
            write_3bpp_16x16_pub(raw, 10, 2, &boo1);
            write_3bpp_16x16_pub(raw, 12, 2, &flip_h_16x16_pub(&boo2));
        },
    )? {
        ops += 1;
    }

    // 7. sp:19 (raw 0x8C) — Dark World Zazak / Red Eyegore -> Sumo Bros (GFX09) & Magikoopas!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x8C,
        "Bestiaire Monde des Ténèbres 5/6 (sp:19) ← Sumo Bros & Magikoopas SMW (GFX09)",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 4, 0, &sumo1);
            write_3bpp_16x16_pub(raw, 6, 0, &sumo2);
            write_3bpp_16x16_pub(raw, 8, 0, &flip_h_16x16_pub(&sumo1));
            write_3bpp_16x16_pub(raw, 10, 0, &flip_h_16x16_pub(&sumo2));
            write_3bpp_16x16_pub(raw, 4, 2, &km_h0);
            write_3bpp_16x16_pub(raw, 6, 2, &km_b0);
            write_3bpp_16x16_pub(raw, 8, 2, &km_h1);
            write_3bpp_16x16_pub(raw, 10, 2, &km_b1);
            write_3bpp_16x16_pub(raw, 12, 2, &sumo1);
            write_3bpp_16x16_pub(raw, 14, 2, &sumo2);
        },
    )? {
        ops += 1;
    }

    // 8. sp:1A (raw 0x8D) — Dark World Bats / Keese / Gargoyles -> Swooper Bats & Paratroopas!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x8D,
        "Bestiaire Monde des Ténèbres 6/6 (sp:1A) ← Swoopers & Paratroopas SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &bat0);
            write_3bpp_16x16_pub(raw, 2, 0, &bat1);
            write_3bpp_16x16_pub(raw, 4, 0, &bat0);
            write_3bpp_16x16_pub(raw, 0, 2, &bat1);
            write_3bpp_16x16_pub(raw, 2, 2, &bat0);
            write_3bpp_16x16_pub(raw, 4, 2, &bat1);
            write_3bpp_16x16_pub(raw, 10, 0, &chuck_h);
            write_3bpp_16x16_pub(raw, 10, 2, &chuck_b);
            write_3bpp_16x16_pub(raw, 12, 0, &flip_h_16x16_pub(&bat0));
            write_3bpp_16x16_pub(raw, 14, 0, &flip_h_16x16_pub(&bat1));
            write_3bpp_16x16_pub(raw, 12, 2, &bat0);
            write_3bpp_16x16_pub(raw, 14, 2, &bat1);
        },
    )? {
        ops += 1;
    }

    // 9. sp:20 (raw 0x93) — Dungeon Wizzrobes & Bubbles -> SMW Magikoopas (Kamek) & Boos!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x93,
        "Bestiaire Donjons 1/8 (sp:20) ← Magikoopas Kamek & Boos SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &boo1);
            write_3bpp_16x16_pub(raw, 2, 0, &boo2);
            write_3bpp_16x16_pub(raw, 4, 0, &spark0);
            write_3bpp_16x16_pub(raw, 0, 2, &boo2);
            write_3bpp_16x16_pub(raw, 2, 2, &boo1);
            write_3bpp_16x16_pub(raw, 4, 2, &spark1);
            write_3bpp_16x16_pub(raw, 6, 0, &km_h0);
            write_3bpp_16x16_pub(raw, 6, 2, &km_b0);
            write_3bpp_16x16_pub(raw, 8, 0, &km_h1);
            write_3bpp_16x16_pub(raw, 8, 2, &km_b1);
            write_3bpp_16x16_pub(raw, 10, 0, &flip_h_16x16_pub(&km_h0));
            write_3bpp_16x16_pub(raw, 10, 2, &flip_h_16x16_pub(&km_b0));
            write_3bpp_16x16_pub(raw, 12, 0, &flip_h_16x16_pub(&km_h1));
            write_3bpp_16x16_pub(raw, 12, 2, &flip_h_16x16_pub(&km_b1));
        },
    )? {
        ops += 1;
    }

    // 10. sp:22 (raw 0x95) — Dungeon Mini-Helmasaur / Mimics -> Buzzy Beetles & Mechakoopas (GFX24)!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x95,
        "Bestiaire Donjons 2/8 (sp:22) ← Buzzy Beetles & Mechakoopas SMW (GFX24)",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &buzzy1);
            write_3bpp_16x16_pub(raw, 2, 0, &buzzy2);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&buzzy1));
            write_3bpp_16x16_pub(raw, 8, 0, &mecha1);
            write_3bpp_16x16_pub(raw, 10, 0, &mecha2);
            write_3bpp_16x16_pub(raw, 12, 0, &flip_h_16x16_pub(&mecha1));
            write_3bpp_16x16_pub(raw, 14, 0, &flip_h_16x16_pub(&mecha2));
            write_3bpp_16x16_pub(raw, 8, 2, &mecha2);
            write_3bpp_16x16_pub(raw, 10, 2, &mecha1);
            write_3bpp_16x16_pub(raw, 12, 2, &buzzy1);
            write_3bpp_16x16_pub(raw, 14, 2, &buzzy2);
        },
    )? {
        ops += 1;
    }

    // 11. sp:23 (raw 0x96) — Dungeon Popo / Stalfos Knight -> Dino Torch & Chargin' Chucks!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x96,
        "Bestiaire Donjons 3/8 (sp:23) ← Dino Torch & Chargin' Chucks SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &torch1);
            write_3bpp_16x16_pub(raw, 2, 0, &torch2);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&torch1));
            write_3bpp_16x16_pub(raw, 6, 0, &flip_h_16x16_pub(&torch2));
            write_3bpp_16x16_pub(raw, 0, 2, &chuck_h);
            write_3bpp_16x16_pub(raw, 2, 2, &chuck_b);
            write_3bpp_16x16_pub(raw, 4, 2, &flip_h_16x16_pub(&chuck_h));
            write_3bpp_16x16_pub(raw, 6, 2, &flip_h_16x16_pub(&chuck_b));
        },
    )? {
        ops += 1;
    }

    // 12. sp:24 (raw 0x97) — Dungeon Beamos & Guruguru Firebar -> Bill Blaster Turrets & SMW Sparky/Firebars!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x97,
        "Bestiaire Donjons 4/8 (sp:24) ← Tourelles Bill Blaster & Firebars Sparky SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &turret0);
            write_3bpp_16x16_pub(raw, 2, 0, &turret1);
            write_3bpp_16x16_pub(raw, 4, 0, &turret2);
            write_3bpp_16x16_pub(raw, 6, 0, &turret3);
            write_3bpp_16x16_pub(raw, 8, 0, &spark0);
            write_3bpp_16x16_pub(raw, 10, 0, &spark1);
            write_3bpp_16x16_pub(raw, 12, 0, &spark0);
            write_3bpp_16x16_pub(raw, 14, 0, &spark1);
            write_3bpp_16x16_pub(raw, 0, 2, &turret0);
            write_3bpp_16x16_pub(raw, 2, 2, &turret2);
            write_3bpp_16x16_pub(raw, 4, 2, &spark0);
            write_3bpp_16x16_pub(raw, 6, 2, &spark1);
        },
    )? {
        ops += 1;
    }

    // 13. sp:25 (raw 0x98) — Ice Palace Pengator, Freezor, Biri -> Ice Koopas & Frost Thwomps!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x98,
        "Bestiaire Palais de Glace 5/8 (sp:25) ← Koopas de Glace & Thwomps Gelés SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &ice0);
            write_3bpp_16x16_pub(raw, 2, 0, &ice1);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&ice0));
            write_3bpp_16x16_pub(raw, 6, 0, &flip_h_16x16_pub(&ice1));
            write_3bpp_16x16_pub(raw, 8, 0, &thwomp1);
            write_3bpp_16x16_pub(raw, 10, 0, &thwomp2);
            write_3bpp_16x16_pub(raw, 12, 0, &ice0);
            write_3bpp_16x16_pub(raw, 14, 0, &ice1);
            write_3bpp_16x16_pub(raw, 0, 2, &thwomp1);
            write_3bpp_16x16_pub(raw, 2, 2, &thwomp2);
            write_3bpp_16x16_pub(raw, 4, 2, &spark0);
            write_3bpp_16x16_pub(raw, 6, 2, &spark1);
            write_3bpp_16x16_pub(raw, 8, 2, &spark0);
            write_3bpp_16x16_pub(raw, 10, 2, &ice0);
            write_3bpp_16x16_pub(raw, 12, 2, &ice1);
            write_3bpp_16x16_pub(raw, 14, 2, &flip_h_16x16_pub(&ice0));
        },
    )? {
        ops += 1;
    }

    // 14. sp:26 (raw 0x99) — Dungeon Wizzrobe / Sluggula -> Magikoopas & Spike Tops!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x99,
        "Bestiaire Donjons 6/8 (sp:26) ← Magikoopas & Spike Tops SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &spiketop1);
            write_3bpp_16x16_pub(raw, 2, 0, &spiketop2);
            write_3bpp_16x16_pub(raw, 4, 0, &flip_h_16x16_pub(&spiketop1));
            write_3bpp_16x16_pub(raw, 6, 0, &km_h0);
            write_3bpp_16x16_pub(raw, 8, 0, &km_h1);
            write_3bpp_16x16_pub(raw, 10, 0, &flip_h_16x16_pub(&km_h0));
            write_3bpp_16x16_pub(raw, 12, 0, &spiketop1);
            write_3bpp_16x16_pub(raw, 14, 0, &spiketop2);
            write_3bpp_16x16_pub(raw, 6, 2, &km_b0);
            write_3bpp_16x16_pub(raw, 8, 2, &km_b1);
            write_3bpp_16x16_pub(raw, 10, 2, &flip_h_16x16_pub(&km_b0));
        },
    )? {
        ops += 1;
    }

    // 15. sp:27 (raw 0x9A) — Dungeon Chain Chomp (`(0,0)..(2,2)`) & Hokkubokku -> SMW Chain Chomp & Pokeys!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x9A,
        "Bestiaire Donjons 7/8 (sp:27) ← Chain Chomp Noir & Pokeys SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &chomp0);
            write_3bpp_16x16_pub(raw, 2, 0, &chomp1);
            write_3bpp_16x16_pub(raw, 0, 2, &flip_h_16x16_pub(&chomp0));
            write_3bpp_16x16_pub(raw, 2, 2, &flip_h_16x16_pub(&chomp1));
            write_3bpp_16x16_pub(raw, 6, 0, &pokey_h);
            write_3bpp_16x16_pub(raw, 8, 0, &pokey_b);
            write_3bpp_16x16_pub(raw, 10, 0, &pokey_h);
            write_3bpp_16x16_pub(raw, 6, 2, &pokey_b);
            write_3bpp_16x16_pub(raw, 8, 2, &pokey_b);
            write_3bpp_16x16_pub(raw, 10, 2, &thwomp1);
        },
    )? {
        ops += 1;
    }

    // 16. sp:2A (raw 0x9D) — USER BUG #4 FIX: Dungeon Terrorpin, Kodongo & KodongoFire!
    //     Every 16x16 slot is 100% self-contained & centered (ZERO sliced half-flames, ZERO leftover Zelda tiles!):
    //       (0..7,0..3)=Spike Tops & Buzzy Beetles, (8,0..3)=SMW Fire-Sparks,
    //       (10,0)/(12,0)=Centered SMW Podoboo Fireballs, (10,2)/(12,2)=Centered SMW Fire Dino-Torch walkers,
    //       (14,0)/(14,2)=SMW Sparky Bumpers!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x9D,
        "Bestiaire Donjons 8/8 (sp:2A) ← Bug #4 Fix: Podoboo Centrés, Dino-Torch, Spike Tops & Sparky SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &spiketop1);
            write_3bpp_16x16_pub(raw, 2, 0, &spiketop2);
            write_3bpp_16x16_pub(raw, 4, 0, &buzzy1);
            write_3bpp_16x16_pub(raw, 6, 0, &buzzy2);
            write_3bpp_16x16_pub(raw, 8, 0, &spark0);
            write_3bpp_16x16_pub(raw, 0, 2, &flip_h_16x16_pub(&spiketop1));
            write_3bpp_16x16_pub(raw, 2, 2, &flip_h_16x16_pub(&spiketop2));
            write_3bpp_16x16_pub(raw, 4, 2, &flip_h_16x16_pub(&buzzy1));
            write_3bpp_16x16_pub(raw, 6, 2, &flip_h_16x16_pub(&buzzy2));
            write_3bpp_16x16_pub(raw, 8, 2, &spark1);
            write_3bpp_16x16_pub(raw, 10, 0, &blargg1);
            write_3bpp_16x16_pub(raw, 12, 0, &blargg2);
            write_3bpp_16x16_pub(raw, 14, 0, &spark0);
            write_3bpp_16x16_pub(raw, 10, 2, &firedino0);
            write_3bpp_16x16_pub(raw, 12, 2, &firedino1);
            write_3bpp_16x16_pub(raw, 14, 2, &spark1);
        },
    )? {
        ops += 1;
    }

    Ok(ops)
}

// =============================================================================
// PART C: WORLDWIDE HYRULE / DARK WORLD / BOWSER'S CASTLE TILESETS (9 BG SHEETS!)
// =============================================================================

fn build_smw_dungeon_qblock_bg_16x16() -> [[u8; 16]; 16] {
    // Classic SMW '?' Prize Block tailored for ALTTP Dungeon BG palettes (indices 1..7)
    // 1=dark outline, 2=deep gold/amber, 3=mid gold, 4=bright gold/cream, 5=shadow, 6=brightest, 7=warm trim
    let mut g = Grid::new(16, 16);
    g.rect(0, 0, 16, 16, 1);
    g.rect(1, 1, 14, 14, 3);
    g.rect(2, 2, 12, 12, 4);
    // Corner SMW bolts
    for &(bx, by) in &[(2isize, 2), (13, 2), (2, 13), (13, 13)] {
        g.set(bx, by, 1);
    }
    // Crisp '?' emblem with drop shadow!
    let q_pts = [
        (5, 4),
        (6, 3),
        (7, 3),
        (8, 3),
        (9, 3),
        (10, 4),
        (10, 5),
        (10, 6),
        (9, 7),
        (8, 8),
        (7, 8),
        (7, 9),
        (7, 11),
        (7, 12),
        (8, 11),
        (8, 12),
    ];
    for &(qx, qy) in &q_pts {
        g.set(qx + 1, qy + 1, 1);
    }
    for &(qx, qy) in &q_pts {
        g.set(qx, qy, 6);
    }
    g.to_16x16()
}

fn build_smw_on_solid_block() -> [[u8; 16]; 16] {
    let mut px = [[0u8; 16]; 16];
    for y in 0..16 {
        for x in 0..16 {
            if x == 0 || y == 0 {
                px[y][x] = 6;
            } else if x == 15 || y == 15 {
                px[y][x] = 1;
            } else if x == 1 || y == 1 {
                px[y][x] = 5;
            } else if x == 14 || y == 14 {
                px[y][x] = 2;
            } else {
                px[y][x] = 4;
            }
        }
    }
    for &(cx, cy) in &[(2, 2), (13, 2), (2, 13), (13, 13)] {
        px[cy][cx] = 7;
        px[cy + 1][cx] = 1;
    }
    // "ON"
    for y in 5..=10 {
        px[y][4] = 7;
        px[y][7] = 7;
    }
    px[5][5] = 7;
    px[5][6] = 7;
    px[10][5] = 7;
    px[10][6] = 7;
    for y in 5..=10 {
        px[y][9] = 7;
        px[y][12] = 7;
    }
    px[6][10] = 7;
    px[7][11] = 7;
    px[8][11] = 7;
    px[9][11] = 7;
    px
}

fn build_smw_off_solid_block() -> [[u8; 16]; 16] {
    let mut px = [[0u8; 16]; 16];
    for y in 0..16 {
        for x in 0..16 {
            if x == 0 || y == 0 {
                px[y][x] = 6;
            } else if x == 15 || y == 15 {
                px[y][x] = 1;
            } else if x == 1 || y == 1 {
                px[y][x] = 5;
            } else if x == 14 || y == 14 {
                px[y][x] = 2;
            } else {
                px[y][x] = 4;
            }
        }
    }
    for &(cx, cy) in &[(2, 2), (13, 2), (2, 13), (13, 13)] {
        px[cy][cx] = 7;
        px[cy + 1][cx] = 1;
    }
    // "OFF"
    for y in 5..=10 {
        px[y][2] = 7;
        px[y][5] = 7;
    }
    px[5][3] = 7;
    px[5][4] = 7;
    px[10][3] = 7;
    px[10][4] = 7;
    for y in 5..=10 {
        px[y][7] = 7;
    }
    px[5][8] = 7;
    px[5][9] = 7;
    px[7][8] = 7;
    for y in 5..=10 {
        px[y][11] = 7;
    }
    px[5][12] = 7;
    px[5][13] = 7;
    px[7][12] = 7;
    px
}

fn build_smw_dotted_block() -> [[u8; 16]; 16] {
    let mut px = [[0u8; 16]; 16];
    for i in 0..16 {
        if (i / 2) % 2 == 0 {
            px[0][i] = 6;
            px[1][i] = 1;
            px[15][i] = 1;
            px[i][0] = 6;
            px[i][1] = 1;
            px[i][15] = 1;
        }
    }
    for &x in &[0, 1, 2, 13, 14, 15] {
        px[0][x] = 6;
        px[15][x] = 1;
    }
    for &y in &[0, 1, 2, 13, 14, 15] {
        px[y][0] = 6;
        px[y][15] = 1;
    }
    px
}

fn build_smw_crystal_switch_orb(is_off: bool) -> [[u8; 16]; 16] {
    let base_block = if is_off {
        build_smw_off_solid_block()
    } else {
        build_smw_on_solid_block()
    };
    let mut px = base_block;
    // Sleek metallic pedestal mount at bottom 3 rows
    for x in 3..13 {
        px[13][x] = 6;
        px[14][x] = 2;
        px[15][x] = 1;
    }
    px
}

fn build_stone_bowser_statue_32x32() -> Grid {
    // Carved Stone SMW Bowser Statue (front/profile gargoyle replacement in EVERY dungeon!)
    let mut g = Grid::new(32, 32);
    // Stone pedestal base
    g.rect(4, 26, 24, 5, 2);
    g.rect(5, 27, 22, 3, 4);
    g.rect(3, 30, 26, 2, 1);
    // Stone Bowser shell & torso
    g.ellipse_o(16.0, 19.0, 10.0, 8.0, 3, 1);
    g.ellipse(16.0, 19.0, 7.0, 6.0, 4);
    // Ribbed stone belly lines
    g.rect(11, 16, 10, 1, 2);
    g.rect(11, 19, 10, 1, 2);
    g.rect(11, 22, 10, 1, 2);
    // Fierce horned stone Bowser head on top!
    g.tri(6, 2, 4, 8, 10, 8, 6); // left curved horn
    g.tri(26, 2, 22, 8, 28, 8, 6); // right curved horn
    g.tri(16, 1, 12, 6, 20, 6, 2); // mohawk stone crest
    g.ellipse_o(16.0, 9.5, 8.0, 5.5, 4, 1);
    g.rect(11, 7, 3, 3, 1);
    g.set(12, 8, 6); // stone eyes
    g.rect(18, 7, 3, 3, 1);
    g.set(19, 8, 6);
    g.rect(11, 11, 10, 3, 2); // grimacing jaw
    g.set(12, 12, 6);
    g.set(19, 12, 6); // stone fangs!
                      // Spikes on shoulders
    g.tri(5, 16, 2, 20, 7, 20, 6);
    g.tri(27, 16, 25, 20, 30, 20, 6);
    g.outline(1);
    g
}

fn build_stone_thwomp_pillar_16x32() -> Grid {
    // Classic SMW Grimacing Stone Thwomp Pillar (for Dungeon Statues bg:18 & bg:19!)
    let mut g = Grid::new(16, 32);
    g.rect(1, 2, 14, 28, 1);
    g.rect(2, 3, 12, 26, 3);
    g.rect(3, 4, 10, 24, 4);
    // Spiky stone perimeter bumps
    for &sy in &[4isize, 10, 16, 22, 27] {
        g.set(0, sy, 6);
        g.set(15, sy, 6);
    }
    // Angry Thwomp furrowed brows & glowing eyes
    g.rect(3, 9, 4, 2, 1);
    g.rect(9, 9, 4, 2, 1);
    g.rect(4, 11, 3, 3, 6);
    g.set(5, 12, 1);
    g.rect(9, 11, 3, 3, 6);
    g.set(10, 12, 1);
    // Gritting teeth grimace
    g.rect(3, 18, 10, 5, 1);
    for x in (4..12).step_by(2) {
        g.rect(x, 19, 1, 3, 6);
    }
    g
}

fn build_haunted_smw_bush_half_8x16() -> ([[u8; 8]; 8], [[u8; 8]; 8]) {
    // Haunted Dark World SMW Smiling Hill Bush (left 8x16 half, H-mirrored by ALTTP!)
    let mut g = Grid::new(8, 16);
    g.ellipse_o(7.5, 8.5, 7.2, 7.0, 2, 1);
    g.ellipse(7.5, 7.2, 5.5, 5.2, 3);
    g.ellipse(7.0, 5.5, 3.5, 3.0, 4);
    // Spooky Ghost House slanted oval eye!
    g.rect(4, 5, 2, 4, 1);
    g.set(4, 5, 6);
    // Mischievous ridge
    g.rect(3, 11, 5, 2, 1);
    let mut top = [[0u8; 8]; 8];
    let mut bot = [[0u8; 8]; 8];
    for y in 0..8 {
        for x in 0..8 {
            top[y][x] = g.px[y * 8 + x];
            bot[y][x] = g.px[(y + 8) * 8 + x];
        }
    }
    (top, bot)
}

fn build_smw_skull_brick_half_8x16() -> ([[u8; 8]; 8], [[u8; 8]; 8]) {
    // Bowser's Castle Heavy Skull Brick Block (left 8x16 half, H-mirrored!)
    let mut g = Grid::new(8, 16);
    g.rect(0, 0, 8, 16, 1);
    g.rect(1, 1, 7, 14, 3);
    g.rect(2, 2, 6, 12, 2);
    // Brick mortar lines + cute Bowser skull center
    g.rect(1, 7, 7, 1, 1);
    g.ellipse(7.5, 7.5, 3.2, 3.5, 6); // bright skull face
    g.rect(5, 6, 2, 2, 1); // eye socket
    g.set(6, 10, 1); // tooth
    let mut top = [[0u8; 8]; 8];
    let mut bot = [[0u8; 8]; 8];
    for y in 0..8 {
        for x in 0..8 {
            top[y][x] = g.px[y * 8 + x];
            bot[y][x] = g.px[(y + 8) * 8 + x];
        }
    }
    (top, bot)
}

fn patch_worldwide_bg_tilesets(
    rom_z: &mut SnesRom,
    donor: &SnesRom,
    sess: &mut SwapSession,
    free_cursor: &mut usize,
    free_end: usize,
) -> Result<usize, RomError> {
    let mut ops = 0usize;

    let qblock_bg = build_smw_dungeon_qblock_bg_16x16();
    let bowser_statue = build_stone_bowser_statue_32x32();
    let thwomp_pillar = build_stone_thwomp_pillar_16x32();
    let (hbush_top, hbush_bot) = build_haunted_smw_bush_half_8x16();
    let (skull_top, skull_bot) = build_smw_skull_brick_half_8x16();

    // Load SMW GFX00 (Turn Block / Message Block) & GFX18 (Bowser's Castle Masonry!) & GFX07 (Ghost House!)
    let g00 = load_smw_3bpp_sheet(&donor.data, 0x00).map(|(d, _, _)| d);
    let g18 = load_smw_3bpp_sheet(&donor.data, 0x18).map(|(d, _, _)| d);
    let g07 = load_smw_3bpp_sheet(&donor.data, 0x07).map(|(d, _, _)| d);

    // 1. bg:3F (raw 0x3F) — DARK WORLD OVERWORLD BUSHES, ROCKS, SIGNS & FLOWERS ("Valley of Bowser"!)
    // Exact mirror of Light World bg:3E layout!
    if let Some(ref g00_buf) = g00 {
        const LUT_DW_TB: [u8; 8] = [0, 6, 1, 2, 3, 4, 3, 2];
        let tb = remap_16x16_pub(&read_3bpp_16x16(g00_buf, 0, 4), &LUT_DW_TB);
        let msg = remap_16x16_pub(&read_3bpp_16x16(g00_buf, 4, 6), &LUT_DW_TB);
        let split_left = |src: &[[u8; 16]; 16]| -> ([[u8; 8]; 8], [[u8; 8]; 8]) {
            let (mut t, mut b) = ([[0u8; 8]; 8], [[0u8; 8]; 8]);
            for y in 0..8 {
                for x in 0..8 {
                    t[y][x] = src[y][x];
                    b[y][x] = src[y + 8][x];
                }
            }
            (t, b)
        };
        let (tb_t, tb_b) = split_left(&tb);
        let (msg_t, msg_b) = split_left(&msg);

        let (pipe_t, pipe_b) = crate::mario_ui::build_smw_ow_warp_pipe_half_8x16();
        if patch_alttp_raw_sheet_pub(
            rom_z, sess, 0x3F,
            "Monde des Ténèbres Décors (bg:3F) ← Tuyaux Warp Bowser (0x21B), Buissons Hantés SMW, Blocs Turn/Crâne & Message Blocks",
            free_cursor, free_end,
            &|raw| {
                write_3bpp_8x8_pub(raw, 0, 0, &hbush_top); // Haunted Smiling Bush 1
                write_3bpp_8x8_pub(raw, 0, 1, &hbush_bot);
                write_3bpp_8x8_pub(raw, 3, 0, &hbush_top); // Haunted Smiling Bush 2
                write_3bpp_8x8_pub(raw, 3, 1, &hbush_bot);
                write_3bpp_8x8_pub(raw, 2, 0, &msg_t);     // Dark World Sign -> SMW Message Block!
                write_3bpp_8x8_pub(raw, 2, 1, &msg_b);
                write_3bpp_8x8_pub(raw, 2, 2, &tb_t);      // Liftable Rock (m16 0x20F) -> SMW Turn-Block!
                write_3bpp_8x8_pub(raw, 2, 3, &tb_b);
                write_3bpp_8x8_pub(raw, 0, 2, &pipe_t);    // Dark World Portal Pillar (m16 0x21B) -> Physical Bowser Warp Pipe!
                write_3bpp_8x8_pub(raw, 0, 3, &pipe_b);
                write_3bpp_8x8_pub(raw, 3, 2, &skull_top); // Heavy Rock (m16 0x239) -> Bowser Castle Skull Block!
                write_3bpp_8x8_pub(raw, 3, 3, &skull_bot);
            },
        )? { ops += 1; }
    }

    // 2. bg:0D (raw 0x0D) — GANON'S TOWER -> BOWSER'S FINAL CASTLE!
    //    bg:0B (raw 0x0B) — Skull Woods / Turtle Rock
    //    bg:0C (raw 0x0C) — Palace of Darkness / Thieves' Town
    //    bg:06 (raw 0x06) — Hyrule Castle
    //    Add gleaming SMW '?' Blocks at cols 12..15 row 0 (same push/treasure block slots as bg:08/09/0A!)
    //    + SMW Bowser's Castle Stone Masonry accents from GFX18 / Ghost House GFX07!
    const LUT_BG_STONE: [u8; 8] = [0, 6, 1, 2, 3, 4, 5, 2];
    let castle_brick = g18
        .as_deref()
        .map(|g| smw_tile(g, 0, 0, &LUT_BG_STONE))
        .unwrap_or(qblock_bg);
    let ghost_win = g07
        .as_deref()
        .map(|g| smw_tile(g, 0, 0, &LUT_BG_STONE))
        .unwrap_or(castle_brick);

    for &(bg_id, label, use_ghost) in &[
        (
            0x0Dusize,
            "Tour de Ganon → CHÂTEAU FINAL DE BOWSER (bg:0D) ← Blocs ? & Maçonnerie SMW GFX18",
            false,
        ),
        (
            0x0Busize,
            "Donjons Skull Woods / Turtle Rock (bg:0B) ← Blocs ? & Briques Château SMW",
            true,
        ),
        (
            0x0Cusize,
            "Donjons Palais Ténèbres / Voleurs (bg:0C) ← Blocs ? & Briques Château SMW",
            false,
        ),
        (
            0x06usize,
            "Château d'Hyrule → Château de Peach (bg:06) ← Blocs ? & Maçonnerie SMW",
            false,
        ),
    ] {
        if patch_alttp_raw_sheet_pub(rom_z, sess, bg_id, label, free_cursor, free_end, &|raw| {
            // Gleaming SMW '?' Blocks on push-block / prize-block tile slots (cols 12..15 row 0)
            write_3bpp_16x16_pub(raw, 12, 0, &qblock_bg);
            write_3bpp_16x16_pub(raw, 14, 0, &qblock_bg);
            // Castle masonry decorative floor/wall accent at (10,2)
            if bg_id == 0x0D {
                // Bowser's Final Castle also gets a carved Bowser Floor Emblem at (10,0)!
                write_3bpp_16x16_pub(raw, 10, 0, &castle_brick);
            } else if use_ghost {
                write_3bpp_16x16_pub(raw, 10, 0, &ghost_win);
            }
        })? {
            ops += 1;
        }
    }

    // 3. bg:18 (raw 0x18) & bg:19 (raw 0x19) — DUNGEON STATUES ACROSS EVERY DUNGEON -> BOWSER STATUES & THWOMP PILLARS!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x18,
        "Statues de Donjons 1/2 (bg:18) ← Statues de Pierre Roi Bowser & Piliers Thwomp SMW",
        free_cursor,
        free_end,
        &|raw| {
            // 32x32 Carved Stone Bowser Statue at cols 0..3 rows 0..3!
            write_3bpp_16x16_pub(raw, 0, 0, &bowser_statue.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 2, 0, &bowser_statue.slice_16x16(16, 0));
            write_3bpp_16x16_pub(raw, 0, 2, &bowser_statue.slice_16x16(0, 16));
            write_3bpp_16x16_pub(raw, 2, 2, &bowser_statue.slice_16x16(16, 16));
            // 16x32 Stone Thwomp Pillar at cols 4..5 rows 0..3!
            write_3bpp_16x16_pub(raw, 4, 0, &thwomp_pillar.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 4, 2, &thwomp_pillar.slice_16x16(0, 16));
        },
    )? {
        ops += 1;
    }

    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x19,
        "Statues de Donjons 2/2 (bg:19) ← Statues de Pierre Roi Bowser & Piliers Thwomp SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &bowser_statue.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 2, 0, &bowser_statue.slice_16x16(16, 0));
            write_3bpp_16x16_pub(raw, 0, 2, &bowser_statue.slice_16x16(0, 16));
            write_3bpp_16x16_pub(raw, 2, 2, &bowser_statue.slice_16x16(16, 16));
            write_3bpp_16x16_pub(raw, 4, 0, &thwomp_pillar.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 4, 2, &thwomp_pillar.slice_16x16(0, 16));
        },
    )? {
        ops += 1;
    }

    // 4. bg:4D (raw 0x4D) — TOAD TOWN (Kakariko) HOUSE ROOFS -> SPOTTED MUSHROOM HOUSE ROOF TILES!
    // Add crisp circular white Toad Mushroom spots directly onto roof shingle tiles (cols 0..3 row 0)
    // while keeping structural wall/door alignment 100% intact!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x4D,
        "Maisons Village Cocorico → TOAD TOWN (bg:4D) : Toits Champignons à Pois Blancs SMW",
        free_cursor,
        free_end,
        &|raw| {
            let mut spot_roof = read_3bpp_16x16(raw, 0, 0);
            // Overlay crisp circular white mushroom cap spots (index 6/7 bright cream-white!)
            for y in 0..16isize {
                for x in 0..16isize {
                    let d1 = (x - 4) * (x - 4) + (y - 5) * (y - 5);
                    let d2 = (x - 12) * (x - 12) + (y - 11) * (y - 11);
                    if d1 <= 6 || d2 <= 6 {
                        spot_roof[y as usize][x as usize] = 6;
                    } else if d1 <= 9 || d2 <= 9 {
                        spot_roof[y as usize][x as usize] = 1;
                    }
                }
            }
            write_3bpp_16x16_pub(raw, 0, 0, &spot_roof);
            write_3bpp_16x16_pub(raw, 2, 0, &spot_roof);
        },
    )? {
        ops += 1;
    }

    // 4b. v0.20.0 ZRI-022 ELIMINATED — TOAD TOWN GOLDEN SUPER STAR MONUMENT (`raw 0x53` cols 14..15 rows 0..2 + Map16 cleanup)!
    //     Replaces Zelda's Kakariko Weathervane Bird Spire (`m32 0x0833` / `0x088B`: `m16 0x41A, 0x41D, 0x436, 0x437, 0x439`)
    //     with an unmistakable 16×24 16-bit Mushroom Kingdom Golden Super Star atop a Royal Red-Velvet Pedestal Cushion!
    //     Verified `AuxRow 0` (`BG Pal 2` in Toad Town): 0=grass, 1=dark outline, 2=bronze, 3=warm gold, 4=bright gold/cream,
    //     5=deep Mario red, 6=vibrant Mario red, 7=pure white.
    //     Also clears the weathervane-exclusive rooster head (`m16 0x41A, 0x41D`) & tail arrow (`m16 0x437`) to grass `0x0CED`.
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x53,
        "Monument Girouette Cocorico → MONUMENT SUPER ÉTOILE D'OR TOAD TOWN (bg:53 cols 14..15, ZRI-022 -> 0)",
        free_cursor,
        free_end,
        &|raw| {
            // 16x16 Gleaming SMW Golden Super Star (uses ONLY gold/white/outline indices 1,2,3,4,7 — ZERO stray red!)
            let star_rows: [&str; 16] = [
                ".......11.......",
                "......1771......",
                "......1471......",
                ".....147741.....",
                "1111114774111111",
                "1774447777444771",
                ".14477177177441.",
                "..134717717431..",
                "...1341771431...",
                "...1344774431...",
                "..133447744331..",
                "..123443344321..",
                ".12233111133221.",
                ".12211....11221.",
                ".111........111.",
                "................",
            ];
            // 16x8 Royal Red-Velvet & Gold-Trimmed Monument Plinth Cushion (uses royal red 5/6 + white trim 7 + gold 3/4!)
            let plinth_rows: [&str; 8] = [
                "...1111111111...",
                "..147777777741..",
                "..136667766631..",
                ".11566777766511.",
                ".14566677666541.",
                ".13555666655531.",
                "1111111111111111",
                "1234447777444321",
            ];
            let mut star_px = [[0u8; 16]; 16];
            for (y, row) in star_rows.iter().enumerate() {
                for (x, ch) in row.bytes().take(16).enumerate() {
                    star_px[y][x] = if ch == b'.' { 0 } else { ch - b'0' };
                }
            }
            write_3bpp_16x16_pub(raw, 14, 0, &star_px);
            let mut pl_l = [[0u8; 8]; 8];
            let mut pl_r = [[0u8; 8]; 8];
            for (y, row) in plinth_rows.iter().enumerate() {
                let bytes = row.as_bytes();
                for x in 0..8 {
                    pl_l[y][x] = if bytes[x] == b'.' { 0 } else { bytes[x] - b'0' };
                    pl_r[y][x] = if bytes[x + 8] == b'.' {
                        0
                    } else {
                        bytes[x + 8] - b'0'
                    };
                }
            }
            write_3bpp_8x8_pub(raw, 14, 2, &pl_l);
            write_3bpp_8x8_pub(raw, 15, 2, &pl_r);
        },
    )? {
        ops += 1;
    }
    // Erase leftover rooster head (m16 0x41A TR/BR, m16 0x41D TR) & weathervane arrow tail (m16 0x437 TL/BL)
    // in OW Map16 table (PC 0x078000). Verified these 3 Map16 IDs are used ONLY by Toad Town statue m32 0x0833 & 0x088B!
    const OW_MAP16_BASE: usize = 0x078000;
    let clear_m16_patches: [(usize, [u16; 4], &str); 3] = [
        (
            0x41A,
            [0x0CED, 0x0CED, 0x0CED, 0x0CED],
            "Clear Toad Town Weathervane Rooster Head (m16 0x41A -> grass)",
        ),
        (
            0x41D,
            [0x0CED, 0x0CED, 0x08AA, 0x0D44],
            "Clear Toad Town Weathervane Rooster Neck (m16 0x41D TR -> grass, keep pedestal corner)",
        ),
        (
            0x437,
            [0x0CED, 0x0CED, 0x0CED, 0x0CED],
            "Clear Toad Town Weathervane Arrow Tail (m16 0x437 -> grass)",
        ),
    ];
    for (mid, words, desc) in clear_m16_patches {
        let mut buf = [0u8; 8];
        for (i, &w) in words.iter().enumerate() {
            buf[i * 2..i * 2 + 2].copy_from_slice(&w.to_le_bytes());
        }
        sess.swap_custom_bytes(
            rom_z,
            OW_MAP16_BASE + mid * 8,
            0,
            buf.to_vec(),
            desc.to_string(),
            crate::swapper::SwapKind::CodePatch { byte_count: 8 },
        )?;
        ops += 1;
    }

    // 5. bg:4C (raw 0x4C) — Castle / Sanctuary Exterior -> SMW Castle Battlement Crest!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x4C,
        "Extérieur Château & Sanctuaire (bg:4C) ← Blason Étoile & Maçonnerie SMW",
        free_cursor,
        free_end,
        &|raw| {
            write_3bpp_16x16_pub(raw, 0, 0, &castle_brick);
        },
    )? {
        ops += 1;
    }

    // 6. bg:0F (raw 0x0F) — DUNGEON CRYSTAL SWITCHES & SOLID/DOTTED BARRIERS -> SMW ON/OFF SWITCH BLOCKS!
    let on_block = build_smw_on_solid_block();
    let off_block = build_smw_off_solid_block();
    let dot_block = build_smw_dotted_block();
    let switch_on = build_smw_crystal_switch_orb(false);
    let switch_off = build_smw_crystal_switch_orb(true);

    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x0F,
        "Interrupteurs et Barrières de Donjons (bg:0F) ← Blocs ON/OFF Solides et Pointillés SMW",
        free_cursor,
        free_end,
        &|raw| {
            // Rows 0..1: Raised solid and lowered dotted barriers (cols 0..7)
            write_3bpp_16x16_pub(raw, 0, 0, &on_block);
            write_3bpp_16x16_pub(raw, 2, 0, &dot_block);
            write_3bpp_16x16_pub(raw, 4, 0, &off_block);
            write_3bpp_16x16_pub(raw, 6, 0, &dot_block);

            // Rows 2..3: Crystal Switch orb (cols 0..3)
            write_3bpp_16x16_pub(raw, 0, 2, &switch_on);
            write_3bpp_16x16_pub(raw, 2, 2, &switch_off);
        },
    )? {
        ops += 1;
    }

    // 7. bg:29 (raw 0x29) — DARK WORLD PYRAMID EXTERIOR -> STONE BOWSER STATUES & THWOMP PILLARS!
    if patch_alttp_raw_sheet_pub(
        rom_z,
        sess,
        0x29,
        "Extérieur Pyramide Monde Ténèbres (bg:29) ← Statues de Pierre Roi Bowser SMW",
        free_cursor,
        free_end,
        &|raw| {
            // Flanking gargoyle statues at cols 10..13 rows 0..3 -> 32x32 Carved Stone Bowser Statue!
            write_3bpp_16x16_pub(raw, 10, 0, &bowser_statue.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 12, 0, &bowser_statue.slice_16x16(16, 0));
            write_3bpp_16x16_pub(raw, 10, 2, &bowser_statue.slice_16x16(0, 16));
            write_3bpp_16x16_pub(raw, 12, 2, &bowser_statue.slice_16x16(16, 16));

            // Flanking pillar at cols 14..15 rows 0..3 -> 16x32 Stone Thwomp Pillar!
            write_3bpp_16x16_pub(raw, 14, 0, &thwomp_pillar.slice_16x16(0, 0));
            write_3bpp_16x16_pub(raw, 14, 2, &thwomp_pillar.slice_16x16(0, 16));
        },
    )? {
        ops += 1;
    }

    // 8. v0.7.0 — DISTINCT DARK WORLD ARTISTIC IDENTITY ("BOWSER'S CONQUERED VOLCANIC KINGDOM"!)
    //    Transforms Dark World Main Overworld Palette (`OWMainPal[1]` @ 0x0DE70E, 70B) and
    //    Dark World Death Mountain (`OWMainPal[3]` @ 0x0DE79A, 70B) from muddy olive-brown into an
    //    unmistakable SMW Valley of Bowser Volcanic Indigo-Obsidian, Deep Crimson-Plum Turf, Charcoal
    //    Basalt Cliffs, and Glowing Magma-Amber stone highlights — completely distinct from Light World!
    let rgb555 = |r: u16, g: u16, b: u16| -> u16 { (r >> 3) | ((g >> 3) << 5) | ((b >> 3) << 10) };
    if 0x0DE70E + 70 <= rom_z.data.len() {
        let mut dw_main = rom_z.data[0x0DE70E..0x0DE70E + 70].to_vec();
        let set_c = |buf: &mut [u8], idx: usize, col: u16| {
            let b = col.to_le_bytes();
            buf[idx * 2] = b[0];
            buf[idx * 2 + 1] = b[1];
        };
        set_c(&mut dw_main, 0, rgb555(32, 24, 48)); // obsidian outline
        set_c(&mut dw_main, 1, rgb555(56, 40, 72)); // volcanic basalt shadow
        set_c(&mut dw_main, 2, rgb555(88, 60, 96)); // basalt mid cliff
        set_c(&mut dw_main, 3, rgb555(128, 88, 112)); // basalt top rim
        set_c(&mut dw_main, 4, rgb555(96, 48, 88)); // conquered dark-plum turf shade
        set_c(&mut dw_main, 5, rgb555(144, 72, 104)); // conquered volcanic rose-plum turf
        set_c(&mut dw_main, 6, rgb555(192, 120, 72)); // volcanic magma-ochre ledge highlight
        set_c(&mut dw_main, 7, rgb555(32, 24, 48));
        set_c(&mut dw_main, 8, rgb555(64, 44, 68));
        set_c(&mut dw_main, 9, rgb555(104, 64, 72));
        set_c(&mut dw_main, 10, rgb555(144, 88, 72));
        set_c(&mut dw_main, 11, rgb555(176, 96, 56)); // volcanic rust path
        set_c(&mut dw_main, 12, rgb555(216, 136, 64)); // magma-amber path highlight
        set_c(&mut dw_main, 13, rgb555(184, 112, 64));
        sess.swap_custom_bytes(
            rom_z,
            0x0DE70E,
            0x0DE70E,
            dw_main,
            "Monde des Ténèbres → ROYAUME VOLCANIQUE DE BOWSER (OWMainPal[1] @ 0x0DE70E) : Obsidienne, Pourpre & Magma SMW".into(),
            crate::swapper::SwapKind::PaletteBgr555 { color_count: 35 },
        )?;
        ops += 1;
    }
    if 0x0DE79A + 70 <= rom_z.data.len() {
        let mut dw_dm = rom_z.data[0x0DE79A..0x0DE79A + 70].to_vec();
        let set_c = |buf: &mut [u8], idx: usize, col: u16| {
            let b = col.to_le_bytes();
            buf[idx * 2] = b[0];
            buf[idx * 2 + 1] = b[1];
        };
        set_c(&mut dw_dm, 0, rgb555(24, 16, 32)); // volcanic ash black
        set_c(&mut dw_dm, 1, rgb555(64, 32, 48)); // charred crimson basalt
        set_c(&mut dw_dm, 2, rgb555(104, 48, 56)); // dark magma rock
        set_c(&mut dw_dm, 3, rgb555(152, 72, 56)); // glowing lava ridge
        set_c(&mut dw_dm, 4, rgb555(112, 40, 48)); // volcanic peak ground
        set_c(&mut dw_dm, 5, rgb555(168, 64, 48)); // ember-lit ash ground
        set_c(&mut dw_dm, 6, rgb555(232, 128, 48)); // bright magma lava highlight
        sess.swap_custom_bytes(
            rom_z,
            0x0DE79A,
            0x0DE79A,
            dw_dm,
            "Montagne Ténèbres → PICS DE LAVE DE BOWSER (OWMainPal[3] @ 0x0DE79A) : Basalte Noir & Lave SMW".into(),
            crate::swapper::SwapKind::PaletteBgr555 { color_count: 35 },
        )?;
        ops += 1;
    }
    // v0.10.0/v0.20.0 — Light World Vanilla Dome / Chocolate Mountain (OWMainPal[2] @ 0x0DE754 + OW_BGColor0 @ 0x0DE654 + OWAuxPal):
    // Transform Zelda's desaturated grey-olive Death Mountain into warm SMW Vanilla Dome / Chocolate Mountain
    // terracotta-ochre crags, sunny sandstone plateaus, AND eliminate ALL olive-green square halos behind boulders!
    if 0x0DE754 + 70 <= rom_z.data.len() {
        let mut lw_dm = rom_z.data[0x0DE754..0x0DE754 + 70].to_vec();
        let set_c = |buf: &mut [u8], idx: usize, col: u16| {
            let b = col.to_le_bytes();
            buf[idx * 2] = b[0];
            buf[idx * 2 + 1] = b[1];
        };
        let dm_ground_shade = rgb555(168, 120, 76); // 0x25F5 sandy plateau shade
        let dm_ground_main = rgb555(216, 168, 104); // 0x36BB bright SMW Vanilla Dome ochre!
        let dm_ground_hi = rgb555(248, 216, 152); // 0x4F7F sunlit crest highlight
        set_c(&mut lw_dm, 0, rgb555(56, 36, 28)); // deep chocolate rock outline
        set_c(&mut lw_dm, 1, rgb555(104, 64, 44)); // SMW Chocolate Mountain shade
        set_c(&mut lw_dm, 2, rgb555(148, 92, 56)); // warm terracotta cliff face
        set_c(&mut lw_dm, 3, rgb555(192, 128, 72)); // sunlit Vanilla Dome stone
        set_c(&mut lw_dm, 4, dm_ground_shade);
        set_c(&mut lw_dm, 5, dm_ground_main);
        set_c(&mut lw_dm, 6, dm_ground_hi);
        set_c(&mut lw_dm, 7, rgb555(56, 36, 28));
        set_c(&mut lw_dm, 8, rgb555(112, 68, 48));
        set_c(&mut lw_dm, 9, rgb555(160, 100, 60));
        set_c(&mut lw_dm, 10, rgb555(208, 144, 84));
        // v0.20.0: Eliminate olive-grey 0x2611 / 0x2A53 ground bleed in Rows 3 & 4 (CGRAM pals 5 & 6)!
        set_c(&mut lw_dm, 25, dm_ground_shade); // 0x0DE786
        set_c(&mut lw_dm, 26, dm_ground_main); // 0x0DE788
        set_c(&mut lw_dm, 32, dm_ground_shade); // 0x0DE794
        set_c(&mut lw_dm, 33, dm_ground_main); // 0x0DE796
        set_c(&mut lw_dm, 34, dm_ground_hi); // 0x0DE798
        sess.swap_custom_bytes(
            rom_z,
            0x0DE754,
            0x0DE754,
            lw_dm,
            "Montagne Lumière → VANILLA DOME & CHOCOLATE MOUNTAIN (OWMainPal[2] @ 0x0DE754, 0 halos olives)".into(),
            crate::swapper::SwapKind::PaletteBgr555 { color_count: 35 },
        )?;
        ops += 1;

        // Patch Vanilla Dome Global BG Color 0 (0x0DE654: 0x2A53 -> 0x36BB) & OWAuxPal Death Mountain olive slots!
        for &(pc_col, new_col, label) in &[
            (
                0x0DE654usize,
                dm_ground_main,
                "Vanilla Dome Global BG Color 0 (0x0DE654) : Olive 0x2A53 -> Ocre SMW 0x36BB (0 halos rochers!)",
            ),
            (
                0x0DE972usize,
                dm_ground_main,
                "Vanilla Dome OWAuxPal Backdrop A (0x0DE972) : Olive 0x2A53 -> Ocre SMW 0x36BB",
            ),
            (
                0x0DE98Eusize,
                dm_ground_main,
                "Vanilla Dome OWAuxPal Backdrop B (0x0DE98E) : Olive 0x2A53 -> Ocre SMW 0x36BB",
            ),
            (
                0x0DE99Ausize,
                dm_ground_shade,
                "Vanilla Dome OWAuxPal Shade (0x0DE99A) : Olive 0x2611 -> Terre Cuite 0x25F5",
            ),
            (
                0x0DE99Cusize,
                dm_ground_main,
                "Vanilla Dome OWAuxPal Backdrop C (0x0DE99C) : Olive 0x2A53 -> Ocre SMW 0x36BB",
            ),
        ] {
            if pc_col + 2 <= rom_z.data.len() {
                sess.swap_custom_bytes(
                    rom_z,
                    pc_col,
                    pc_col,
                    new_col.to_le_bytes().to_vec(),
                    label.into(),
                    crate::swapper::SwapKind::PaletteBgr555 { color_count: 1 },
                )?;
                ops += 1;
            }
        }
    }
    // Dark World Pyramid of Power (`0x5B`, `0x5C`, `0x63` -> `OWAuxPal[17]` @ 0x0DEB36, 42 bytes = 21 colors):
    // Transform Zelda's golden-sand Egyptian Pyramid into BOWSER'S OBSIDIAN LAVA CITADEL!
    //   Row 0 (0..6): Volcanic magma sky & glowing ember crest highlights
    //   Row 1 (7..13): Dark obsidian masonry bricks + shadowed purple-slate stone
    //   Row 2 (14..20): Charred basalt steps, lava-amber trim & Bowser fortress relief!
    if 0x0DEB36 + 42 <= rom_z.data.len() {
        let mut dw_pyr = rom_z.data[0x0DEB36..0x0DEB36 + 42].to_vec();
        let set_c = |buf: &mut [u8], idx: usize, col: u16| {
            let b = col.to_le_bytes();
            buf[idx * 2] = b[0];
            buf[idx * 2 + 1] = b[1];
        };
        // Row 0: Volcanic citadel highlights & ember trim
        set_c(&mut dw_pyr, 0, rgb555(120, 40, 56));
        set_c(&mut dw_pyr, 1, rgb555(176, 64, 48));
        set_c(&mut dw_pyr, 2, rgb555(224, 112, 56));
        set_c(&mut dw_pyr, 3, rgb555(248, 192, 96));
        set_c(&mut dw_pyr, 4, rgb555(32, 24, 48));
        set_c(&mut dw_pyr, 5, rgb555(32, 24, 48));
        set_c(&mut dw_pyr, 6, rgb555(112, 32, 80));
        // Row 1: Obsidian fortress bricks & Bowser indigo-slate shadow
        set_c(&mut dw_pyr, 7, rgb555(32, 24, 40));
        set_c(&mut dw_pyr, 8, rgb555(64, 48, 72));
        set_c(&mut dw_pyr, 9, rgb555(96, 72, 104));
        set_c(&mut dw_pyr, 10, rgb555(136, 104, 136));
        set_c(&mut dw_pyr, 11, rgb555(144, 128, 176));
        set_c(&mut dw_pyr, 12, rgb555(184, 160, 208));
        set_c(&mut dw_pyr, 13, rgb555(112, 104, 152));
        // Row 2: Charred volcanic stonework + glowing crimson-gold Bowser trim
        set_c(&mut dw_pyr, 14, rgb555(40, 28, 44));
        set_c(&mut dw_pyr, 15, rgb555(80, 52, 68));
        set_c(&mut dw_pyr, 16, rgb555(120, 76, 84));
        set_c(&mut dw_pyr, 17, rgb555(160, 104, 96));
        set_c(&mut dw_pyr, 18, rgb555(200, 144, 104));
        set_c(&mut dw_pyr, 19, rgb555(96, 56, 64));
        set_c(&mut dw_pyr, 20, rgb555(64, 36, 48));
        sess.swap_custom_bytes(
            rom_z,
            0x0DEB36,
            0x0DEB36,
            dw_pyr,
            "Pyramide Ténèbres → CITADELLE D'OBSIDIENNE DE BOWSER (OWAuxPal[17] @ 0x0DEB36) : Pierre Volcanique & Lave SMW".into(),
            crate::swapper::SwapKind::PaletteBgr555 { color_count: 21 },
        )?;
        ops += 1;
    }

    // 9. v0.8.0 — DISTINCT KOOPALING FORTRESS ARCHITECTURAL PALETTES (verified via $07:FA90 -> DungPal @ 0x0DD734):
    //    Each DungPal entry is 180 B (6 rows × 15 BGR555 colors):
    //      Row 0 (+0x00, 0..6 & 8..14): Main Fortress Walls & Door Stonework
    //      Row 1 (+0x1E, 8..14):       Main Dungeon Floor Tiles
    //      Row 2 (+0x3C, 0..6 & 8..14): Secondary Walls, Pillars & Shadow Trim
    //    (Rows 4 & 5 stay 100% untouched so red/blue ON/OFF switches, torches & sprites stay razor-sharp!)
    //    - DungPal[8]  (0x0DDCD4, Morton's Lava Fortress / Palace of Darkness, Room 0x05A): Volcanic Basalt & Magma Amber
    //    - DungPal[9]  (0x0DDD88, Iggy's SMW Ghost House / Skull Woods, Room 0x029 & 0x059): Spooky Indigo-Plum Timber & Moonlit Floor
    //    - DungPal[12] (0x0DDFA4, Ludwig's Molten Mech Fortress / Turtle Rock, Room 0x0A4): Industrial Iron-Bronze & Lava Rivets
    let patch_dung_fortress = |rom: &mut SnesRom,
                               sess: &mut SwapSession,
                               base_pc: usize,
                               wall_ramp: [u16; 7],
                               floor_ramp: [u16; 7],
                               trim_ramp: [u16; 7],
                               desc: &str|
     -> Result<usize, RomError> {
        if base_pc + 90 <= rom.data.len() {
            let mut buf = rom.data[base_pc..base_pc + 90].to_vec();
            let put7 = |slice: &mut [u8], off: usize, cols: [u16; 7]| {
                for (i, c) in cols.iter().enumerate() {
                    let b = c.to_le_bytes();
                    slice[off + i * 2] = b[0];
                    slice[off + i * 2 + 1] = b[1];
                }
            };
            // Row 0 (+0x00): Upper walls (0..6) & doorway masonry (8..14 -> +16)
            put7(&mut buf, 0x00, wall_ramp);
            put7(&mut buf, 0x10, wall_ramp);
            // Row 1 (+0x1E): Preserve 0..6 (statues/torches), recolor 8..14 (+0x1E+16 = 0x2E) MAIN FLOOR!
            put7(&mut buf, 0x2E, floor_ramp);
            // Row 2 (+0x3C): Secondary wall trim (0..6) & lower floor shadow border (8..14 -> +0x4C)
            put7(&mut buf, 0x3C, trim_ramp);
            put7(&mut buf, 0x4C, floor_ramp);
            sess.swap_custom_bytes(
                rom,
                base_pc,
                base_pc,
                buf,
                desc.into(),
                crate::swapper::SwapKind::PaletteBgr555 { color_count: 45 },
            )?;
            return Ok(1);
        }
        Ok(0)
    };
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDCD4, // DungPal[8]: Morton's Lava Fortress (Palace of Darkness, Room 0x05A)
        [
            rgb555(40, 24, 32),   // deep volcanic basalt
            rgb555(80, 44, 48),   // dark magma brick
            rgb555(128, 64, 52),  // warm volcanic stone
            rgb555(184, 96, 60),  // ember-lit brick face
            rgb555(232, 144, 72), // glowing molten amber highlight
            rgb555(136, 80, 56),  // basalt trim
            rgb555(104, 56, 48),  // mortar accent
        ],
        [
            rgb555(48, 28, 36),   // obsidian floor outline
            rgb555(72, 40, 48),   // dark volcanic tile
            rgb555(96, 52, 56),   // charred slate tile
            rgb555(120, 68, 60),  // ember-warm basalt floor
            rgb555(88, 48, 52),   // tile seam
            rgb555(152, 88, 64),  // magma floor highlight
            rgb555(112, 60, 56),  // mid floor shade
        ],
        [
            rgb555(40, 24, 32),
            rgb555(88, 48, 48),
            rgb555(144, 72, 52),
            rgb555(200, 112, 64),
            rgb555(240, 168, 80),
            rgb555(224, 152, 64),
            rgb555(152, 88, 48),
        ],
        "Forteresse Volcanique de Morton (DungPal[8] @ 0x0DDCD4) : Basalte, Obsidienne & Ambre de Lave SMW",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDD88, // DungPal[9]: Iggy & Big Boo Haunted Ghost House (Skull Woods, Room 0x029 & 0x059)
        [
            rgb555(32, 24, 56),   // midnight ghost house shadow
            rgb555(64, 48, 96),   // spooky indigo timber
            rgb555(96, 72, 136),  // haunted violet planks
            rgb555(136, 104, 176),// moonlit lavender wood
            rgb555(184, 152, 224),// ghostly crest highlight
            rgb555(104, 80, 144), // violet trim
            rgb555(80, 64, 112),  // haunted frame
        ],
        [
            rgb555(40, 32, 64),   // spooky parquet outline
            rgb555(64, 56, 104),  // indigo ghost floor dark
            rgb555(80, 72, 128),  // indigo ghost floor mid
            rgb555(104, 96, 152), // moonlit ghost parquet
            rgb555(56, 48, 96),   // wood plank seam
            rgb555(120, 112, 168),// floor shimmer
            rgb555(88, 72, 128),  // mid shade
        ],
        [
            rgb555(32, 24, 56),
            rgb555(64, 48, 96),
            rgb555(104, 80, 144),
            rgb555(144, 112, 184),
            rgb555(192, 168, 232),
            rgb555(120, 96, 160),
            rgb555(88, 64, 120),
        ],
        "Maison Fantôme Big Boo & Iggy (DungPal[9] @ 0x0DDD88) : Bois Hanté Indigo & Parquet Lunaire SMW Ghost House",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDFA4, // DungPal[12]: Ludwig's Molten Mech Fortress (Turtle Rock, Room 0x0A4)
        [
            rgb555(32, 32, 44),   // dark forged iron
            rgb555(72, 56, 56),   // industrial gunmetal
            rgb555(120, 88, 64),  // riveted bronze armor
            rgb555(176, 128, 72), // gleaming mech brass
            rgb555(232, 184, 96), // golden steel sheen
            rgb555(144, 96, 64),  // copper pipe
            rgb555(104, 72, 56),  // iron trim
        ],
        [
            rgb555(40, 36, 48),   // steel grate outline
            rgb555(72, 60, 64),   // dark iron plating
            rgb555(96, 76, 72),   // riveted bronze floor
            rgb555(128, 96, 80),  // molten copper floor
            rgb555(64, 52, 56),   // floor seam
            rgb555(152, 112, 84), // metallic glint
            rgb555(104, 80, 72),  // mid steel shade
        ],
        [
            rgb555(232, 200, 128),
            rgb555(168, 120, 64),
            rgb555(208, 152, 72),
            rgb555(248, 200, 96),
            rgb555(56, 48, 60),
            rgb555(96, 80, 96),
            rgb555(136, 112, 120),
        ],
        "Forteresse Mécanique de Ludwig (DungPal[12] @ 0x0DDFA4) : Acier Forgé, Bronze & Rivets de Lave SMW",
    )?;

    // 10. v0.9.0 — COMPLETE ALL 5 REMAINING KOOPALING FORTRESS ARCHITECTURES (8/8 DUNGEONS BESPOKE SMW!):
    //     Verified directly from FR PAL ALTTP Palette Set Table `$07:FA90` (`$01:B609`):
    //     - DungPal[1]  (0x0DD7E8, Wendy's Coral Sea Palace, Room 0x006): SMW Turquoise Coral & Deep Azure Floor
    //     - DungPal[4]  (0x0DDA04, Lemmy's Star-Ice Circus Fortress, Room 0x0DE): Sparkling Glacial Frost-Cyan & Star Ice
    //     - DungPal[5]  (0x0DDAB8, Larry's Chocolate Desert Pyramid, Room 0x033): Warm SMW Sandstone & Golden Trim
    //     - DungPal[10] (0x0DDE3C, Roy's Midnight Koopa Castle, Room 0x0AC): Dark Obsidian-Slate & Royal Plum-Gold
    //     - DungPal[13] (0x0DE058, Bowser's Obsidian Lava Keep, Room 0x00D): Heavy Bowser Castle Slate & Magma Gold
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DD7E8, // DungPal[1]: Wendy's Coral Sea Palace (Swamp Palace, Room 0x006)
        [
            rgb555(24, 48, 72),    // deep sea coral shadow
            rgb555(40, 88, 128),   // oceanic stone wall
            rgb555(64, 136, 168),  // SMW turquoise reef stone
            rgb555(104, 184, 208), // sunlit aqua masonry
            rgb555(168, 232, 240), // sea-foam specular edge
            rgb555(176, 104, 120), // pink coral accent trim!
            rgb555(136, 72, 96),   // deep coral trim
        ],
        [
            rgb555(24, 48, 72),    // deep azure tile border
            rgb555(40, 80, 120),   // submerged stone dark
            rgb555(56, 112, 152),  // aquatic tile mid
            rgb555(80, 144, 184),  // bright water floor
            rgb555(36, 72, 112),   // tile seam
            rgb555(112, 176, 208), // water caustic highlight
            rgb555(152, 96, 112),  // warm coral accent
        ],
        [
            rgb555(24, 48, 72),
            rgb555(48, 96, 136),
            rgb555(72, 144, 176),
            rgb555(112, 192, 216),
            rgb555(184, 240, 248),
            rgb555(184, 112, 128),
            rgb555(136, 72, 96),
        ],
        "Palais Corallien de Wendy (DungPal[1] @ 0x0DD7E8) : Turquoise Marin, Azur & Corail SMW",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDA04, // DungPal[4]: Lemmy's Star-Ice Circus Fortress (Ice Palace, Room 0x0DE)
        [
            rgb555(32, 56, 104),   // deep glacial sapphire
            rgb555(56, 104, 192),  // crystal ice brick
            rgb555(96, 176, 240),  // electric SMW ice-cyan
            rgb555(168, 232, 248), // sparkling frost bevel
            rgb555(248, 248, 248), // pure snow glare
            rgb555(120, 144, 224), // periwinkle star-ice trim
            rgb555(88, 112, 192),  // cool shadow trim
        ],
        [
            rgb555(32, 56, 104),   // ice tile outline
            rgb555(64, 112, 184),  // frosted ice floor dark
            rgb555(96, 152, 216),  // smooth glacier tile
            rgb555(136, 192, 240), // gleaming skating floor
            rgb555(48, 88, 168),   // ice crack seam
            rgb555(176, 224, 248), // frost shimmer
            rgb555(80, 128, 200),  // mid crystal floor
        ],
        [
            rgb555(32, 56, 104),
            rgb555(64, 112, 200),
            rgb555(112, 184, 248),
            rgb555(240, 248, 248),
            rgb555(248, 136, 72), // warm circus star torch accent
            rgb555(144, 144, 248),
            rgb555(192, 208, 248),
        ],
        "Forteresse de Glace de Lemmy (DungPal[4] @ 0x0DDA04) : Cristal Glaciaire & Étoile SMW",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDAB8, // DungPal[5]: Larry's Sun-Baked Desert Pyramid (Desert Palace, Room 0x033)
        [
            rgb555(64, 40, 28),    // deep terracotta outline
            rgb555(120, 72, 44),   // SMW Chocolate Island clay
            rgb555(168, 104, 56),  // sun-baked sandstone brick
            rgb555(216, 152, 80),  // golden pyramid stone
            rgb555(248, 208, 128), // sunlit desert gold rim
            rgb555(160, 120, 64),  // warm ochre trim
            rgb555(120, 88, 48),   // shadow ochre trim
        ],
        [
            rgb555(56, 40, 28),   // sand tile seam
            rgb555(104, 76, 48),  // warm chocolate tile
            rgb555(136, 96, 60),  // sandstone floor
            rgb555(168, 124, 72), // sunlit temple sand
            rgb555(192, 136, 72), // golden inlaid border
            rgb555(152, 112, 64), // carved stone mid
            rgb555(112, 80, 52),  // floor shadow
        ],
        [
            rgb555(64, 40, 28),
            rgb555(128, 80, 48),
            rgb555(176, 112, 60),
            rgb555(224, 160, 88),
            rgb555(248, 216, 136),
            rgb555(144, 208, 96), // oasis emerald jewel trim
            rgb555(80, 152, 64),
        ],
        "Pyramide Solaire de Larry (DungPal[5] @ 0x0DDAB8) : Grès Chocolate Island & Or SMW",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DDE3C, // DungPal[10]: Roy's Midnight Koopa Castle (Thieves' Town, Room 0x0AC)
        [
            rgb555(36, 28, 48),    // midnight slate outline
            rgb555(72, 56, 96),    // dark Koopa castle brick
            rgb555(104, 80, 136),  // royal slate masonry
            rgb555(144, 112, 176), // lit violet-steel stone
            rgb555(208, 184, 232), // moonlit edge
            rgb555(184, 80, 136),  // Roy Koopa hot-magenta trim!
            rgb555(128, 56, 96),   // deep magenta accent
        ],
        [
            rgb555(36, 28, 48),   // castle tile seam
            rgb555(64, 52, 84),   // midnight floor dark
            rgb555(84, 68, 112),  // slate floor mid
            rgb555(108, 88, 136), // lit castle stone
            rgb555(152, 104, 80), // brass grate inlay
            rgb555(120, 96, 148), // floor shimmer
            rgb555(96, 72, 116),  // shadow tile
        ],
        [
            rgb555(36, 28, 48),
            rgb555(80, 60, 104),
            rgb555(112, 88, 144),
            rgb555(152, 120, 184),
            rgb555(216, 192, 240),
            rgb555(192, 88, 144),
            rgb555(136, 60, 104),
        ],
        "Château Nocturne de Roy (DungPal[10] @ 0x0DDE3C) : Ardoise Koopa & Magenta Royal SMW",
    )?;
    ops += patch_dung_fortress(
        rom_z,
        sess,
        0x0DE058, // DungPal[13]: Bowser's Obsidian Lava Keep (Ganon's Tower, Room 0x00D)
        [
            rgb555(28, 20, 28),    // obsidian black mortar
            rgb555(72, 40, 52),    // dark crimson castle stone
            rgb555(112, 64, 64),   // heavy Bowser fortress brick
            rgb555(168, 104, 76),  // torchlit magma stone
            rgb555(232, 176, 104), // molten gold crest
            rgb555(120, 88, 96),   // iron battlement trim
            rgb555(88, 64, 72),    // steel shadow
        ],
        [
            rgb555(32, 24, 32),  // obsidian floor outline
            rgb555(64, 48, 60),  // dark citadel tile
            rgb555(88, 64, 76),  // Bowser keep floor
            rgb555(112, 84, 92), // ember-lit stone floor
            rgb555(136, 56, 48), // glowing lava grate crack!
            rgb555(144, 96, 84), // warm torchlight reflection
            rgb555(72, 56, 68),  // mid obsidian shade
        ],
        [
            rgb555(28, 20, 28),
            rgb555(80, 44, 56),
            rgb555(128, 72, 68),
            rgb555(184, 120, 84),
            rgb555(240, 192, 112),
            rgb555(96, 192, 72), // Bowser emerald jewel accent
            rgb555(64, 136, 52),
        ],
        "Donjon d'Obsidienne de Bowser (DungPal[13] @ 0x0DE058) : Pierre Noire, Or & Lave SMW",
    )?;

    Ok(ops)
}

// =============================================================================
// PUBLIC ENTRY POINT: APPLY COMPLETE LOT 2 + LOT 3 MARIO WORLD TRANSFORMATION!
// =============================================================================

pub fn apply_mario_world_total_conversion(
    rom_z: &mut SnesRom,
    donor_smw: &SnesRom,
    sess: &mut SwapSession,
    free_cursor: &mut usize,
    free_end: usize,
) -> Result<usize, RomError> {
    let mut ops = 0usize;
    ops += patch_toad_town_npcs(rom_z, sess, free_cursor, free_end)?;
    ops += patch_smw_bestiary_expansion(rom_z, donor_smw, sess, free_cursor, free_end)?;
    ops += patch_worldwide_bg_tilesets(rom_z, donor_smw, sess, free_cursor, free_end)?;
    Ok(ops)
}
