//! Test modules mounted from `src/main.rs` under `#[cfg(test)]`.
//!
//! Nothing here reaches a release build. The individual files are unit,
//! ROM-regression (`#[ignore]`) and golden-frame tests; see
//! `docs/core/architecture.md` for the strategy.

mod battery_tests;
mod frame_tests;
mod interrupt_poll_tests;
mod mirroring_tests;
mod rom_header_tests;
mod schedule_tests;
mod state_tests;
