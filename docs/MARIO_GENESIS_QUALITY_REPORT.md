# Project Mario Genesis — Executive Quality Report (`v0.30.0`)

- **Project:** The Legend of Peach: A Mario to the Mushroom Kingdom
- **Release:** `v0.30.0 — Project Mario Genesis` *(NOT `v1.0.0`: real SNES hardware test remains `0/1 HARDWARE_NOT_TESTED`)*
- **Build Determinism:** Dual bit-identical 2 MiB LoROM (`Mode $20`) verified (`cmp -s`)
- **Output ROM SHA-256:** `dad8465e421677260efc9f1b58e289ce284627cbb212617cfa90212cec78e27d` (`CRC32: 0x6F0F8A73`, Checksum `0x91D8/0x6E27`)
- **Mario Asset Purity Engine:** **223 / 223 raw GFX sheets PURE (`0` Zelda residual tiles)** + **4 / 4 Independent 28 KiB 4bpp Hero Sprite Banks PURE & DISTINCT**
- **Physical Purge of Unreferenced Vanilla Zelda GFX:** **209 blocks (230,879 bytes)** safely zeroed (`0x00`) in Banks `$11..$18`
- **Rust Automated Suite:** **38 / 38 tests PASS** (`cargo fmt`, `cargo clippy -D warnings`, `cargo test`)
- **Dual-Core Live QA Suite:** **22 / 22 PASS** across `mednafen:snes_faust` and cycle-accurate `mednafen:snes` (`bsnes-accuracy`)
- **Host Emulators Installed vs Not Installed:**
  - `mednafen:snes_faust`: **EXECUTED & PASSED**
  - `mednafen:snes` (`bsnes-accuracy`): **EXECUTED & PASSED**
  - `bsnes` standalone GUI / `ares` / `snes9x` / `mesen` / `retroarch`: `NOT_INSTALLED`
  - Real unmodified SNES hardware + flashcart: `HARDWARE_NOT_TESTED`
