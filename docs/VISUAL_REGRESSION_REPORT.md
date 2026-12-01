# Visual Regression Report — v0.30.0 (Project Mario Genesis)

- **ROM SHA-256:** `dad8465e421677260efc9f1b58e289ce284627cbb212617cfa90212cec78e27d`
- **Live Dual-Core QA Scenarios Executed:** `22 / 22` (`mednafen:snes_faust` + cycle-accurate `mednafen:snes` / `bsnes-accuracy`)
- **Audio Spectrum Validation:** `22 / 22` `AUDIO_PASS`
- **Real SNES Hardware Testing:** `0 / 1` (`HARDWARE_NOT_TESTED` — honestly tracked)

## All 5 User-Reported Bugs — Root-Cause Fixes & Live Visual Proof
| Bug | User Report | Root Cause Proven | v0.30.0 Fix | Status |
|---|---|---|---|---|
| **Bug #1** | *Mario ne peut pas être sur la haie* | 6 raw `STA $011A` writes permanently shifted `BG2HOFS` (`$011E = $E2 + $011A`) by 14px left after Ground Pound | Replaced all 6 writes with self-decaying vertical tremor `W_SHAKE_TMR` (`$011C/$011D`); `$011A/$011B` permanently `0x0000` + Rust unit guard | `VISUAL_PASS` |
| **Bug #2** | *Améliore l'animation dans le tuyau + apparence du tuyau* | `Map16 0x21B` used BG Pal 6 (brown) + Pri 0; Mario lacked pipe-center snap & lower-body OAM clipping | Upgraded `0x21B` to BG Pal 5 Emerald + BG2 Pri 1; exact 5-hub center snap (`$22:B3B0`), OBJ Pri 2 behind pipe, per-frame NMI OAM lower-body clipper (`$22:B300`) | `VISUAL_PASS` |
| **Bug #3** | *Améliore le look des porc-épiques* | Deadrock `0x27` used `raw 0x83` Buzzy art + purple `Props3=0x1B` | Authored 4-frame SMW Red Spiny art + patched `0x06B2E0 -> 0x17` (Global `SP_Pal=3` crimson red + snow-white spikes) | `VISUAL_PASS` |
| **Bug #4** | *Certaines animations d'ennemi fonctionnent mal* | `raw 0x9D` Blargg fireball sliced Kodongo `0x86/0x87` into cut-off triangles; broken Cheep/Chuck/Torch crops | Replaced `raw 0x9D` with centered 16×16 SMW Podoboo Fireballs + SMW Fire Dino-Torch; fixed Cheep Cheeps, Chargin' Chucks & Torches | `VISUAL_PASS` |
| **Bug #5** | *Bug d'affichage de tuyau dans l'eau* | Hubs 3 & 4 stamped grass-backed `0x02D4` onto deep water `0x05E5` (`0x3E`, `0x12`) | Relocated Hub 3 (`0x3B r10 c12`) & Hub 4 (`0x2F r11 c10`) to dry grass; banned water from `orig_pure_walkable` across all 160 OW screens | `VISUAL_PASS` |

## Pass 1 -> Pass 2 Visual Defects Caught & Fixed
1. **Pass 1 Pipe Layer `$EE=1`:** Setting `$EE=1` hid Mario behind BG grass before reaching the pipe mouth -> Removed `$EE` mutation, forced OBJ Pri 2 (`$20`) + per-frame `W_PIPE_CLIP_Y` recomputation -> Pass 2 `f_007` & `f_020` show Mario centered dead-on sinking cleanly inside the emerald pipe!
2. **Pass 1 Vanilla Dome Spiny `0x1D`:** `SP_Pal=6` was area-dependent grey in Vanilla Dome -> Switched to Global `SP_Pal=3` (`0x17`) -> Pass 2 `v0300_04` confirms vibrant SMW Crimson Red Spinies!
3. **Pass 1 Drop-Shadow White Eyes:** Generic foreground synthesis gave oval shadows white highlights -> Authored pure dark dithered SMW shadow ovals (`raw 0x73..0x7E`, index `5` only)!
4. **Pass 1 Rolling Boulder Green/Pink Cross:** Removed AuxSP indices `2/3` from `boulder32` -> Clean dark charcoal & white-spiked SMW rolling boulder!
5. **Pass 1 Noisy 8×8 Overworld Boxes:** Upgraded Overworld Cliffs, Foliage/Hedges, and Mushroom Roofs to seamless, low-frequency SMW/SMRPG patterns!
