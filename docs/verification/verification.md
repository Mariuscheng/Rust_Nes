# 功能驗證地圖（feature map）

> 狀態：**持續更新**。
> 目的：用使用者的視角回答「這個模擬器能做什麼、每一項怎麼被驗證、證據在哪」。
> 讀者：要改功能的人、要判斷「改了會不會壞」的人、以及 review 時只想看證據的人。

執行方式：

```powershell
pwsh -File scripts/verify.ps1        # 61 個單元/契約測試
pwsh -File scripts/verify.ps1 -Full  # 再加上 63 個 ignored：ROM 回歸 + golden frames
```

狀態欄三種：**自動**（每次 `verify.ps1` 都跑）、**ROM**（`-Full` 才跑，需要本機
`nes-test-roms-master/`）、**手動**（沒有自動證據，只有量測記錄）。

## 1. 功能 → 驗證 → 證據

| 功能（使用者視角） | 怎麼驗證 | 證據 | 狀態 |
|---|---|---|---|
| 6502 全 256 個 opcode | blargg 指令套件 + 凍結的存取排程表 | `instr_test_v5_passes`（16 singles + 2 suite）、`instr_test_v3_passes`、`nes_instr_test_passes`、`schedule_table_matches_handlers` | ROM / 自動 |
| 指令週期、page-cross、dummy access | 時序套件 + 存取順序單元測試 | `instr_timing_passes`、`branch_timing_passes`、`cpu_timing_test6_passes`、`lda_abs_x_page_cross_reads_the_wrong_address_first` | ROM / 自動 |
| 中斷（NMI/IRQ/BRK）與 I flag 時序 | cpu_interrupts 套件 + poll 單元測試 | `cpu_interrupts_passes`、`cpu_interrupts_nmi_and_brk_passes`、`interrupt_poll_tests`（9 個）、`taken_branch_polls_one_cycle_early` | ROM / 自動 |
| VBL / NMI 逐 dot 時序 | ppu_vbl_nmi 與舊版套件 | `ppu_vbl_nmi_passes`、`ppu_vbl_nmi_on_timing_passes`、`vbl_nmi_timing_passes` | ROM |
| 背景渲染（nametable / attribute / scroll） | blargg PPU 2005 + golden frames | `blargg_ppu_2005_passes`、`golden_frames_match`（Mario / 1942 / 1943 檢查點） | ROM |
| Sprite 0 hit | sprite_hit 套件（11 片） | `sprite_hit_suite_passes` | ROM |
| Sprite overflow（含硬體的 buggy 行為） | sprite_overflow 套件 + 單元測試 | `sprite_overflow_passes`、`overflow_latches_on_the_ninth_in_range_sprite`、`overflow_uses_the_buggy_byte_scan` | ROM / 自動 |
| OAM 讀寫與 PPU open bus | oam_read / ppu_open_bus | `oam_read_passes`、`ppu_open_bus_passes` | ROM |
| 五聲道 APU（Pulse/Triangle/Noise/DMC） | apu_test + blargg 2005 | `apu_test_passes`、`apu_dmc_basics_passes`、`blargg_apu_2005_singles_pass`（11 片）、`apu_pulse_produces_samples` | ROM / 自動 |
| Frame counter 與寫入 jitter | 時序套件 + 單元測試 | `apu_irq_flag_timing_passes`、`apu_len_halt_timing_passes`、`apu_frame_counter_odd_jitter_sequence_length` | ROM / 自動 |
| 混音（非線性） | apu_mixer（4 片，>1000 幀） | `apu_mixer_passes` | ROM |
| 手把輸入 | read_joy3 + 單元測試 | `read_joy3_passes`、`joypad_serial_reads`、`joypad_strobe_high_continuously_returns_a` | ROM / 自動 |
| Save / Load state | 往返 + 載回新主機 + 截斷原子性 + frame 基準同步 + 格式 pin + 9 個 mapper | `save_load_save_is_byte_identical`、`loaded_state_resumes_identically_on_a_fresh_console`、`truncated_state_leaves_console_untouched`、`load_state_syncs_frame_baseline`、`state_format_is_pinned`（20917 bytes / FNV-1a `12664245174736396932`）、`every_mapper_round_trips_its_state` | 自動 |
| Battery save | MMC1 / NROM 往返 | `battery_save_round_trips`、`nrom_battery_save_round_trips`、`rom_without_battery_has_no_save_path` | 自動 |
| Reset（暖開機） | reset 單元測試 + ROM | `reset_preserves_ram_and_reruns_the_reset_vector`、`reset_is_a_seven_cycle_sequence_that_decrements_s`、`cpu_reset_passes`、`apu_reset_passes` | 自動 / ROM |
| Mapper 切換（MMC1 / MMC3 / FME-7） | 單元測試 + ROM | `mmc1_control_bits_select_mirroring`、`mmc3_irq_passes`、`mmc3_scanline_counter_passes`、`chr_dirty_marks_only_the_bank_a_write_touches` | 自動 / ROM |
| CHR 同步（mid-frame 換 bank） | 單元測試 + golden + 量測 | `chr_refresh_only_copies_banks_a_write_can_touch`、`golden_frames_match`、Kirby 3.87→2.72 ms（`chr-banking.md` §5） | 自動 / 手動 |
| 壞 ROM 的錯誤處理 | 單元測試 | `unsupported_mapper_is_a_load_error_not_a_panic`（回 `Err`，不中止程式） | 自動 |
| ROM 相容性盤點 | 掃描工具（需本機 ROM） | `diag_sweep_dir`；290 片結果在 `test-rom-coverage.md` | 手動 |
| 視窗 / 鍵盤 / 音訊裝置 / DPI / 計時器 | **沒有自動測試** | 只有 `window.rs` / `pacer.rs` 手動執行；量測見 `core/architecture.md` §2.6 | 手動 |
| 畫面節奏（pacing） | 節奏微調邏輯有單元測試；實機抖動為手動量測 | `pacer_tests`（3 個：`low_audio_queue_speeds_up_and_clamps_at_min`、`high_audio_queue_slows_down_and_clamps_at_max`、`expired_deadline_resyncs_instead_of_bursting`）；p50 16.62 ms、p99 18.44 ms（Mario 20 s，人工量測） | 自動 / 手動 |
| 音質 | **沒有自動測試** | `apu_produces_audio` 只證明有非零樣本；聽感需人耳 | 手動 |

## 2. 缺口（誠實清單）

- **平台層**（`window.rs` / `pacer.rs` / `audio.rs`）：視窗、鍵盤、DPI、`timeBeginPeriod`、音訊裝置
  都沒有自動測試；行為只能靠手動執行與量測。
- **畫面節奏**：p50/p99 是人工量測，沒有回歸測試——改動 pacing 後不會有人自動發現退步。
- **音質**：只能人耳判斷；`apu_mixer_passes` 驗的是混音公式，不是聽感。
- **MMC5**：`$5120-$512B` CHR bank、ExRAM、scanline IRQ 未實作（見 README 的 mapper 表）。
- **DMA 仲裁**：`sprdma_and_dmc_dma` 等 7 片需要 sub-cycle DMA engine（`test-rom-coverage.md` §4.3）。
- **`ppu_read_buffer`**：卡住，原因未查（§4.4）。
- **MMC3 revision A**：與 revision B 互斥，3 片必定失敗，屬設計取捨而非缺口。

## 3. 維護規則

1. **新增功能就新增一列**。沒有自動證據就標「手動」，不要留空——缺口被看見才可能被補。
2. **修 bug 就把重現變成測試**，並更新對應列。這比在 commit message 寫「已修」有用：
   下一隻 agent 只會相信會紅的檢查（`AGENTS.md` 的修正階梯）。
3. **改驗證方式就同步兩張表**：這張是「功能視角」，`test-rom-coverage.md` 是
   「ROM 視角」；同一件事在兩邊的描述不能互相矛盾。
4. 本表只寫「怎麼驗、證據在哪」，不寫實作細節；機制與取捨在 `architecture.md`、
   `design-decisions.md`。
