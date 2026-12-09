# CHR Bank Switching: Refresh-on-Write and Dirty Block Optimization

> Status: **Completed** (`af19152` refresh-on-write + dirty-block optimization documented here)
> Goal: Make mid-frame CHR bank switches on MMC3 / VRC6 / FME-7 visible on the very next tile fetch without letting an unconditional 8 KiB copy on every mapper write eat the frame budget.

---

## 1. The Problem: Two Copies of CHR

On real hardware, the PPU connects directly to cartridge CHR-ROM (or CHR-RAM) and the mapper simply selects banks on the address bus.
To keep the PPU self-contained (avoiding borrowing the mapper mid-render, per ADR-003), this emulator stores pattern memory in `PPU::chr_ram: [u8; 8192]`—a **mirror copy**.

Every mapper register write can therefore make that mirror stale:

- Early builds copied CHR only once at startup via `Cartridge::init_chr_ram()` → mid-game bank switches rendered stale tiles (*Kirby's Adventure* title screen and HUD showed missing/garbled graphics).
- Earlier mappers (NROM and static test ROMs) never swap CHR mid-scanline, so this bug only surfaced once MMC3 games ran.

## 2. Evaluated and Rejected: Fetch-Through-Mapper

Having the PPU query the mapper directly on every tile fetch (`ChrSource`) is optimal in theory—zero mirror, zero sync overhead.
When prototyped, however, **the *Super Mario Bros.* title-screen logo disappeared**, even though byte-for-byte `chr_ram` contents matched on both paths. The root cause remained unresolved (suspected borrow-timing or `has_chr_ram` branch divergence).

We rejected it under a strict rule: an architecture that silently regresses golden frames for an unknown reason is far more expensive than a targeted copy (settled in [`architecture.md`](architecture.md) §2.8 and [`design-decisions.md`](design-decisions.md)).

## 3. Adopted: Refresh-on-Write

Whenever `MainBus::write()` writes to `$8000..=$FFFF` (`PRG_ROM_START..=0xFFFF`, the mapper register space), it calls `refresh_chr()` to copy the mapper's current CHR mapping into `ppu.chr_ram`. Because the sync runs immediately upon the register write, the very next dot's tile fetch observes the new bank—including mid-frame switches and IRQ-handler bank swaps.

- CHR-RAM cartridges (`mapper.has_chr_ram()`) skip refresh entirely: that memory lives in the PPU and is written via `$2007`; the mapper holds no CHR data.
- Startup still calls `Cartridge::init_chr_ram()`; the two paths are independent.

Correctness cost: zero (the PPU always sees a consistent 8 KiB pattern table). Performance cost: an unconditional 8 KiB copy per mapper write = 8,192 dispatched `MapperVariant::read_chr()` calls plus division/modulo per write.

## 4. Optimization: Dirty Block Mask (1 KiB Granularity)

Only the mapper knows which banks a register write could possibly touch, so the mapper reports a 1-byte bitmask:

```rust
// src/rom/mapper.rs
/// Which 1 KiB CHR blocks (bit i = $0000 + i*$400) may have changed since the last call.
/// 0xFF = uncertain, recopy everything (safe default).
fn take_chr_dirty_blocks(&mut self) -> u8 { 0xFF }
```

`MainBus::refresh_chr()` recopies only the flagged blocks. Three invariants guarantee safety:

1. **Default `0xFF`**: mappers that do not override the method keep full-refresh behavior—forgetting an override can never corrupt graphics.
2. **Initial value `0xFF`**: guarantees the first refresh after boot performs a full copy.
3. **`load_state()` resets mask to `0xFF`**: loaded banks may differ from what currently sits in `ppu.chr_ram`.

Current overrides:

| Mapper | Dirty-Mask Strategy | Notes |
|---|---|---|
| MMC3 | Even `$8000`: `0xFF` only when bit 7 (CHR mode) flips; `$8001`: half-table mask based on R0/R1 vs. R2–R5; IRQ/mirroring writes: `0` | *Kirby's Adventure*'s IRQ handler writes `$C000`/`$E000` every scanline → now **zero copies** |
| FME-7 | Commands 0–7 set only `1 << command`; commands 8–15 (mirroring/IRQ): `0` | Most precise: 1 KiB copied per bank write |
| VRC6 | `$D000-$EFFF` → `0xFF` (conservative), all others `0` | VRC6 CHR register decoding still needs verification; kept conservative |
| MMC1 / UxROM / CNROM / AxROM / MMC5 | Not overridden → `0xFF` | CHR banks rarely change mid-frame; default behavior preserved |

MMC3 `$8001` only needs to mark half the table because in CHR mode 0, R0/R1 feed `$0000-$0FFF` and R2–R5 feed `$1000-$1FFF`; mode 1 swaps the halves.

## 5. Benchmarks (Release, Headless, 1,200 Frames)

Measured with the same binary, toggling only whether `take_chr_dirty_blocks()` returns `0xFF` or the true mask:

| ROM | Full Refresh | Dirty Mask | Delta |
|---|---|---|---|
| *Kirby's Adventure* (MMC3) | 3.85 / 3.91 / 3.87 ms | 2.71 / 2.72 / 2.82 ms | **−1.13 ms (−29%)** |
| *Super Mario Bros.* (NROM) | 2.26 ms | 2.26 ms | 0 (default `0xFF`, unchanged) |
| *1942* (NROM) | 2.28 ms | 2.22 ms | Noise |
| *1943* (NROM) | 2.07 ms | 1.99 ms | Noise |

At ~2.75 ms/frame, *Kirby's Adventure* is already down to pure CPU/PPU/APU execution time with negligible CHR-sync overhead.

## 6. Verification

- Unit test `chr_refresh_only_copies_banks_a_write_can_touch`: pokes sentinel values into `ppu.chr_ram` to prove IRQ latch/enable writes perform zero copies, bank-select writes do not copy, and `$8001` refreshes only the targeted 4 KiB half.
- Unit test `fme7::tests::chr_dirty_marks_only_the_bank_a_write_touches`: verifies command 3 marks only block 3 and IRQ commands mark nothing.
- Golden frames: all existing checkpoints in `testing/golden_frames.txt` (*1942*, *1943*, *Super Mario Bros.*) are **bit-identical** before and after the optimization.
- Visual check: *Kirby's Adventure* title screen, intro text, scrolling gameplay, and HUD all render cleanly.

## 7. Known Gaps / Future Work

1. **MMC5 CHR banking is unimplemented**: `read_chr()` currently ignores `chr_banks`; `$5120-$512B`, ExRAM, and scanline IRQ are not wired up. MMC5 ROMs boot, but graphics are not yet reliable (documented in `README.md`). Additionally, mapper writes to `$5000-$5FFF` do not yet trigger `refresh_chr()` and must be wired when MMC5 is completed.
2. **Copy loop is still byte-by-byte `read_chr()`**: if further speed is ever needed, mappers can expose `chr_data() -> &[u8]` plus per-1 KiB offsets so `refresh_chr` becomes up to 8 `copy_from_slice` calls (~4 memcpys for MMC3).
3. **VRC6 can be narrowed**: once `$D000-$D003` / `$E000-$E003` register decoding is verified (currently `(addr - 0xD000) >> 2` is suspect), VRC6 can switch to a per-block mask.

## 8. Related Documents

- [`architecture.md`](architecture.md) — overall layering and settled architectural trade-offs
- [`hardware-timing.md`](hardware-timing.md) — verified NMI / IRQ / DMA / MMC3 A12 timing specs
