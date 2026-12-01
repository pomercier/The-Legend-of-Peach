# Palette Harmony Report — v0.30.0 (Project Mario Genesis)

- **ROM SHA-256:** `dad8465e421677260efc9f1b58e289ce284627cbb212617cfa90212cec78e27d`
- **SNES Format:** 2 MiB LoROM (`Mode $20`), Checksum `0x91D8/0x6E27`, CRC32 `0x6F0F8A73`

## Key Palette Upgrades in v0.30.0
1. **Glossy Emerald SMW Warp Pipe (`Map16 = 0x21B`, `PC 0x0790D8`):** Upgraded from BG Pal 6 (tan/brown stripes) to **BG Pal 5** (`#484848, #70A090, #98D8B0, #D0F8D8, #209830, #40C048, #50F050`) + **BG2 Priority 1 (`0x2000`)** — 100% pure SMW emerald green with white-mint specular shine and zero brown artifacts.
2. **Vanilla Dome Red Spinies (`Deadrock 0x27`, `PC 0x06B2E0 = 0x17`):** Reassigned from area-dependent purple/grey Aux palettes (`0x1B` / `0x1D`) to **Global `SP_Pal = 3` (`GlobalSP[2]` @ `0x0DD254`)**: `#FFFFFF` snow-white spikes, `#FF3131` bright SMW crimson shell, `#BD1010` deep red shade, `#4A4A4A` crisp outline, `#FFC58B` warm face & boots — consistent across every screen.
3. **32×32 Spiked Iron Bowser Boulder (`raw 0x83` cols `12..15`):** Remapped strictly to dark charcoal (`5`), lit stone (`4`), and specular white (`1`), eliminating Pass 1 green/pink AuxSP index bleed.
4. **4 Independent Hero Palettes (`$22:B100`, 14 live BGR555 palettes / 420 B):**
   - **Mario (`$10`):** SMW Red Cap, Royal Blue Overalls, White Gloves, Gold Buttons.
   - **Luigi (`$36`):** SMW Emerald Cap, Deep Navy Overalls, White `L` Badge.
   - **Princess Peach (`$37`):** Royal Rose-Pink Gown, Golden Crown, Blonde Hair, Sapphire Brooch.
   - **Captain Toad (`$38`):** Snow-White & Red Spotted Mushroom Dome, Golden Headlamp, Crimson Explorer Vest.
5. **All 8 Koopaling & King Bowser Fortress Palettes (`$0DD7E8..$0DE058`)** + **Overworld Biomes** preserved & verified visually.
