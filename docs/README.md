# Rust_Nes Documentation Index

This directory is organized into four sections: **Core Specifications (`core/`)**, **Verification & Audits (`verification/`)**, **Refactoring Plans (`plans/`)**, and **GPUI Desktop Frontend Proposal (`Rust_UI/`)**.
Code style and quality-gate contracts live in the repository root [`AGENTS.md`](../AGENTS.md).

Suggested reading path: **Root README → this page → [`core/architecture.md`](core/architecture.md) → [`core/design-decisions.md`](core/design-decisions.md)** (the 5-minute engineering overview).
Before modifying any core timing logic, read the danger zones in [`core/hardware-timing.md`](core/hardware-timing.md) §7 first.

## Core Specifications & Decisions (`core/`)

| Document | Contents | When to Read |
|---|---|---|
| [`core/architecture.md`](core/architecture.md) | Module layering, execution model, save-state format, settled trade-offs, common modification SOPs | Adding a mapper/instruction, changing module boundaries, or touching save states |
| [`core/design-decisions.md`](core/design-decisions.md) | 10 core ADRs: options, decision & rationale, trade-offs, and verification | Challenging an existing mechanism, code reviews, or explaining "why it was built this way" |
| [`core/hardware-timing.md`](core/hardware-timing.md) | Time units, verified CPU/PPU/APU/DMA/MMC3 timing contracts, and danger zones | Before touching any cycle/dot timing (start with §7) |
| [`core/chr-banking.md`](core/chr-banking.md) | `PPU::chr_ram` mirror mechanics, dirty block mask contract, and benchmarks | Modifying PPU pattern fetches or implementing MMC5 / VRC6 CHR banking |

## Verification & Audits (`verification/`)

| Document | Contents | When to Read |
|---|---|---|
| [`verification/verification.md`](verification/verification.md) | User-visible features → verification method → evidence, plus honest gap list | Confirming how a feature is tested or reviewing verification evidence |
| [`verification/test-rom-coverage.md`](verification/test-rom-coverage.md) | `nes-test-roms-master/` regression coverage, sweep tooling, and remaining known gaps | Expanding test coverage or picking the next hardware compatibility gap to fix |

## Plans & Proposals (`plans/`, `Rust_UI/`)

| Document | Contents | Status |
|---|---|---|
| [`plans/pre-refactoring-plan.md`](plans/pre-refactoring-plan.md) | Batched core deduplication and contract-alignment refactoring plan (Batches 1–4) | Completed plan (historical record) |
| [`Rust_UI/README.md`](Rust_UI/README.md) | GPUI desktop emulator frontend concept, architecture, portable `.exe` packaging, and spikes | Frontend blueprint (pre-implementation) |

## Verification Baseline

Local verification is anchored on `scripts/verify.ps1`:

```powershell
pwsh -File scripts/verify.ps1        # fmt + clippy + policy scans + unit tests
pwsh -File scripts/verify.ps1 -Full  # adds ignored ROM regressions & golden frames
```
