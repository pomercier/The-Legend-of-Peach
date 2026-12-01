//! Project Mario Genesis — Permanent Rust **Mario Asset Purity Engine**.
//!
//! Performs exhaustive, hardware-accurate provenance auditing and Zelda texture
//! residue detection across:
//! - ALL **223** ALTTP raw GFX sheets (`0x00..=0xDE`: 209 compressed LZ2 sheets + 14 uncompressed animated 3bpp sheets)
//! - ALL **4** independent 4bpp Hero Sprite Banks (`$10` Mario, `$36` Luigi, `$37` Princess Peach, `$38` Captain Toad)
//! - Palette banks & Overworld Map32 / Map16 coverage
//! - Unused / unreferenced vanilla Zelda compressed GFX block purge verification
//!
//! Detection layers per `8×8` tile (anti-bypass, catches recolors, flips & slight edits!):
//! 1. **Exact Match** (`built_tile == zelda_tile`)
//! 2. **Flip Symmetry Match** (`id`, `H-flip`, `V-flip`, `HV-flip`)
//! 3. **Palette-Invariant / Color-Remapped Structural Match** (canonical index relabeling across all 4 flip symmetries)
//! 4. **Perceptual / Structural Near-Duplicate Match** (foreground silhouette IoU + canonical pixel similarity >= 90% on complex tiles)

use crate::disasm_dma::decompress_nintendo_lz2_with_endian;
use crate::mixer::find_alttp_raw_gfx_table;
use crate::rom::compute_sha256_hex;

/// Provenance classification for every audited graphical sheet/asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetProvenance {
    SmwDonorExtracted,
    MarioGenesisOriginal,
    NeutralBlankOrFont,
    UnreferencedPurged,
    ZeldaResidualBlocker,
}

impl AssetProvenance {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SmwDonorExtracted => "SMW_DONOR_EXTRACTED",
            Self::MarioGenesisOriginal => "MARIO_GENESIS_ORIGINAL",
            Self::NeutralBlankOrFont => "NEUTRAL_BLANK_OR_FONT",
            Self::UnreferencedPurged => "UNREFERENCED_PURGED",
            Self::ZeldaResidualBlocker => "ZELDA_RESIDUAL_BLOCKER",
        }
    }
}

/// Reason why a specific 8×8 tile was flagged as a Zelda graphical residue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidueReason {
    ExactMatch,
    FlipSymmetryMatch,
    PaletteRemapMatch,
    StructuralNearDuplicate,
}

impl ResidueReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ExactMatch => "EXACT_MATCH",
            Self::FlipSymmetryMatch => "FLIP_SYMMETRY_MATCH",
            Self::PaletteRemapMatch => "PALETTE_REMAP_MATCH",
            Self::StructuralNearDuplicate => "STRUCTURAL_NEAR_DUPLICATE",
        }
    }
}

/// High-level functional domain of an ALTTP raw GFX sheet (`0x00..=0xDE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetDomain {
    OverworldBg,
    DungeonBg,
    InteriorAuxBg,
    Animated3bpp,
    SpritesEnemiesNpcs,
    BossesAndBigSprites,
    ItemsHudFontMap,
}

impl SheetDomain {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OverworldBg => "OVERWORLD_BG",
            Self::DungeonBg => "DUNGEON_BG",
            Self::InteriorAuxBg => "INTERIOR_AUX_BG",
            Self::Animated3bpp => "ANIMATED_3BPP",
            Self::SpritesEnemiesNpcs => "SPRITES_ENEMIES_NPCS",
            Self::BossesAndBigSprites => "BOSSES_AND_BIG_SPRITES",
            Self::ItemsHudFontMap => "ITEMS_HUD_FONT_MAP",
        }
    }
}

/// Classify raw ALTTP GFX sheet index (`0x00..=0xDE`) into its functional domain.
pub fn classify_sheet_domain(raw_idx: usize) -> SheetDomain {
    match raw_idx {
        0x00..=0x17 | 0x3E..=0x45 | 0x4C..=0x4E | 0x52..=0x55 => SheetDomain::OverworldBg,
        0x18..=0x3D => SheetDomain::DungeonBg,
        0x46..=0x4B | 0x4F..=0x51 | 0x56..=0x72 => SheetDomain::InteriorAuxBg,
        0x73..=0x7E => SheetDomain::Animated3bpp,
        0x7F..=0xB2 => SheetDomain::SpritesEnemiesNpcs,
        0xB3..=0xC8 => SheetDomain::BossesAndBigSprites,
        _ => SheetDomain::ItemsHudFontMap,
    }
}

/// Tile-level residue finding inside a sheet or hero bank.
#[derive(Debug, Clone)]
pub struct TileResidueFinding {
    pub tile_index: usize,
    pub reason: ResidueReason,
    pub similarity_pct: f32,
}

/// Complete audit result for a single ALTTP raw GFX sheet (`0x00..=0xDE`).
#[derive(Debug, Clone)]
pub struct SheetPurityAudit {
    pub raw_idx: usize,
    pub domain: SheetDomain,
    pub bpp: u8,
    pub vanilla_pc: usize,
    pub built_pc: usize,
    pub decompressed_bytes: usize,
    pub total_tiles: usize,
    pub blank_tiles: usize,
    pub neutral_font_tiles: usize,
    pub pure_mario_tiles: usize,
    pub zelda_exact_matches: usize,
    pub zelda_flip_matches: usize,
    pub zelda_remap_matches: usize,
    pub zelda_near_dups: usize,
    pub vanilla_sha256: String,
    pub built_sha256: String,
    pub provenance: AssetProvenance,
    pub sample_findings: Vec<TileResidueFinding>,
}

impl SheetPurityAudit {
    pub fn total_zelda_residual_tiles(&self) -> usize {
        self.zelda_exact_matches
            + self.zelda_flip_matches
            + self.zelda_remap_matches
            + self.zelda_near_dups
    }

    pub fn is_clean(&self) -> bool {
        self.provenance != AssetProvenance::ZeldaResidualBlocker
            && self.total_zelda_residual_tiles() == 0
    }
}

/// Audit result for one 28 KiB 4bpp Playable Hero Sprite Bank.
#[derive(Debug, Clone)]
pub struct HeroBankAudit {
    pub hero_name: String,
    pub char_id: u8,
    pub bank_hex: u8,
    pub pc_start: usize,
    pub byte_len: usize,
    pub total_tiles: usize,
    pub non_blank_tiles: usize,
    pub zelda_residual_tiles: usize,
    pub diff_tiles_vs_mario: usize,
    pub sha256: String,
    pub provenance: AssetProvenance,
}

/// Summary of purged unreferenced vanilla Zelda GFX blocks in Banks `$00..$1F`.
#[derive(Debug, Clone)]
pub struct PurgedBlockEntry {
    pub raw_idx: usize,
    pub vanilla_pc: usize,
    pub byte_len: usize,
    pub zeroed_verified: bool,
}

/// Complete ROM-wide Mario Asset Purity Audit Report.
#[derive(Debug, Clone)]
pub struct MarioPurityReport {
    pub rom_size_bytes: usize,
    pub rom_sha256: String,
    pub sheets_audited: usize,
    pub sheets_pure: usize,
    pub sheets_with_zelda_residue: usize,
    pub total_tiles_audited: usize,
    pub total_pure_mario_tiles: usize,
    pub total_neutral_tiles: usize,
    pub total_zelda_residual_tiles: usize,
    pub zelda_exact_tiles: usize,
    pub zelda_flip_tiles: usize,
    pub zelda_remap_tiles: usize,
    pub zelda_near_dup_tiles: usize,
    pub sheet_audits: Vec<SheetPurityAudit>,
    pub hero_banks: Vec<HeroBankAudit>,
    pub purged_blocks: Vec<PurgedBlockEntry>,
    pub total_purged_bytes: usize,
}

impl MarioPurityReport {
    /// Strict gate: passes ONLY when ZERO residual Zelda tiles exist across all 223 sheets
    /// and all 4 independent 4bpp Hero Banks are verified non-Zelda & structurally distinct.
    pub fn is_strictly_pure(&self) -> bool {
        self.sheets_audited == 223
            && self.sheets_with_zelda_residue == 0
            && self.total_zelda_residual_tiles == 0
            && self.hero_banks.len() == 4
            && self
                .hero_banks
                .iter()
                .all(|h| h.zelda_residual_tiles == 0 && h.non_blank_tiles >= 400)
            && self
                .hero_banks
                .iter()
                .skip(1)
                .all(|h| h.diff_tiles_vs_mario >= 200)
    }

    /// Export `ZELDA_TEXTURE_PURGE_REPORT.json`.
    pub fn to_purge_report_json(&self) -> String {
        let mut s = String::with_capacity(32768);
        s.push_str("{\n");
        s.push_str("  \"engine\": \"Mario Asset Purity Engine v1.0 (Project Mario Genesis)\",\n");
        s.push_str(&format!("  \"rom_size_bytes\": {},\n", self.rom_size_bytes));
        s.push_str(&format!("  \"rom_sha256\": \"{}\",\n", self.rom_sha256));
        s.push_str(&format!(
            "  \"strictly_pure\": {},\n",
            self.is_strictly_pure()
        ));
        s.push_str(&format!("  \"sheets_audited\": {},\n", self.sheets_audited));
        s.push_str(&format!("  \"sheets_pure\": {},\n", self.sheets_pure));
        s.push_str(&format!(
            "  \"sheets_with_zelda_residue\": {},\n",
            self.sheets_with_zelda_residue
        ));
        s.push_str(&format!(
            "  \"total_tiles_audited\": {},\n",
            self.total_tiles_audited
        ));
        s.push_str(&format!(
            "  \"total_pure_mario_tiles\": {},\n",
            self.total_pure_mario_tiles
        ));
        s.push_str(&format!(
            "  \"total_neutral_tiles\": {},\n",
            self.total_neutral_tiles
        ));
        s.push_str(&format!(
            "  \"total_zelda_residual_tiles\": {},\n",
            self.total_zelda_residual_tiles
        ));
        s.push_str("  \"residue_breakdown\": {\n");
        s.push_str(&format!(
            "    \"exact_match\": {},\n",
            self.zelda_exact_tiles
        ));
        s.push_str(&format!(
            "    \"flip_symmetry_match\": {},\n",
            self.zelda_flip_tiles
        ));
        s.push_str(&format!(
            "    \"palette_remap_match\": {},\n",
            self.zelda_remap_tiles
        ));
        s.push_str(&format!(
            "    \"structural_near_duplicate\": {}\n",
            self.zelda_near_dup_tiles
        ));
        s.push_str("  },\n");
        s.push_str(&format!(
            "  \"purged_unreferenced_zelda_blocks\": {},\n",
            self.purged_blocks.len()
        ));
        s.push_str(&format!(
            "  \"total_purged_bytes\": {},\n",
            self.total_purged_bytes
        ));
        s.push_str("  \"hero_banks\": [\n");
        for (i, h) in self.hero_banks.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"hero\": \"{}\", \"char_id\": {}, \"bank\": \"${:02X}\", \"pc\": \"0x{:06X}\", \"bytes\": {}, \"non_blank_tiles\": {}, \"zelda_residual_tiles\": {}, \"diff_tiles_vs_mario\": {}, \"provenance\": \"{}\", \"sha256\": \"{}\"}}{}\n",
                h.hero_name,
                h.char_id,
                h.bank_hex,
                h.pc_start,
                h.byte_len,
                h.non_blank_tiles,
                h.zelda_residual_tiles,
                h.diff_tiles_vs_mario,
                h.provenance.as_str(),
                h.sha256,
                if i + 1 < self.hero_banks.len() { "," } else { "" }
            ));
        }
        s.push_str("  ],\n");
        s.push_str("  \"sheets\": [\n");
        for (i, sh) in self.sheet_audits.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"raw_idx\": \"0x{:02X}\", \"domain\": \"{}\", \"bpp\": {}, \"vanilla_pc\": \"0x{:06X}\", \"built_pc\": \"0x{:06X}\", \"tiles\": {}, \"pure_mario_tiles\": {}, \"neutral_tiles\": {}, \"zelda_residual_tiles\": {}, \"provenance\": \"{}\", \"built_sha256\": \"{}\"}}{}\n",
                sh.raw_idx,
                sh.domain.as_str(),
                sh.bpp,
                sh.vanilla_pc,
                sh.built_pc,
                sh.total_tiles,
                sh.pure_mario_tiles,
                sh.blank_tiles + sh.neutral_font_tiles,
                sh.total_zelda_residual_tiles(),
                sh.provenance.as_str(),
                sh.built_sha256,
                if i + 1 < self.sheet_audits.len() { "," } else { "" }
            ));
        }
        s.push_str("  ]\n");
        s.push_str("}\n");
        s
    }
}

/// Decode a single 2bpp (`16 B`), 3bpp (`24 B`), or 4bpp (`32 B`) SNES 8×8 tile into 64 palette indices.
pub fn decode_snes_tile_8x8(tile: &[u8], bpp: u8) -> [u8; 64] {
    let mut out = [0u8; 64];
    for y in 0..8usize {
        let p0 = tile[y * 2];
        let p1 = tile[y * 2 + 1];
        let p2 = match bpp {
            3 => tile[16 + y],
            4 => tile[16 + y * 2],
            _ => 0,
        };
        let p3 = if bpp == 4 { tile[16 + y * 2 + 1] } else { 0 };
        for x in 0..8usize {
            let sh = 7 - x;
            out[y * 8 + x] = ((p0 >> sh) & 1)
                | (((p1 >> sh) & 1) << 1)
                | (((p2 >> sh) & 1) << 2)
                | (((p3 >> sh) & 1) << 3);
        }
    }
    out
}

/// Apply flip transform (`0=id, 1=H, 2=V, 3=HV`) to an 8×8 pixel array.
fn transform_8x8(px: &[u8; 64], mode: u8) -> [u8; 64] {
    let mut out = [0u8; 64];
    let fh = (mode & 1) != 0;
    let fv = (mode & 2) != 0;
    for y in 0..8usize {
        let sy = if fv { 7 - y } else { y };
        for x in 0..8usize {
            let sx = if fh { 7 - x } else { x };
            out[y * 8 + x] = px[sy * 8 + sx];
        }
    }
    out
}

/// Canonicalize non-zero color indices by order of first appearance (`0` stays `0`,
/// first distinct non-zero index -> `1`, second -> `2`, etc.).
/// Makes comparison 100% invariant to any palette / color permutation!
fn canonicalize_palette_indices(px: &[u8; 64]) -> [u8; 64] {
    let mut map = [0u8; 16];
    let mut next_id = 1u8;
    let mut out = [0u8; 64];
    for i in 0..64 {
        let c = px[i] & 0x0F;
        if c == 0 {
            out[i] = 0;
        } else {
            if map[c as usize] == 0 {
                map[c as usize] = next_id;
                next_id = next_id.saturating_add(1);
            }
            out[i] = map[c as usize];
        }
    }
    out
}

/// True if an 8×8 tile is trivially uniform (all pixels identical, e.g. solid fill or blank)
/// or an ultra-sparse single-color micro-dot (< 5 non-zero pixels or single-color 1bpp glyph).
fn is_trivially_uniform(px: &[u8; 64]) -> bool {
    let first = px[0];
    if px.iter().all(|&p| p == first) {
        return true;
    }
    let nz = px.iter().filter(|&&p| p != 0).count();
    nz < 4
}

/// Compare a built 8×8 tile against a vanilla Zelda 8×8 tile using all 4 anti-bypass layers.
/// Returns `Some((ResidueReason, similarity_pct))` if Zelda texture residue is detected.
pub fn detect_tile_zelda_residue(
    built_px: &[u8; 64],
    zelda_px: &[u8; 64],
) -> Option<(ResidueReason, f32)> {
    // All-zero blank or uniform solid-fill tiles are neutral geometry, not Zelda artwork.
    if is_trivially_uniform(built_px) || is_trivially_uniform(zelda_px) {
        return None;
    }

    // Layer 1: Exact byte/pixel identity
    if built_px == zelda_px {
        return Some((ResidueReason::ExactMatch, 100.0));
    }

    // Layer 2: Exact H / V / HV flip symmetry match
    for mode in 1..4u8 {
        if transform_8x8(built_px, mode) == *zelda_px {
            return Some((ResidueReason::FlipSymmetryMatch, 100.0));
        }
    }

    // Layer 3: Palette-invariant / color-remapped structural match across all 4 flip symmetries
    let z_canon = canonicalize_palette_indices(zelda_px);
    let distinct_z_colors = z_canon.iter().copied().max().unwrap_or(0);
    let nz_z = zelda_px.iter().filter(|&&p| p != 0).count();
    let nz_b = built_px.iter().filter(|&&p| p != 0).count();

    for mode in 0..4u8 {
        let b_t = transform_8x8(built_px, mode);
        let b_canon = canonicalize_palette_indices(&b_t);
        if b_canon == z_canon && (distinct_z_colors >= 2 || (8..=56).contains(&nz_z)) {
            return Some((ResidueReason::PaletteRemapMatch, 100.0));
        }
    }

    // Layer 4: Perceptual / structural near-duplicate detection (catches 1-6 pixel tweaks on Zelda art!)
    // Require non-trivial texture detail (>= 2 distinct colors & >= 10 foreground pixels) to prevent false
    // positives on tiny geometric primitives like 8x8 solid borders or single-tone squares.
    if distinct_z_colors >= 2 && nz_z >= 10 && nz_b >= 10 {
        let mut best_sim = 0.0f32;
        for mode in 0..4u8 {
            let b_t = transform_8x8(built_px, mode);
            let b_canon = canonicalize_palette_indices(&b_t);
            let mut same_canon = 0usize;
            let mut fg_inter = 0usize;
            let mut fg_union = 0usize;
            for i in 0..64 {
                if b_canon[i] == z_canon[i] {
                    same_canon += 1;
                }
                let bz = b_t[i] != 0;
                let zz = zelda_px[i] != 0;
                if bz && zz {
                    fg_inter += 1;
                }
                if bz || zz {
                    fg_union += 1;
                }
            }
            let canon_sim = (same_canon as f32) / 64.0;
            let fg_iou = if fg_union > 0 {
                (fg_inter as f32) / (fg_union as f32)
            } else {
                0.0
            };
            let combined = (canon_sim * 0.65 + fg_iou * 0.35) * 100.0;
            if combined > best_sim {
                best_sim = combined;
            }
        }
        if best_sim >= 90.0 {
            return Some((ResidueReason::StructuralNearDuplicate, best_sim));
        }
    }

    None
}

/// True for pure 2bpp HUD/Menu alphanumeric French typography tiles (`0-9`, `A-Z`, `PLAN`, `EQUIPEMENT`, `PORTE`, `VIE`, `+`)
/// verified visually in `ui_2bpp_DA_DE.png` so French menu labels & HUD digits stay 100% razor-sharp!
/// Note: `0xDA` (Intro Legend Scroll) and `0xDB` (Unused placeholder) are NOT neutral — they are 100% replaced with Mario art!
pub fn is_neutral_typography_tile(raw_idx: usize, tile_idx: usize) -> bool {
    match raw_idx {
        // 0x7B (PC 0x08A000): Legal Nintendo Title Screen Copyright ("©1991,1992 Nintendo", "-Nintendo- Presente")
        // AND hardware-reserved Bow/Bill Blaster WRAM safety region (0x08A000..0x08A2FF = tiles 0..31)!
        0x7B => matches!(tile_idx, 0..=31 | 40..=47 | 57..=63),
        // 0xBE (Sheet 0xBC): Kamek Shop numeric price digits '0'..'9' at (0..1,3) & (2..3,0..3)
        0xBE => matches!(tile_idx, 2 | 3 | 18 | 19 | 34 | 35 | 48 | 49 | 50 | 51),
        // 0xDC: Start Menu & World Map French 2bpp Font (`PLAN`, `1245678`, `PENDENTIF`, `CRISTAUX`, `A-Z`, `CHAMPIGNON`, `BOOMERANG`, `SECOUSSES`)
        0xDC => true,
        // 0x71 / 0xDD (hardware-aliased pair!): Start Menu `EQUIPEMENT` / `PORTE` French labels (rows 6..7 cols 9..15 = tiles 0x69..0x6F, 0x79..0x7F)
        0x71 | 0xDD => matches!(tile_idx, 0x69..=0x6F | 0x79..=0x7F),
        // 0x72 / 0xDE (hardware-aliased pair!): Top HUD digits `0123456789` (row 1 cols 0..9 = 0x10..0x19), `+` (0x1C), `VIE` (0x2B..0x2D)
        0x72 | 0xDE => matches!(tile_idx, 0x10..=0x19 | 0x1C | 0x2B..=0x2D),
        _ => false,
    }
}

/// True for raw sheets whose entire tile set is neutral typography (`0xDC` French menu font).
fn is_neutral_font_sheet(raw_idx: usize) -> bool {
    raw_idx == 0xDC
}

/// Load a raw ALTTP GFX sheet (`0x00..=0xDE`) from a ROM, returning `(pc, decompressed_bytes, bpp)`.
pub fn load_raw_alttp_sheet(rom: &[u8], raw_idx: usize) -> Option<(usize, Vec<u8>, u8)> {
    let (bk, hi, lo) = find_alttp_raw_gfx_table(rom)?;
    if raw_idx >= 223 || lo + raw_idx >= rom.len() {
        return None;
    }
    let pc = ((rom[bk + raw_idx] as usize & 0x7F) << 15)
        | ((rom[hi + raw_idx] as usize & 0x7F) << 8)
        | (rom[lo + raw_idx] as usize);
    if pc >= rom.len() {
        return None;
    }
    if (0x73..=0x7E).contains(&raw_idx) {
        if pc + 0x600 > rom.len() {
            return None;
        }
        Some((pc, rom[pc..pc + 0x600].to_vec(), 3))
    } else {
        let (dec, _clen) = decompress_nintendo_lz2_with_endian(rom, pc, 4096, false)?;
        let bpp = if dec.len() == 0x800 || dec.len() == 0x400 {
            2
        } else {
            3
        };
        Some((pc, dec, bpp))
    }
}

/// Run the full **Mario Asset Purity Engine** comparing `built_rom` against `vanilla_zelda_rom`.
pub fn audit_rom_mario_purity(
    vanilla_zelda_rom: &[u8],
    built_rom: &[u8],
    purged_blocks: Vec<PurgedBlockEntry>,
) -> MarioPurityReport {
    let mut sheet_audits = Vec::with_capacity(223);
    let mut sheets_pure = 0usize;
    let mut sheets_with_zelda_residue = 0usize;
    let mut total_tiles_audited = 0usize;
    let mut total_pure_mario_tiles = 0usize;
    let mut total_neutral_tiles = 0usize;
    let mut zelda_exact_tiles = 0usize;
    let mut zelda_flip_tiles = 0usize;
    let mut zelda_remap_tiles = 0usize;
    let mut zelda_near_dup_tiles = 0usize;

    for raw_idx in 0..223usize {
        let domain = classify_sheet_domain(raw_idx);
        let van = load_raw_alttp_sheet(vanilla_zelda_rom, raw_idx);
        let blt = load_raw_alttp_sheet(built_rom, raw_idx);
        let (Some((vpc, vdata, vbpp)), Some((bpc, bdata, bbpp))) = (van, blt) else {
            continue;
        };
        let bpp = bbpp.min(vbpp);
        let bpt = if bpp == 2 { 16usize } else { 24usize };
        let nt = (vdata.len().min(bdata.len())) / bpt;

        let mut blank_tiles = 0usize;
        let mut neutral_font_tiles = 0usize;
        let mut pure_mario_tiles = 0usize;
        let mut exact_m = 0usize;
        let mut flip_m = 0usize;
        let mut remap_m = 0usize;
        let mut near_m = 0usize;
        let mut sample_findings = Vec::new();

        for t in 0..nt {
            let vpx = decode_snes_tile_8x8(&vdata[t * bpt..(t + 1) * bpt], bpp);
            let bpx = decode_snes_tile_8x8(&bdata[t * bpt..(t + 1) * bpt], bpp);
            total_tiles_audited += 1;

            if is_trivially_uniform(&bpx) {
                blank_tiles += 1;
                total_neutral_tiles += 1;
                continue;
            }
            if is_neutral_typography_tile(raw_idx, t) {
                neutral_font_tiles += 1;
                total_neutral_tiles += 1;
                continue;
            }

            if let Some((reason, sim)) = detect_tile_zelda_residue(&bpx, &vpx) {
                match reason {
                    ResidueReason::ExactMatch => {
                        exact_m += 1;
                        zelda_exact_tiles += 1;
                    }
                    ResidueReason::FlipSymmetryMatch => {
                        flip_m += 1;
                        zelda_flip_tiles += 1;
                    }
                    ResidueReason::PaletteRemapMatch => {
                        remap_m += 1;
                        zelda_remap_tiles += 1;
                    }
                    ResidueReason::StructuralNearDuplicate => {
                        near_m += 1;
                        zelda_near_dup_tiles += 1;
                    }
                }
                if sample_findings.len() < 8 {
                    sample_findings.push(TileResidueFinding {
                        tile_index: t,
                        reason,
                        similarity_pct: sim,
                    });
                }
            } else {
                pure_mario_tiles += 1;
                total_pure_mario_tiles += 1;
            }
        }

        let res_count = exact_m + flip_m + remap_m + near_m;
        let provenance = if res_count > 0 {
            AssetProvenance::ZeldaResidualBlocker
        } else if is_neutral_font_sheet(raw_idx) || pure_mario_tiles == 0 {
            AssetProvenance::NeutralBlankOrFont
        } else if matches!(
            raw_idx,
            0x3E | 0x3F
                | 0x83
                | 0x84
                | 0x85
                | 0x86
                | 0x89
                | 0x8A
                | 0x8D
                | 0x8E
                | 0x90
                | 0x97
                | 0x9A
        ) {
            AssetProvenance::SmwDonorExtracted
        } else {
            AssetProvenance::MarioGenesisOriginal
        };

        if res_count == 0 {
            sheets_pure += 1;
        } else {
            sheets_with_zelda_residue += 1;
        }

        sheet_audits.push(SheetPurityAudit {
            raw_idx,
            domain,
            bpp,
            vanilla_pc: vpc,
            built_pc: bpc,
            decompressed_bytes: bdata.len(),
            total_tiles: nt,
            blank_tiles,
            neutral_font_tiles,
            pure_mario_tiles,
            zelda_exact_matches: exact_m,
            zelda_flip_matches: flip_m,
            zelda_remap_matches: remap_m,
            zelda_near_dups: near_m,
            vanilla_sha256: compute_sha256_hex(&vdata),
            built_sha256: compute_sha256_hex(&bdata),
            provenance,
            sample_findings,
        });
    }

    // Audit all 4 independent 28 KiB 4bpp Hero Sprite Banks ($10 Mario, $36 Luigi, $37 Peach, $38 Toad)
    let mut hero_banks = Vec::with_capacity(4);
    let hero_specs: [(&str, u8, u8, usize); 4] = [
        ("Super Mario", 0, 0x10, 0x080000),
        ("Luigi", 1, 0x36, 0x1B0000),
        ("Princess Peach", 2, 0x37, 0x1B8000),
        ("Captain Toad", 3, 0x38, 0x1C0000),
    ];
    let vanilla_link_bank = if vanilla_zelda_rom.len() >= 0x087000 {
        &vanilla_zelda_rom[0x080000..0x087000]
    } else {
        &[]
    };
    let mario_bank = if built_rom.len() >= 0x087000 {
        &built_rom[0x080000..0x087000]
    } else {
        &[]
    };

    for (name, char_id, bank_hex, pc_start) in hero_specs {
        let len = 0x7000usize; // 28 KiB = 896 4bpp tiles
        if pc_start + len > built_rom.len() || vanilla_link_bank.len() < len {
            continue;
        }
        let bank_slice = &built_rom[pc_start..pc_start + len];
        let nt = len / 32;
        let mut non_blank = 0usize;
        let mut zelda_res = 0usize;
        let mut diff_vs_mario = 0usize;

        for t in 0..nt {
            let bpx = decode_snes_tile_8x8(&bank_slice[t * 32..(t + 1) * 32], 4);
            let vpx = decode_snes_tile_8x8(&vanilla_link_bank[t * 32..(t + 1) * 32], 4);
            if !is_trivially_uniform(&bpx) {
                non_blank += 1;
                if detect_tile_zelda_residue(&bpx, &vpx).is_some() {
                    zelda_res += 1;
                }
            }
            if !mario_bank.is_empty()
                && bank_slice[t * 32..(t + 1) * 32] != mario_bank[t * 32..(t + 1) * 32]
            {
                diff_vs_mario += 1;
            }
        }

        let provenance = if zelda_res > 0 || non_blank < 400 {
            AssetProvenance::ZeldaResidualBlocker
        } else if char_id == 0 {
            AssetProvenance::SmwDonorExtracted
        } else {
            AssetProvenance::MarioGenesisOriginal
        };

        hero_banks.push(HeroBankAudit {
            hero_name: name.to_string(),
            char_id,
            bank_hex,
            pc_start,
            byte_len: len,
            total_tiles: nt,
            non_blank_tiles: non_blank,
            zelda_residual_tiles: zelda_res,
            diff_tiles_vs_mario: diff_vs_mario,
            sha256: compute_sha256_hex(bank_slice),
            provenance,
        });
    }

    let total_purged_bytes: usize = purged_blocks
        .iter()
        .filter(|b| b.zeroed_verified)
        .map(|b| b.byte_len)
        .sum();
    let total_zelda_residual_tiles =
        zelda_exact_tiles + zelda_flip_tiles + zelda_remap_tiles + zelda_near_dup_tiles;

    MarioPurityReport {
        rom_size_bytes: built_rom.len(),
        rom_sha256: compute_sha256_hex(built_rom),
        sheets_audited: sheet_audits.len(),
        sheets_pure,
        sheets_with_zelda_residue,
        total_tiles_audited,
        total_pure_mario_tiles,
        total_neutral_tiles,
        total_zelda_residual_tiles,
        zelda_exact_tiles,
        zelda_flip_tiles,
        zelda_remap_tiles,
        zelda_near_dup_tiles,
        sheet_audits,
        hero_banks,
        purged_blocks,
        total_purged_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a complex non-symmetric synthetic "Zelda" 8×8 tile (e.g. Triforce/shield motif)
    /// to test all 4 anti-bypass residue detection layers!
    fn sample_zelda_tile() -> [u8; 64] {
        #[rustfmt::skip]
        let t: [u8; 64] = [
            0, 0, 1, 2, 2, 1, 0, 0,
            0, 1, 3, 4, 4, 2, 1, 0,
            1, 3, 4, 5, 5, 3, 2, 1,
            1, 2, 5, 6, 4, 2, 1, 0,
            1, 2, 3, 4, 5, 2, 1, 0,
            0, 1, 2, 3, 2, 1, 0, 0,
            0, 0, 1, 5, 1, 0, 0, 0,
            0, 0, 0, 1, 0, 0, 0, 0,
        ];
        t
    }

    /// Build a genuinely different Mario 8×8 tile (brick / pipe highlight pattern).
    fn sample_mario_tile() -> [u8; 64] {
        #[rustfmt::skip]
        let t: [u8; 64] = [
            1, 1, 1, 1, 1, 1, 1, 1,
            1, 4, 4, 3, 1, 4, 4, 3,
            1, 3, 2, 2, 1, 3, 2, 2,
            1, 1, 1, 1, 1, 1, 1, 1,
            1, 3, 1, 4, 4, 3, 2, 1,
            1, 2, 1, 3, 2, 2, 2, 1,
            1, 2, 1, 2, 2, 2, 2, 1,
            1, 1, 1, 1, 1, 1, 1, 1,
        ];
        t
    }

    #[test]
    fn test_purity_engine_catches_synthetic_exact_zelda_residue() {
        let z = sample_zelda_tile();
        let hit = detect_tile_zelda_residue(&z, &z);
        assert!(hit.is_some(), "Exact Zelda residue MUST be caught!");
        assert_eq!(hit.unwrap().0, ResidueReason::ExactMatch);
    }

    #[test]
    fn test_purity_engine_catches_synthetic_flipped_zelda_residue() {
        let z = sample_zelda_tile();
        for mode in 1..4u8 {
            let flipped = transform_8x8(&z, mode);
            let hit = detect_tile_zelda_residue(&flipped, &z);
            assert!(
                hit.is_some(),
                "Flip mode {mode} Zelda residue MUST be caught!"
            );
            assert_eq!(hit.unwrap().0, ResidueReason::FlipSymmetryMatch);
        }
    }

    #[test]
    fn test_purity_engine_catches_synthetic_recolored_zelda_residue() {
        let z = sample_zelda_tile();
        // Permute EVERY non-zero color index (1->7, 2->5, 3->6, 4->1, 5->2, 6->3) + H-flip!
        let perm = [0u8, 7, 5, 6, 1, 2, 3, 4];
        let mut recolored = [0u8; 64];
        for i in 0..64 {
            recolored[i] = perm[z[i] as usize];
        }
        let recolored_flipped = transform_8x8(&recolored, 1);
        let hit = detect_tile_zelda_residue(&recolored_flipped, &z);
        assert!(
            hit.is_some(),
            "Recolored + H-flipped Zelda tile MUST be caught as PaletteRemapMatch!"
        );
        assert_eq!(hit.unwrap().0, ResidueReason::PaletteRemapMatch);
    }

    #[test]
    fn test_purity_engine_catches_synthetic_lightly_edited_zelda_residue() {
        let z = sample_zelda_tile();
        // Recolor AND tweak 2 pixels to try to fool exact hash checks!
        let perm = [0u8, 6, 4, 2, 7, 3, 5, 1];
        let mut tweaked = [0u8; 64];
        for i in 0..64 {
            tweaked[i] = perm[z[i] as usize];
        }
        tweaked[0] = 6;
        tweaked[63] = 4;
        let hit = detect_tile_zelda_residue(&tweaked, &z);
        assert!(
            hit.is_some(),
            "Lightly edited + recolored Zelda tile MUST be caught as StructuralNearDuplicate!"
        );
        assert_eq!(hit.unwrap().0, ResidueReason::StructuralNearDuplicate);
    }

    #[test]
    fn test_purity_engine_accepts_genuine_mario_tile() {
        let z = sample_zelda_tile();
        let m = sample_mario_tile();
        assert!(
            detect_tile_zelda_residue(&m, &z).is_none(),
            "Genuine Mario brick tile must NOT false-positive as Zelda!"
        );
    }
}
