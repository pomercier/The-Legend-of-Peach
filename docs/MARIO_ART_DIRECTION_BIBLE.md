# The Legend of Peach — Mario Art Direction Bible (`v0.30.0 — Project Mario Genesis`)

## 1. Visual Mandate & Inspiration Ratios

**Absolute Rule:** Zero original *The Legend of Zelda: A Link to the Past* graphical textures may exist in the final ROM. The ALTTP engine remains strictly an invisible technical substrate; every visible pixel on screen—Overworld terrain, cliffs, trees, architecture, water, lava, dungeons, interiors, playable heroes, NPCs, enemies, bosses, projectiles, UI, maps, menus, credits, and animated tiles—must belong cohesively to a first-party 1990s Nintendo Super Mario top-down action-adventure.

| Artistic Pillar | Indicative Share | Visual Elements Governed |
|---|---|---|
| **Super Mario World (1990)** | **70 %** | Bold dark outlines, rounded organic hills & cliffs, smiling bushes & clouds, glossy cylindrical emerald Warp Pipes, chunky specular highlights, Turn-Blocks, `?` Prize Blocks, Koopas, Galoombas, Spinies, Boos, Thwomps, Chargin' Chucks, Yoshi's Island palettes. |
| **Super Mario RPG (1996)** | **15 %** | Warm top-down adventure perspective, Toad Town mushroom-domed cottages, Peach's Castle ornate brickwork & royal trim, interior shop/inn furniture, rich dungeon stone depth and architectural framing. |
| **Super Mario All-Stars (1993)** | **10 %** | Iconic red/tan brick masonry, riveted metal fortress plates, classic Starman / Super Mushroom / Fire Flower / Coin iconography, crisp 16-bit underground and castle stonework. |
| **Yoshi's Island (1995)** | **5 %** | Hand-crafted meadow flower beds, dappled foliage highlights, crystal-cave shimmer, playful pastel sky/Star Road accents and expressive environmental detail. |

---

## 2. Core Pixel Art & Tile Grammar

### 2.1 Outlines, Shading & Contrast
1. **Closed Dark Silhouettes:** Every foreground actor, prop, pipe, block, and architectural border uses a crisp dark outline (CGRAM dark charcoal/black, never muddy olive).
2. **Upper-Left Key Light:** Specular highlights sit consistently on the top and upper-left faces (`x = 1..5`, `y = 1..4` inside 16×16 blocks/pipes), with darker bevel shading on the bottom-right edges.
3. **Zero Zelda Reuse:** Never recolor, flip, or lightly edit a vanilla ALTTP tile to disguise it. Every tile is either directly extracted/remapped from authentic Super Mario World donor GFX or freshly authored under this Bible's Mario pixel grammar.
4. **OAM Geometry Conformance:** Every sprite slot in `raw 0x7F..0xC8` MUST respect ALTTP's exact OAM tile dimensions (`8×8` vs `16×16`) and mirroring flags. Never span a 32px graphic across two independent 16×16 animation frames, and never leave floating/cropped donor fragments.

### 2.2 Palette Harmony Rules (SNES BGR555 CGRAM)
- **Overworld Warp Pipes (`m16 = 0x21B`):** Always use **BG Palette 5** (`#484848` dark outline/hollow mouth, `#209830` deep emerald, `#40C048` classic SMW green, `#50F050` lime highlight, `#98D8B0` mint rim, `#D0F8D8` white-mint specular gloss) — **ZERO** brown/tan stripes from BG Palette 6.
- **Overworld Water Warp Pipes:** Never stamp grass-backed `0x02D4` onto water tiles (`0x05E5`/`0x2CD`). Pipes are placed strictly on dry, terrain-matched ground (or framed by seamless water+foam tiles when over water).
- **Vanilla Dome Spinies (`Deadrock 0x27`):** Uses **`SP_Pal = 6` (`Props3 = 0x1D`)** — vibrant crimson-red spiked shell, snow-white conical spikes, golden-yellow boots, crisp black outline (eliminating the legacy pink/purple stone palette `0x1B`).
- **Four Playable Heroes:** Each hero has BOTH an independent 28 KiB 4bpp sprite bank AND a dedicated 15-color BGR555 CGRAM palette (`Bank $22` live palette + NMI DMA bank switcher at `$00:89C8`).

---

## 3. Four Independent 4bpp Hero Sprite Banks (All 303 Poses)

| Hero | Character ID (`$7E:F405`) | 4bpp ROM Bank | Silhouette & Distinct Geometry |
|---|---|---|---|
| **Super Mario** | `0` | **Bank `$10`** (`0x080000..0x086FFF`) | Iconic SMW rounded red cap with `M` badge, bushy mustache, blue overalls, brown boots, white gloves. |
| **Luigi** | `1` | **Bank `$36`** (`0x1B0000..0x1B6FFF`) | Visibly taller & slimmer silhouette (`-1px` narrower torso, taller emerald `L` cap crown, longer slender legs, thinner angled mustache). |
| **Princess Peach** | `2` | **Bank `$37`** (`0x1B8000..0x1BEFFF`) | Genuine royal geometry — sculpted 3-point golden crown, flowing layered blonde hair, puffed pink sleeves, wide flared royal gown & skirt hem (zero cap, zero mustache, zero overalls!). |
| **Captain Toad** | `3` | **Bank `$38`** (`0x1C0000..0x1C6FFF`) | Authentic explorer proportions — huge bulbous white mushroom cap with bold red polka-dot spots, compact explorer vest + headlamp, stubby brown boots (zero human hair, zero mustache!). |

All 4 banks conform 100% to ALTTP's exact 303-pose Bank `$00` DMA offset table and Bank `$0D` OAM alignment table so walking, running, jumping, spin-jumping, hovering, swimming, lifting, sword/hammer swinging, fire-flower casting, hurt, shock, KO, and Warp Pipe entry/exit work seamlessly for all 4 heroes.

---

## 4. Biome & World Tile Direction

| World / Region | Architectural & Terrain Vocabulary |
|---|---|
| **World 1 — Yoshi's Island Plains** | Lush SMW emerald grass, rounded smiling hill bushes, daisy clusters, riveted Turn-Blocks, `?` Prize Blocks, rounded Dinosaur Land layered rock ledges, glossy emerald Warp Pipes. |
| **World 2 — Toad Town (Kakariko)** | Polka-dot red/blue/green Mushroom House domes, warm SMRPG cobblestone paths, Golden Super Star Monument in the central square, clipped SMW garden hedges with impenetrable collision. |
| **World 3 — Vanilla Dome Mountain** | Warm terraced ochre/terracotta rounded Mario cliffs (replacing jagged Hyrule mountains), SMW Red Spinies, Rolling Chomp Boulders, cave archway masonry. |
| **World 4 — Forest of Illusion** | Deep emerald SMW layered treetop canopies with dappled leaf highlights, warm ringed tree trunks, glowing forest clearings, Piranha Plants & Monty Moles. |
| **World 5 — Dry Dry Desert** | Golden Mario sand dunes with wind ripples, stepped sandstone Pokey pyramids, desert brick ruins, cacti & sandstone blocks. |
| **World 6 — Lake Cheep-Cheep** | Animated SMW shimmering cobalt water ripples, curved sandy beaches, timber pier planks, dry island Warp Pipe pads (zero green boxes floating in water). |
| **Dark World — Bowser's Kingdom** | Obsidian volcanic masonry, SMW fortress iron plating, bubbling orange-gold magma animations, Bowser emblem stonework, Ghost House creaking timber floorboards. |
| **Special Areas — Star Road** | Fluffy smiling SMW clouds, golden Star Road paving tiles, twinkling celestial borders. |

---

## 5. Dungeon & Interior Tile Direction

- **Peach's Castle & Royal Interiors:** Cream-and-rose checkerboard marble floors, fluted royal columns with gold capitals, Toad stained-glass banners, red velvet carpets, mushroom-lamp sconces.
- **Fortresses & Koopalings Castles:** Beveled SMW fortress gray/slate brickwork, iron-bolted steel doors, Thwomp relief statues, `?` and `!` Switch Palace floor tiles, chain-link and lava-grate trim.
- **Ghost Houses & Crypts:** Warm planked floorboards, eerie framed Boo portraits, wooden rafters, flickering Mario wall torches.
- **Crystal & Ice Palaces:** Faceted ice-crystal SMW blocks, frosty turquoise brickwork, glossy ice floors.
- **Bowser's Keep (Final Dungeon):** Charcoal-and-crimson spiked fortress blocks, industrial girder walkways, Bowser relief shields, molten lava moat tiles.
- **Caves, Toad Houses & Kamek Shops:** Rounded Vanilla Dome cave walls, Toad wooden shelves & counter brickwork, Mushroom-motif rugs, crisp prize pedestals.

---

## 6. UI, HUD, Map, Title & Credits Standards

- **HUD & Pause Menu:** Gold-riveted SMW item frame, Super Mushroom heart containers, Gold Coin counter, Jet-Black SMW Bob-omb icon, Bullet Bill counter, Star Power capsule bar, Super Mushroom / Fire Flower / Super Star relics.
- **World Map & Dungeon Plan:** Clean Mario Kingdom map icons, Warp Pipe & Fortress markers, Mario-styled legend borders.
- **Title Screen & Credits:** 3D beveled *THE LEGEND OF PEACH* typography, Mario trio animation, and Mario-styled ending/credits frames with zero residual Zelda crests or Triforce motifs.

---

## 7. Zero-Zelda-Residue Enforcement Policy

Every build of *The Legend of Peach* is audited by `crates/snes-core/src/purity_engine.rs`:
1. All **223** ALTTP GFX sheets (`0x00..0xDE`) and all **4** 4bpp Hero Banks (`$10`, `$36`, `$37`, `$38`) are compared tile-by-tile (`8×8`) against the vanilla ALTTP baseline ROM.
2. Any non-blank, non-font tile matching vanilla Zelda via **exact hash**, **H/V/HV flip**, **palette-invariant color remapping**, or **perceptual structural near-duplicate** (`>= 90%`) is classified as `ZELDA_RESIDUAL_BLOCKER` and **fails build validation**.
3. Unreferenced original Zelda compressed GFX blocks in Banks `$00..$1F` that have zero remaining static pointer references are safely neutralized (`0x00`) after pointer-graph verification so no dormant Zelda textures linger inside the ROM image.
