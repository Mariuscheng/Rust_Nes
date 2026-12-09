//! Regression harness for the blargg test-ROM suite.
//!
//! Each test boots a ROM headlessly, reads the standard `$6000` text protocol
//! (status byte at `$6000`, `DE B0 61` signature at `$6001`, NUL-terminated
//! text from `$6004`) and asserts the reported result. The 2005-era suites
//! (`vbl_nmi_timing`, `sprite_hit`, `branch_timing`) never write `$6000`, so
//! their verdict is read from the nametable instead — see
//! [`assert_screen_passes`].
//!
//! The suite is `#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]`d by default because it takes minutes even in
//! release mode:
//!
//! ```text
//! cargo test --release -- --ignored
//! ```
//!
//! ROMs live in `nes-test-roms-master/`, which is not committed. A missing ROM
//! is a **failure**, not a skip: a path that points at nothing used to make the
//! whole suite pass vacuously, which hid 15 dead tests for months. If the
//! collection is absent, don't run the ignored suite at all.

use crate::cartridge::Cartridge;
use crate::joypad::Button;
use crate::nes::NesConsole;

/// Result reported through the `$6000` protocol by a blargg test ROM.
#[derive(Clone, Debug)]
struct RomResult {
    status: u8,
    text: String,
}

impl RomResult {
    fn passed(&self) -> bool {
        self.status == 0x00
    }
}

/// Read the `$6000` result protocol straight from PRG RAM.
///
/// This module is a child of `nes`, so it can reach the private bus state
/// without the production API growing a test-only observer.
fn report(console: &NesConsole) -> Option<(u8, String)> {
    let mut wram = [0u8; 8192];
    for (i, byte) in wram.iter_mut().enumerate() {
        *byte = console.bus.mapper.read_prg(0x6000 + i as u16);
    }

    // Magic signature at $6001-$6003 identifies the text protocol.
    if wram[1] != 0xDE || wram[2] != 0xB0 || wram[3] != 0x61 {
        return None;
    }

    let mut text = Vec::new();
    for &b in &wram[4..] {
        if b == 0 {
            break;
        }
        text.push(b);
    }
    Some((wram[0], String::from_utf8_lossy(&text).into_owned()))
}

/// Root of the downloaded test-ROM collection.
///
/// `testing/` and `nes-test-roms-master/` are both local-only, so the
/// regression net may point into the collection directly.
const ROM_ROOT: &str = "nes-test-roms-master";

/// Builds a path inside the ROM collection.
fn rom_path(relative: &str) -> String {
    format!("{ROM_ROOT}/{relative}")
}

/// Frames a ROM gets after reporting `$81` before the harness presses reset.
///
/// The reset tests ask to be reset at least 100 ms after the request so their
/// pre-reset setup has finished; twelve frames is ~200 ms at 60 Hz.
const RESET_REQUEST_DELAY_FRAMES: u32 = 12;

/// How many reset presses one ROM may ask for before the harness gives up.
const MAX_RESETS: u32 = 4;

/// Run `console` until the ROM reports a final status (`!= 0x80`), pressing the
/// hardware reset button whenever it asks for one (`0x81`).
///
/// Returns the last report seen (if any) plus whether the `DE B0 61` signature
/// ever appeared, so callers can tell "timed out mid-test" from "never spoke
/// the protocol".
fn run_until_result(console: &mut NesConsole, max_frames: u64) -> (Option<(u8, String)>, bool) {
    let mut observed: Option<(u8, String)> = None;
    let mut seen_protocol = false;
    let mut resets_left = MAX_RESETS;
    // Frames since the current `$81` request first showed up.
    let mut request_age = 0u32;
    // Frames during which a stale `$81` left in PRG RAM is ignored after a
    // reset, so one request cannot trigger two resets in a row.
    let mut settle = 0u32;

    for _ in 0..max_frames {
        console.step_frame();
        settle = settle.saturating_sub(1);
        if let Some(found) = report(console) {
            seen_protocol = true;
            observed = Some(found);
        }

        match observed.as_ref().map_or(0x80, |(status, _)| *status) {
            0x80 => request_age = 0,
            0x81 if resets_left > 0 && settle == 0 => {
                request_age += 1;
                if request_age >= RESET_REQUEST_DELAY_FRAMES {
                    console.reset();
                    resets_left -= 1;
                    request_age = 0;
                    settle = 30;
                    observed = None;
                }
            }
            0x81 => {}
            _ => break,
        }
    }

    (observed, seen_protocol)
}

/// Boot `path` and run until the ROM reports a result (status != 0x80).
///
/// A missing ROM panics: silently returning made every dead path look green.
fn run_rom(path: &str, max_frames: u64) -> RomResult {
    assert!(
        std::path::Path::new(path).is_file(),
        "ROM not found: {path}\n\
         the regression net must not silently skip; fix the path or download the collection"
    );

    let cart = Cartridge::from_file(path).expect("failed to load test ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let (observed, _) = run_until_result(&mut console, max_frames);

    match observed {
        Some((status, text)) => RomResult { status, text },
        None => RomResult {
            status: 0x80,
            text: String::new(),
        },
    }
}

/// Runs a ROM and asserts the `$6000` status is `0x00`.
///
/// Prints a `RAN|` line so `--nocapture` output can be counted per ROM: the
/// difference between "the suite passed" and "the suite ran something" is the
/// whole point of this file.
fn assert_pass(path: &str, max_frames: u64) {
    let result = run_rom(path, max_frames);
    println!("RAN|{path}|status={:#04X}", result.status);
    assert!(
        result.passed(),
        "{path}: reported status 0x{:02X} (expected 0x00 = pass)\n{}",
        result.status,
        result.text
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn instr_test_v5_passes() {
    // Newest revision of blargg's instruction suite: every addressing mode,
    // official and undocumented. The single-ROM builds name the failing group,
    // so they stay separate from the all-in-one build.
    for name in [
        "01-basics",
        "02-implied",
        "03-immediate",
        "04-zero_page",
        "05-zp_xy",
        "06-absolute",
        "07-abs_xy",
        "08-ind_x",
        "09-ind_y",
        "10-branches",
        "11-stack",
        "12-jmp_jsr",
        "13-rts",
        "14-rti",
        "15-brk",
        "16-special",
    ] {
        assert_pass(
            &rom_path(&format!("instr_test-v5/rom_singles/{name}.nes")),
            800,
        );
    }
    assert_pass(&rom_path("instr_test-v5/all_instrs.nes"), 3_000);
    assert_pass(&rom_path("instr_test-v5/official_only.nes"), 3_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn instr_test_v3_passes() {
    // The previous revision. v5 supersedes it, but the older ROMs exercise a
    // few different edge cases and the two full builds catch ordering bugs.
    for name in [
        "01-implied",
        "02-immediate",
        "03-zero_page",
        "04-zp_xy",
        "05-absolute",
        "06-abs_xy",
        "07-ind_x",
        "08-ind_y",
        "09-branches",
        "10-stack",
        "11-jmp_jsr",
        "12-rts",
        "13-rti",
        "14-brk",
        "15-special",
    ] {
        assert_pass(
            &rom_path(&format!("instr_test-v3/rom_singles/{name}.nes")),
            800,
        );
    }
    assert_pass(&rom_path("instr_test-v3/all_instrs.nes"), 3_000);
    assert_pass(&rom_path("instr_test-v3/official_only.nes"), 3_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn nes_instr_test_passes() {
    // Oldest of the three instruction suites; cheap (each ROM finishes well
    // under 400 frames) and still catches decoder regressions.
    for name in [
        "01-implied",
        "02-immediate",
        "03-zero_page",
        "04-zp_xy",
        "05-absolute",
        "06-abs_xy",
        "07-ind_x",
        "08-ind_y",
        "09-branches",
        "10-stack",
        "11-special",
    ] {
        assert_pass(
            &rom_path(&format!("nes_instr_test/rom_singles/{name}.nes")),
            400,
        );
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn instr_misc_passes() {
    // abs,X wrap, branch wrap, and the dummy read of one-byte opcodes (also
    // against APU register space).
    for name in [
        "01-abs_x_wrap",
        "02-branch_wrap",
        "03-dummy_reads",
        "04-dummy_reads_apu",
    ] {
        assert_pass(
            &rom_path(&format!("instr_misc/rom_singles/{name}.nes")),
            600,
        );
    }
    assert_pass(&rom_path("instr_misc/instr_misc.nes"), 1_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn instr_timing_passes() {
    // Cycle counts for every instruction and branch; the full build runs both.
    assert_pass(
        &rom_path("instr_timing/rom_singles/1-instr_timing.nes"),
        3_000,
    );
    assert_pass(
        &rom_path("instr_timing/rom_singles/2-branch_timing.nes"),
        600,
    );
    assert_pass(&rom_path("instr_timing/instr_timing.nes"), 3_000);
}

// ── Single sub-tests ─────────────────────────────────────────────────────
// Each suite below also runs as a whole, but these single-ROM builds name the
// exact interrupt/PPU behavior that regressed when they fail.

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_dummy_writes_oam_passes() {
    // RMW instructions write the old value before the new one; the unofficial
    // RMW opcodes used to skip that write, which this ROM catches.
    assert_pass(&rom_path("cpu_dummy_writes/cpu_dummy_writes_oam.nes"), 600);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_dummy_writes_ppumem_passes() {
    assert_pass(
        &rom_path("cpu_dummy_writes/cpu_dummy_writes_ppumem.nes"),
        600,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_dummy_reads_passes() {
    // CNROM build that only prints its verdict, with no $6000 protocol.
    assert_screen_passes(&rom_path("cpu_dummy_reads/cpu_dummy_reads.nes"), 400);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_exec_space_passes() {
    // Executing code out of APU and PPU register space; also exercises the PPU
    // open bus, since the test reads back what it wrote to $2003.
    assert_pass(&rom_path("cpu_exec_space/test_cpu_exec_space_apu.nes"), 600);
    assert_pass(
        &rom_path("cpu_exec_space/test_cpu_exec_space_ppuio.nes"),
        600,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_interrupts_nmi_and_brk_passes() {
    // Single-ROM build of sub-test 2. BRK polls NMI once, on cycle 5: an edge
    // from cycle 4 or earlier hijacks the vector, while an edge arriving on
    // cycle 5 is serviced after the following instruction.
    assert_pass(
        &rom_path("cpu_interrupts_v2/rom_singles/2-nmi_and_brk.nes"),
        600,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn ppu_vbl_nmi_on_timing_passes() {
    // Single-ROM build of sub-test 7. Enabling NMI a dot before the pre-render
    // clear must still latch the edge even though the line pulse is shorter
    // than one CPU cycle; a pulse deasserted inside the same CPU cycle must
    // not (that is sub-test 8).
    assert_pass(
        &rom_path("ppu_vbl_nmi/rom_singles/07-nmi_on_timing.nes"),
        600,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_interrupts_passes() {
    // All five sub-tests pass, including 3-nmi_and_irq: an NMI asserted during
    // the first cycles of the IRQ entry sequence hijacks it (see CPU::irq),
    // and 4-irq_and_dma: the IRQ seen during a DMA stall.
    for name in [
        "1-cli_latency",
        "2-nmi_and_brk",
        "3-nmi_and_irq",
        "4-irq_and_dma",
        "5-branch_delays_irq",
    ] {
        assert_pass(
            &rom_path(&format!("cpu_interrupts_v2/rom_singles/{name}.nes")),
            1_200,
        );
    }
    assert_pass(&rom_path("cpu_interrupts_v2/cpu_interrupts.nes"), 3_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn ppu_vbl_nmi_passes() {
    // All ten sub-tests pass: VBL/NMI timing, suppression, NMI on/off during
    // vblank, and the odd-frame pre-render clock skip.
    assert_pass(&rom_path("ppu_vbl_nmi/ppu_vbl_nmi.nes"), 9_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn blargg_ppu_2005_passes() {
    // The whole 2005 PPU suite. These ROMs only print to the screen, but each
    // one copies its result code to zero page ($F0): 1 means every sub-test
    // passed (see the folder readme).
    for name in [
        "palette_ram",
        "power_up_palette",
        "sprite_ram",
        "vbl_clear_time",
        "vram_access",
    ] {
        assert_zero_page_result(
            &rom_path(&format!("blargg_ppu_tests_2005.09.15b/{name}.nes")),
            0x00F0,
            240,
        );
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn sprite_hit_suite_passes() {
    // blargg's sprite 0 hit suite: result is at $F8, 1 = every sub-test passed.
    // Covers alignment, flipping, clipping, double height and hit timing.
    for name in [
        "01.basics",
        "02.alignment",
        "03.corners",
        "04.flip",
        "05.left_clip",
        "06.right_edge",
        "07.screen_bottom",
        "08.double_height",
        "09.timing_basics",
        "10.timing_order",
        "11.edge_timing",
    ] {
        assert_zero_page_result(
            &rom_path(&format!("sprite_hit_tests_2005.10.05/{name}.nes")),
            0x00F8,
            240,
        );
    }
}

/// Run a screen-only ROM and assert its zero-page result code is 1.
fn assert_zero_page_result(rom: &str, addr: u16, frames: u64) {
    assert!(
        std::path::Path::new(rom).is_file(),
        "ROM not found: {rom}\n\
         the regression net must not silently skip; fix the path or download the collection"
    );
    let cart = Cartridge::from_file(rom).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut result = 0xFF;
    for _ in 0..frames {
        console.step_frame();
        result = console.bus.ram_data()[(addr as usize) & 0x07FF];
    }
    println!("RAN|{rom}|zp={result:#04X}");
    assert_eq!(
        result, 1,
        "{rom}: result code {result:#04X} at ${addr:04X} (1 = passed)"
    );
}

/// Runs a screen-only ROM and returns the text drawn on its nametables.
///
/// The 2005-era suites print `PASSED` / `FAILED: #n` with an ASCII font and
/// never write `$6000`, so the screen is the only machine-readable verdict.
fn screen_text_after(rom: &str, frames: u64) -> String {
    assert!(
        std::path::Path::new(rom).is_file(),
        "ROM not found: {rom}\n\
         the regression net must not silently skip; fix the path or download the collection"
    );
    let cart = Cartridge::from_file(rom).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..frames {
        console.step_frame();
    }
    nametable_text(&console)
}

/// Asserts that a screen-only ROM shows `PASSED` and never `FAILED`.
///
/// Polls the nametable so a suite ROM that takes hundreds of frames does not
/// cost its whole budget: these ROMs print their verdict once, at the end.
fn assert_screen_passes(rom: &str, max_frames: u64) {
    assert!(
        std::path::Path::new(rom).is_file(),
        "ROM not found: {rom}\n\
         the regression net must not silently skip; fix the path or download the collection"
    );
    let cart = Cartridge::from_file(rom).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut screen = String::new();
    for frame in 0..max_frames {
        console.step_frame();
        if frame % 15 != 0 && frame + 1 != max_frames {
            continue;
        }
        screen = nametable_text(&console);
        let upper = screen.to_uppercase();
        if upper.contains("PASSED") || upper.contains("FAILED") {
            break;
        }
    }
    println!("RAN|{rom}|screen={screen}");
    let upper = screen.to_uppercase();
    assert!(
        !upper.contains("FAILED"),
        "{rom}: the ROM reports a failure\n{screen}"
    );
    assert!(
        upper.contains("PASSED"),
        "{rom}: no PASSED verdict on screen after {max_frames} frames\n{screen}"
    );
}

/// Asserts that a screen-only ROM finished its own check without reporting a
/// failure, and that its report contains `needle`.
///
/// Used by the `read_joy3` counters: the number they print depends on how often
/// a DMC DMA steals a controller read, which is hardware/emulator specific. What
/// must hold is that the ROM completed its 1000 iterations and its own
/// consistency check (`test_failed`) did not fire.
fn assert_screen_completed(rom: &str, frames: u64, needle: &str) {
    let screen = screen_text_after(rom, frames);
    println!("RAN|{rom}|screen={screen}");
    assert!(
        !screen.contains("Failed"),
        "{rom}: the ROM reports a failure\n{screen}"
    );
    assert!(
        screen.contains(needle),
        "{rom}: expected {needle:?} on screen after {frames} frames\n{screen}"
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn vbl_nmi_timing_passes() {
    // The earlier VBL/NMI suite (2006). Redundant next to ppu_vbl_nmi, but it
    // is cheap and checks frame length with BG on/off separately.
    for name in [
        "1.frame_basics",
        "2.vbl_timing",
        "3.even_odd_frames",
        "4.vbl_clear_timing",
        "5.nmi_suppression",
        "6.nmi_disable",
        "7.nmi_timing",
    ] {
        assert_screen_passes(&rom_path(&format!("vbl_nmi_timing/{name}.nes")), 400);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn ppu_open_bus_passes() {
    // PPU open bus and its decay register: a write to any PPU register sets the
    // decay latch, undefined bits read back from it, and bits decay over time.
    assert_pass(&rom_path("ppu_open_bus/ppu_open_bus.nes"), 400);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn oam_read_passes() {
    // $2004 returns the byte at the current OAM address, for all 256 addresses.
    assert_pass(&rom_path("oam_read/oam_read.nes"), 240);
}

// ── MMC3 scanline counter ────────────────────────────────────────────────
// The counter is clocked by real PPU A12 edges through the cartridge's
// three-M2-cycle low-pass filter, so these ROMs pin both the counter semantics
// and the exact dot at which the PPU presents each address.

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn mmc3_irq_passes() {
    // blargg's suite. `5.MMC3_rev_A` is deliberately absent: revisions A and B
    // disagree about when the zero check runs, so at most one of the pair can
    // pass, and this core implements revision B (see `6.MMC3_rev_B`).
    for name in [
        "1.Clocking",
        "2.Details",
        "3.A12_clocking",
        "4.Scanline_timing",
        "6.MMC3_rev_B",
    ] {
        assert_screen_passes(&rom_path(&format!("mmc3_irq_tests/{name}.nes")), 900);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn mmc3_scanline_counter_passes() {
    // The older suite measures the same behavior to a single PPU dot. Its
    // revision-A twin (`6-MMC6`) is expected to fail for the same reason as
    // above; `mmc3_test_2` repeats these ROMs with no extra coverage.
    for name in [
        "1-clocking",
        "2-details",
        "3-A12_clocking",
        "4-scanline_timing",
        "5-MMC3",
    ] {
        assert_screen_passes(&rom_path(&format!("mmc3_test/{name}.nes")), 900);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn sprite_overflow_passes() {
    // $2002 bit 5 is latched during sprite evaluation, to within a CPU cycle,
    // including the quirk where the byte phase is no longer reset once eight
    // sprites are queued (`4.Obscure`).
    for name in [
        "1.Basics",
        "2.Details",
        "3.Timing",
        "4.Obscure",
        "5.Emulator",
    ] {
        assert_screen_passes(&rom_path(&format!("sprite_overflow_tests/{name}.nes")), 900);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn read_joy3_passes() {
    // Controller shift-register timing. While a DMC sample plays, a DMC DMA can
    // steal one of the eight bit reads; `read_joy` compensates and the ROM just
    // counts how often it had to. The count itself is hardware specific, so
    // these assert that the ROM finished its 1000 iterations without its
    // internal check failing. test_buttons needs a human and is left out.
    assert_screen_completed(&rom_path("read_joy3/count_errors.nes"), 900, "/1000");
    assert_screen_completed(&rom_path("read_joy3/count_errors_fast.nes"), 900, "/1000");
    assert_screen_passes(&rom_path("read_joy3/thorough_test.nes"), 600);
}

// ── DMA ──────────────────────────────────────────────────────────────────

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn dmc_dma_write_passes() {
    // A DMC DMA that lands on a $2007 write must not disturb the transfer.
    // (The read variants, `dma_2007_read`/`dma_4016_read`/`double_2007_read`,
    // need the DMA's cycle phase to match hardware exactly and still differ;
    // see docs/test-rom-coverage.md.)
    for name in ["dma_2007_write", "read_write_2007"] {
        assert_screen_passes(&rom_path(&format!("dmc_dma_during_read4/{name}.nes")), 300);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn branch_timing_passes() {
    for name in ["1.Branch_Basics", "2.Backward_Branch", "3.Forward_Branch"] {
        assert_screen_passes(&rom_path(&format!("branch_timing_tests/{name}.nes")), 240);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_timing_test6_passes() {
    // Full 6502 timing table. The stock build only times official instructions;
    // pressing A/B adds the NOPs / undocumented opcodes, which this harness
    // does not drive yet.
    assert_screen_passes(&rom_path("cpu_timing_test6/cpu_timing_test.nes"), 1_200);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_dmc_basics_passes() {
    // Single-ROM build of sub-test 7. A $4015 restart keeps the last buffer
    // byte playing before the next sample byte is fetched (test 19).
    assert_pass(&rom_path("apu_test/rom_singles/7-dmc_basics.nes"), 1_200);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_irq_flag_timing_passes() {
    // blargg's 2005 suite reports `result` in zero page ($F0), not through
    // $6000: 1 = pass. Test 07 pins the first frame-IRQ flag to 29831 clocks
    // after a mode-0 $4017 write.
    assert_zero_page_result(
        &rom_path("blargg_apu_2005.07.30/07.irq_flag_timing.nes"),
        0x00F0,
        200,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_reset_timing_passes() {
    // After power-up the APU acts as if $4017 was written with $00 9-12
    // clocks before the first instruction: the fourth step must land between
    // the $4015 reads at 29818 and 29824 CPU clocks. Result byte is $F0.
    assert_zero_page_result(
        &rom_path("blargg_apu_2005.07.30/09.reset_timing.nes"),
        0x00F0,
        200,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_reset_passes() {
    // A hardware reset drives the APU like a `$4015` write of $00: every
    // channel is disabled and its length counter cleared, the frame/DMC IRQ
    // flags go low, and the last `$4017` value is replayed. The write-only
    // registers survive, so a triangle whose halt flag was set keeps playing.
    // Each ROM writes $81 to $6000 and waits for the reset button.
    for name in [
        "4015_cleared",
        "4017_timing",
        "4017_written",
        "irq_flag_cleared",
        "len_ctrs_enabled",
        "works_immediately",
    ] {
        assert_pass(&rom_path(&format!("apu_reset/{name}.nes")), 400);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn cpu_reset_passes() {
    // Warm-boot detection: A/X/Y, the decimal flag and the previous stack
    // contents survive a reset, S is decremented by three and I is set, and
    // work RAM keeps whatever the old program left there.
    for name in ["ram_after_reset", "registers"] {
        assert_pass(&rom_path(&format!("cpu_reset/{name}.nes")), 400);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_len_halt_timing_passes() {
    // A halt/unhalt write in the same cycle as the half-frame clock takes
    // effect after the clock; one cycle earlier it changes the clock's
    // outcome (blargg 10.len_halt_timing). Result byte is $F0.
    assert_zero_page_result(
        &rom_path("blargg_apu_2005.07.30/10.len_halt_timing.nes"),
        0x00F0,
        200,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_len_reload_timing_passes() {
    // A length reload in the half-frame clock cycle is ignored when the
    // counter was nonzero, and honoured when it was zero (blargg
    // 11.len_reload_timing). Result byte is $F0.
    assert_zero_page_result(
        &rom_path("blargg_apu_2005.07.30/11.len_reload_timing.nes"),
        0x00F0,
        200,
    );
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn blargg_apu_2005_singles_pass() {
    // The rest of the 2005 suite. 07/09/10/11 have their own tests above
    // because the hardware rationale behind them is worth documenting.
    for name in [
        "01.len_ctr",
        "02.len_table",
        "03.irq_flag",
        "04.clock_jitter",
        "05.len_timing_mode0",
        "06.len_timing_mode1",
        "08.irq_timing",
    ] {
        assert_zero_page_result(
            &rom_path(&format!("blargg_apu_2005.07.30/{name}.nes")),
            0x00F0,
            200,
        );
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_test_passes() {
    // All eight sub-tests pass: length counters, frame/IRQ timing, and DMC
    // basics plus all sixteen DMC rates.
    assert_pass(&rom_path("apu_test/apu_test.nes"), 12_000);
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_mixer_passes() {
    // Non-linear channel mixing: each ROM plays a tone pattern with and without
    // a DC offset and reports the verdict through $6000. They need more than a
    // thousand frames to finish, hence the larger budget.
    for name in ["square", "triangle", "noise", "dmc"] {
        assert_pass(&rom_path(&format!("apu_mixer/{name}.nes")), 1_500);
    }
}

#[test]
#[ignore = "ROM suite is slow; run: cargo test --release -- --ignored"]
fn apu_produces_audio() {
    let rom = "Mario.nes";
    if !std::path::Path::new(rom).is_file() {
        eprintln!("skipping {rom}: ROM not found");
        return;
    }

    let cart = Cartridge::from_file(rom).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);

    // Press Start on the title screen so the gameplay music starts.
    for frame in 0..400u64 {
        if frame == 60 {
            console.set_button(Button::Start, true);
        }
        if frame == 66 {
            console.set_button(Button::Start, false);
        }
        console.step_frame();
    }

    let samples = console.drain_audio_samples();
    assert!(!samples.is_empty(), "APU produced no samples");
    assert!(
        samples.iter().all(|s| s.is_finite()),
        "APU produced non-finite samples"
    );
    let peak = samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
    assert!(peak > 1e-4, "APU output is silent (peak {peak})");

    // One APU cycle per CPU cycle: ~735 samples per frame at 44.1 kHz.
    let expected = 400.0 * 44_100.0 / 60.0988;
    let ratio = samples.len() as f32 / expected;
    assert!(
        (0.98..1.02).contains(&ratio),
        "unexpected APU sample count: {} ({ratio:.3}x expected) - APU may be stepped twice or not at all",
        samples.len()
    );
}

/// Measures the mid-frame split: sprite-0 hit, the first $2002 read that sees
/// it, and the scroll write that follows. On hardware the write must land in
/// the hblank of the hit scanline; if it lands mid-line the HUD's last row is
/// drawn with the playfield scroll (the "underscore under 1-1/357" artifact).
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_split() {
    let path = "Mario.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Mario");
    let mut console = NesConsole::from_cartridge(cart);
    let mut prev: Option<Vec<u32>> = None;
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..2400u64 {
        console.set_button(Button::Start, (1100..=1104).contains(&f));
        console.step_frame();
        if (2300..2320).contains(&f) {
            console.read_frame_buffer(&mut buf);
            let row: Vec<u32> = (100..216).map(|x| buf[30 * 256 + x]).collect();
            if let Some(p) = &prev {
                let diff = p.iter().zip(row.iter()).filter(|(a, b)| a != b).count();
                println!("SPLIT frame={f} row30_text_diff={diff}");
            }
            prev = Some(row);
        }
    }
}

/// TEMPORARY: prints the accepted A12 edges of a ROM (frame, scanline, dot).
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_a12() {
    let path =
        std::env::var("ROM_PATH").unwrap_or_else(|_| rom_path("mmc3_test/4-scanline_timing.nes"));
    let frames: u64 = std::env::var("ROM_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    if !std::path::Path::new(&path).is_file() {
        eprintln!("missing ROM {path}");
        return;
    }
    let cart = Cartridge::from_file(&path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..frames {
        console.step_frame();
    }
    let log = &console.bus.ppu.a12_log;
    println!("A12 edges total: {}", log.len());
    let mut per_frame: std::collections::BTreeMap<u64, usize> = Default::default();
    for &(frame, _, _) in log.iter() {
        *per_frame.entry(frame).or_default() += 1;
    }
    let tail: Vec<String> = per_frame
        .iter()
        .rev()
        .take(10)
        .map(|(frame, count)| format!("{frame}:{count}"))
        .collect();
    println!("PERFRAME tail {}", tail.join(" "));
    for &(frame, scanline, dot) in log.iter().rev().take(40).rev() {
        println!("EDGE f={frame} sl={scanline} dot={dot}");
    }
    let irq_log = &console.bus.mapper_irq_log;
    println!("IRQ assertions: {}", irq_log.len());
    for &(frame, scanline, dot) in irq_log.iter().rev().take(20).rev() {
        println!("IRQ f={frame} sl={scanline} dot={dot}");
    }
    println!("MMC3 irq state: {:?}", console.bus.mapper.irq_debug());
}

/// Prints the fine-X latched at the start of each of the first 40 scanlines.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_row_x() {
    let path = "Mario.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Mario");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..2302u64 {
        console.set_button(Button::Start, (1100..=1104).contains(&f));
        console.step_frame();
    }
    let ppu = &console.bus.ppu;
    for (sl, &x) in ppu.row_x.iter().enumerate() {
        print!("{sl}:{x} ");
        if sl % 10 == 9 {
            println!();
        }
    }
    println!();
}

/// Prints sprite 0's pattern rows and the first line where it can hit the BG.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_sprite0() {
    let path = "Mario.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Mario");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..2302u64 {
        console.set_button(Button::Start, (1100..=1104).contains(&f));
        console.step_frame();
    }
    let ppu = &console.bus.ppu;
    let oam_y = ppu.oam[0] as u16;
    let tile = ppu.oam[1] as u16;
    let oam_x = ppu.oam[3] as u16;
    println!(
        "oam0 y={oam_y} tile={tile:02X} x={oam_x} size16={} sprite_pt={:04X}",
        ppu.ctrl.sprite_size, ppu.ctrl.sprite_pattern_addr
    );
    let bank = ppu.ctrl.sprite_pattern_addr;
    for row in 0..8u16 {
        let lo = ppu.internal_read(bank + tile * 16 + row);
        let hi = ppu.internal_read(bank + tile * 16 + row + 8);
        let s: String = (0..8)
            .rev()
            .map(|b| char::from(b'0' + (((lo >> b) & 1) | (((hi >> b) & 1) << 1))))
            .collect();
        println!("row{row} (line {}) : {s}", oam_y + 1 + row);
    }
}

/// Dumps Dragon Quest frames so sprite/tile alignment can be inspected.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_dq() {
    let path = "Dragon_Quest.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Dragon Quest");
    let mut console = NesConsole::from_cartridge(cart);
    std::fs::create_dir_all("_shots/dq").ok();
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..500u64 {
        console.set_button(
            Button::Start,
            (120..=124).contains(&f) || (200..=204).contains(&f),
        );
        console.set_button(Button::Down, (260..=262).contains(&f));
        console.set_button(Button::A, (300..=302).contains(&f));
        console.step_frame();
        if matches!(f, 200 | 300 | 400 | 480) {
            console.read_frame_buffer(&mut buf);
            let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
            for &px in buf.iter() {
                ppm.push(((px >> 16) & 0xFF) as u8);
                ppm.push(((px >> 8) & 0xFF) as u8);
                ppm.push((px & 0xFF) as u8);
            }
            std::fs::write(format!("_shots/dq/{f}.ppm"), ppm).unwrap();
        }
    }
}

/// Drives Dragon Quest through the name entry to reach the game screen.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_dq2() {
    let path = "Dragon_Quest.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Dragon Quest");
    let mut console = NesConsole::from_cartridge(cart);
    std::fs::create_dir_all("_shots/dq").ok();
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..900u64 {
        let start = (200..=204).contains(&f) || (900..=904).contains(&f);
        let down = [340u64, 360, 380, 400]
            .iter()
            .any(|&s| f >= s && f <= s + 1);
        let right = [420u64, 440, 460, 480, 500, 520, 540, 560]
            .iter()
            .any(|&s| f >= s && f <= s + 1);
        let a = (580..=582).contains(&f);
        console.set_button(Button::Start, start);
        console.set_button(Button::Down, down);
        console.set_button(Button::Right, right);
        console.set_button(Button::Start, (200..=204).contains(&f));
        console.set_button(Button::A, a);
        console.step_frame();
        if matches!(f, 600 | 650 | 700 | 750 | 800 | 880) {
            console.read_frame_buffer(&mut buf);
            let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
            for &px in buf.iter() {
                ppm.push(((px >> 16) & 0xFF) as u8);
                ppm.push(((px >> 8) & 0xFF) as u8);
                ppm.push((px & 0xFF) as u8);
            }
            std::fs::write(format!("_shots/dq/{f}.ppm"), ppm).unwrap();
        }
    }
}

/// DQ: A on START -> name entry -> 4x A -> story.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_dq6() {
    let path = "Dragon_Quest.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load Dragon Quest");
    let mut console = NesConsole::from_cartridge(cart);
    std::fs::create_dir_all("_shots/dq6").ok();
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..2800u64 {
        let a = (1000..=1002).contains(&f)
            || (1400..=1402).contains(&f)
            || (1460..=1462).contains(&f)
            || (1520..=1522).contains(&f)
            || (1580..=1582).contains(&f)
            || (1700..=1702).contains(&f)
            || (1900..=1902).contains(&f)
            || (2100..=2102).contains(&f)
            || (2300..=2302).contains(&f)
            || (2500..=2502).contains(&f);
        console.set_button(Button::Start, (200..=204).contains(&f));
        console.set_button(Button::A, a);
        console.step_frame();
        if matches!(
            f,
            900 | 1100 | 1300 | 1500 | 1700 | 1900 | 2100 | 2300 | 2799
        ) {
            console.read_frame_buffer(&mut buf);
            let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
            for &px in buf.iter() {
                ppm.push(((px >> 16) & 0xFF) as u8);
                ppm.push(((px >> 8) & 0xFF) as u8);
                ppm.push((px & 0xFF) as u8);
            }
            std::fs::write(format!("_shots/dq6/{f}.ppm"), ppm).unwrap();
        }
    }
}

/// Runs power_up_palette and dumps the final screen.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_palette_rom() {
    let path = "nes-test-roms-master/blargg_ppu_tests_2005.09.15b/power_up_palette.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for _ in 0..600u64 {
        console.step_frame();
    }
    console.read_frame_buffer(&mut buf);
    let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
    for &px in buf.iter() {
        ppm.push(((px >> 16) & 0xFF) as u8);
        ppm.push(((px >> 8) & 0xFF) as u8);
        ppm.push((px & 0xFF) as u8);
    }
    std::fs::write("_shots/palette_rom.ppm", ppm).unwrap();
}

/// Runs sprite_ram and dumps the result screen.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_sprite_ram() {
    let path = "nes-test-roms-master/blargg_ppu_tests_2005.09.15b/sprite_ram.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for _ in 0..900u64 {
        console.step_frame();
    }
    console.read_frame_buffer(&mut buf);
    let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
    for &px in buf.iter() {
        ppm.push(((px >> 16) & 0xFF) as u8);
        ppm.push(((px >> 8) & 0xFF) as u8);
        ppm.push((px & 0xFF) as u8);
    }
    std::fs::write("_shots/sprite_ram.ppm", ppm).unwrap();
}

/// Runs ppu_open_bus and dumps the result screen.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_open_bus() {
    let path = "nes-test-roms-master/ppu_open_bus/ppu_open_bus.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for _ in 0..400u64 {
        console.step_frame();
    }
    console.read_frame_buffer(&mut buf);
    let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
    for &px in buf.iter() {
        ppm.push(((px >> 16) & 0xFF) as u8);
        ppm.push(((px >> 8) & 0xFF) as u8);
        ppm.push((px & 0xFF) as u8);
    }
    std::fs::write("_shots/open_bus.ppm", ppm).unwrap();
}

/// Runs 02.alignment.nes and dumps the result screen.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_sprite_hit() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/02.alignment.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for _ in 0..600u64 {
        console.step_frame();
    }
    console.read_frame_buffer(&mut buf);
    let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
    for &px in buf.iter() {
        ppm.push(((px >> 16) & 0xFF) as u8);
        ppm.push(((px >> 8) & 0xFF) as u8);
        ppm.push((px & 0xFF) as u8);
    }
    std::fs::write("_shots/sprite_hit.ppm", ppm).unwrap();
}

/// Reports the last sprite-0 hit position while 02.alignment runs.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_hit_pos() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/02.alignment.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..600u64 {
        console.step_frame();
        if f % 100 == 0 {
            let ppu = &console.bus.ppu;
            println!(
                "f={f} mask={:02X} hit=({},{}) oam0=({},{},{},{})",
                ppu.mask,
                ppu.split_hit.0,
                ppu.split_hit.1,
                ppu.oam[0],
                ppu.oam[1],
                ppu.oam[2],
                ppu.oam[3]
            );
        }
    }
}

/// Frame-by-frame state around the alignment test's first sprite check.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_hit_frame() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/02.alignment.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..14u64 {
        console.step_frame();
        let ppu = &console.bus.ppu;
        println!(
            "f={f} mask={:02X} hit=({},{}) oam0=({},{},{},{})",
            ppu.mask,
            ppu.split_hit.0,
            ppu.split_hit.1,
            ppu.oam[0],
            ppu.oam[1],
            ppu.oam[2],
            ppu.oam[3]
        );
    }
}

/// Dumps the frame where the alignment test first enables sprites.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_hit_dump() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/02.alignment.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..9u64 {
        console.step_frame();
        if f == 8 {
            console.read_frame_buffer(&mut buf);
            let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
            for &px in buf.iter() {
                ppm.push(((px >> 16) & 0xFF) as u8);
                ppm.push(((px >> 8) & 0xFF) as u8);
                ppm.push((px & 0xFF) as u8);
            }
            std::fs::write("_shots/hit_f8.ppm", ppm).unwrap();
        }
    }
}

/// Prints the ppu_vbl_nmi result text.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_vbl_text() {
    let path = "nes-test-roms-master/ppu_vbl_nmi/ppu_vbl_nmi.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..9000 {
        console.step_frame();
    }
    let text = report(&console).map(|(_, text)| text).unwrap_or_default();
    println!("TEXT: {text}");
}

/// TEMPORARY: run a single ROM (path from `ROM_PATH`) and print its `$6000`
/// result text. Used for the NMI-timing measurements; not part of the suite.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_one() {
    let path = std::env::var("ROM_PATH").unwrap_or_else(|_| {
        "nes-test-roms-master/cpu_interrupts_v2/cpu_interrupts.nes".to_string()
    });
    let max_frames: u64 = std::env::var("ROM_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6000);
    if !std::path::Path::new(&path).is_file() {
        eprintln!("missing ROM {path}");
        return;
    }
    let cart = Cartridge::from_file(&path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..max_frames {
        console.step_frame();
        if let Some((status, text)) = report(&console)
            && status != 0x80
        {
            println!("ROM={path} frame={f} STATUS={status:#04X}");
            println!("TEXT_START\n{text}\nTEXT_END");
            return;
        }
    }
    let last = report(&console);
    println!("ROM={path} no final status after {max_frames} frames: {last:?}");
}

/// Prints the full ppu_vbl_nmi result text (stops when the ROM finishes).
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_vbl_full() {
    let path = "nes-test-roms-master/ppu_vbl_nmi/ppu_vbl_nmi.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..6000 {
        console.step_frame();
        if let Some((status, text)) = report(&console)
            && status != 0x80
        {
            println!("STATUS={status:#04X}");
            println!("TEXT_START\n{text}\nTEXT_END");
            return;
        }
    }
    println!("no result");
}

/// Dumps the result screen of the two sprite-hit test ROMs.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_hit_pair() {
    for (rom, out) in [
        (
            "nes-test-roms-master/sprite_hit_tests_2005.10.05/01.basics.nes",
            "_shots/hit01.ppm",
        ),
        (
            "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes",
            "_shots/hit03.ppm",
        ),
    ] {
        if !std::path::Path::new(rom).is_file() {
            continue;
        }
        let cart = Cartridge::from_file(rom).expect("failed to load ROM");
        let mut console = NesConsole::from_cartridge(cart);
        let mut buf = vec![0u32; 256 * 240];
        for _ in 0..600u64 {
            console.step_frame();
        }
        console.read_frame_buffer(&mut buf);
        let mut ppm = "P6\n256 240\n255\n".to_string().into_bytes();
        for &px in buf.iter() {
            ppm.push(((px >> 16) & 0xFF) as u8);
            ppm.push(((px >> 8) & 0xFF) as u8);
            ppm.push((px & 0xFF) as u8);
        }
        std::fs::write(out, ppm).unwrap();
    }
}

/// TEMPORARY: per-frame sprite-0 state for the alignment test.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_hit_align() {
    let path = std::env::var("ROM_PATH").unwrap_or_else(|_| {
        "nes-test-roms-master/sprite_hit_tests_2005.10.05/02.alignment.nes".to_string()
    });
    if !std::path::Path::new(&path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(&path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..40u64 {
        console.step_frame();
        let ppu = &console.bus.ppu;
        println!(
            "f={f:02} mask={:02X} hit=({},{}) z={} oam0=({},{:02X},{:02X},{}) v={:04X} t={:04X}",
            ppu.mask,
            ppu.split_hit.0,
            ppu.split_hit.1,
            ppu.status.sprite_zero_hit as u8,
            ppu.oam[0],
            ppu.oam[1],
            ppu.oam[2],
            ppu.oam[3],
            ppu.v,
            ppu.t
        );
    }
}

/// Traces OAM0 / mask / hit changes while 03.corners runs.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_corners() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut last: (u8, u8, u8, u8, u8, u16, u16) = (0, 0, 0, 0, 0, 0, 0);
    for f in 0..300u64 {
        console.step_frame();
        let ppu = &console.bus.ppu;
        let cur = (
            ppu.mask,
            ppu.oam[0],
            ppu.oam[1],
            ppu.oam[2],
            ppu.oam[3],
            ppu.split_hit.0,
            ppu.split_hit.1,
        );
        if cur != last {
            println!(
                "f={f} mask={:02X} oam0=({},{:02X},{:02X},{}) hit=({},{})",
                cur.0, cur.1, cur.2, cur.3, cur.4, cur.5, cur.6
            );
            last = cur;
        }
    }
}

/// Dumps 03.corners frames 6..12 and reports non-black pixel counts.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_corners_frames() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    let mut buf = vec![0u32; 256 * 240];
    for f in 0..13u64 {
        console.step_frame();
        if f >= 6 {
            console.read_frame_buffer(&mut buf);
            let nz = buf.iter().filter(|&&p| p != 0).count();
            println!("frame {f}: non-black {nz}");
        }
    }
}

/// Checks whether the CHR-RAM writes of 03.corners survive.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_chr_ram() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    println!("is_chr_ram={}", cart.is_chr_ram());
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..10u64 {
        console.step_frame();
    }
    let ppu = &console.bus.ppu;
    let nz = ppu.chr_ram.iter().filter(|&&b| b != 0).count();
    println!("chr nonzero bytes = {nz}");
    println!("chr[0..16]   {:02X?}", &ppu.chr_ram[0..16]);
    println!("chr[0x1000..] {:02X?}", &ppu.chr_ram[0x1000..0x1010]);
    let nz_nt = ppu.vram[0..1024].iter().filter(|&&b| b != 0).count();
    println!("nametable nonzero = {nz_nt}");
}

/// Checks which pattern table the sprite uses and where tile 7 has pixels.
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_tile7() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for _ in 0..9u64 {
        console.step_frame();
    }
    let ppu = &console.bus.ppu;
    println!(
        "spr_pt={:04X} bg_pt={:04X}",
        ppu.ctrl.sprite_pattern_addr, ppu.ctrl.background_pattern_addr
    );
    for base in [0x70usize, 0x1070] {
        let hex: Vec<String> = ppu.chr_ram[base..base + 16]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        println!("tile7@{base:04X}: {}", hex.join(" "));
    }
}

/// Shows OAM[0] before and after each frame (DMA apply timing).
#[test]
#[ignore = "slow, needs local ROMs: cargo test --release -- --ignored"]
fn diag_oam_timing() {
    let path = "nes-test-roms-master/sprite_hit_tests_2005.10.05/03.corners.nes";
    if !std::path::Path::new(path).is_file() {
        return;
    }
    let cart = Cartridge::from_file(path).expect("failed to load ROM");
    let mut console = NesConsole::from_cartridge(cart);
    for f in 0..11u64 {
        let before = {
            let o = console.bus.ppu.oam;
            (o[0], o[1], o[2], o[3])
        };
        console.step_frame();
        let after = {
            let o = console.bus.ppu.oam;
            (o[0], o[1], o[2], o[3])
        };
        if f >= 6 {
            println!("f={f} before={before:?} after={after:?}");
        }
    }
}

// ── Sweep ────────────────────────────────────────────────────────────────
// `diag_sweep_dir` boots every ROM under a directory and classifies how it
// ended. It is the tool that produced the coverage report in
// `docs/test-rom-coverage.md`; `diag_sweep` (a hardcoded list) is gone.

/// Recursively collect every `.nes` file under `dir`, sorted by path.
fn collect_roms(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_roms(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("nes"))
        {
            out.push(path);
        }
    }
}

/// Extracts a readable message from a caught panic payload.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Boots one ROM and classifies how it ended.
///
/// Returns `<mapper>|<verdict>|<text>`, where verdict is `PASS`, `FAIL(code)`,
/// `TIMEOUT` (still `$80` when the frame budget ran out), `NEEDS_RESET`
/// (`$81` survived every reset press the harness was willing to make) or
/// `NO_PROTOCOL` (the ROM never wrote the `DE B0 61` signature).
fn sweep_one_rom(path: &std::path::Path, max_frames: u64) -> String {
    let mapper = std::fs::read(path)
        .ok()
        .filter(|bytes| bytes.len() >= 16)
        .map_or(0, |bytes| (bytes[7] & 0xF0) | (bytes[6] >> 4));

    let cart = match Cartridge::from_file(path.to_string_lossy().as_ref()) {
        Ok(cart) => cart,
        Err(err) => return format!("{mapper}|LOAD_ERR|{err}"),
    };
    let mut console = NesConsole::from_cartridge(cart);

    let (observed, seen_protocol) = run_until_result(&mut console, max_frames);
    if let Some((status, text)) = observed {
        // A ROM that is still `$80` when the budget runs out did not fail an
        // assertion, it just needs more frames (apu_mixer, the all-in-one
        // instruction suites, ...).
        if status == 0x80 {
            return format!("{mapper}|TIMEOUT|{}", sweep_text(&text));
        }
        let verdict = match status {
            0x81 => "NEEDS_RESET".to_string(),
            0x00 => "PASS".to_string(),
            code => format!("FAIL({code:#04X})"),
        };
        return format!("{mapper}|{verdict}|{}", sweep_text(&text));
    }

    let zp_f0 = console.bus.ram_data()[0x00F0];
    let zp_f8 = console.bus.ram_data()[0x00F8];
    let verdict = if seen_protocol {
        "TIMEOUT"
    } else {
        "NO_PROTOCOL"
    };
    format!(
        "{mapper}|{verdict}|zpF0={zp_f0:#04X} zpF8={zp_f8:#04X} screen={}",
        nametable_text(&console)
    )
}

/// Flattens a ROM's multi-line report into one sweep column.
fn sweep_text(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '|' => ' ',
            c => c,
        })
        .collect();
    flat.trim().chars().take(400).collect()
}

/// Reads the most text-like of the four nametables and renders it as text.
///
/// Many older test ROMs (blargg's 2005 suite, MMC3 IRQ tests) only print their
/// result on screen. Their fonts are ASCII-based, so the tile index of a
/// printable glyph is close to its character code; rows are joined with `/`
/// and unknown tiles become `.`.
///
/// The ROM may draw into any of the four nametables depending on its mirroring,
/// so this picks whichever 1 KiB page has the most printable tiles.
fn nametable_text(console: &NesConsole) -> String {
    let vram = &console.bus.ppu.vram;
    let score = |base: usize| {
        (0..960)
            .filter(|&i| (0x20..0x7F).contains(&vram[base + i]))
            .count()
    };
    let base = [0, 1024, 2048, 3072]
        .into_iter()
        .max_by_key(|&base| score(base))
        .unwrap_or(0);

    let mut rows = Vec::new();
    for row in 0..30 {
        let start = base + row * 32;
        let text: String = (0..32)
            .map(|col| {
                let tile = vram[start + col];
                if (0x20..0x7F).contains(&tile) {
                    tile as char
                } else {
                    '.'
                }
            })
            .collect();
        let trimmed = text.trim().to_string();
        if !trimmed.trim_matches('.').is_empty() {
            rows.push(trimmed);
        }
    }
    rows.join("/")
}

/// Sweeps every test ROM under `SWEEP_DIR` and prints one line per ROM.
///
/// Opt-in: the sweep boots the whole collection and takes minutes, so it must
/// not run as part of `-- --ignored`. Without `SWEEP_DIR` it prints one line
/// and returns.
///
/// Environment:
/// - `SWEEP_DIR` (required, e.g. `nes-test-roms-master`)
/// - `SWEEP_FRAMES` (default 2000) frame budget per ROM; the loop ends early
///   once the `$6000` protocol reports a final status.
/// - `SWEEP_FILTER` (default empty) case-sensitive substring on the relative
///   path, e.g. `SWEEP_FILTER=mmc3`.
///
/// Output is pipe-separated so it can be diffed against the reference results
/// in `nes-test-roms-master/test_roms.xml`:
///
/// ```text
/// SWEEP root=... roms=N frames=2000
/// ROM|<relative path>|<mapper>|<verdict>|<text>
/// ```
///
/// A panicking mapper or ROM is reported as `PANIC` and does not end the run.
#[test]
#[ignore = "sweep is slow; run with SWEEP_DIR=... cargo test --release -- --ignored diag_sweep_dir --nocapture"]
fn diag_sweep_dir() {
    let Ok(dir) = std::env::var("SWEEP_DIR") else {
        println!("diag_sweep_dir: set SWEEP_DIR={ROM_ROOT} to scan the collection");
        return;
    };
    let root = std::path::PathBuf::from(dir);
    let max_frames: u64 = std::env::var("SWEEP_FRAMES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(2000);
    let filter = std::env::var("SWEEP_FILTER").unwrap_or_default();

    let mut roms = Vec::new();
    collect_roms(&root, &mut roms);
    roms.retain(|path| {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        filter.is_empty() || relative.contains(&filter)
    });
    println!(
        "SWEEP root={} roms={} frames={max_frames}",
        root.display(),
        roms.len()
    );

    // A crashing mapper must not abort the sweep, and its panic message is
    // reported on the ROM's own line instead of on stderr.
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for path in &roms {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sweep_one_rom(path, max_frames)
        }));
        let columns = match outcome {
            Ok(columns) => columns,
            Err(payload) => format!("?|PANIC|{}", sweep_text(&panic_message(payload))),
        };
        println!("ROM|{relative}|{columns}");
    }
    std::panic::set_hook(previous_hook);
}
