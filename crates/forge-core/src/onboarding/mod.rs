//! First-run experience and in-IDE help, the logic without the UI:
//!
//! * [`doctor`]: Help > Check Environment, the status of the tools the
//!   IDE works with (rustc, rust-analyzer, Nim, Zig, Python, git, Docker,
//!   ssh, Craw) and the fix for each one that is missing;
//! * [`checklist`]: the Getting Started checklist and what ticks it;
//! * [`guided`]: the guided tours (the product tour, the sample database
//!   walkthrough): steps that point at a part of the window;
//! * [`helpindex`]: the full-text index of the built help
//!   (`assets/search-index.js`), searched from inside the IDE;
//! * [`areas`]: which guide F1 opens for a tool window or a command.
//!
//! The UI is in `designer/ide/features/onboarding.rs`; the Start page's
//! Get Started cards are in `features/welcome.rs`.

pub mod areas;
pub mod checklist;
pub mod doctor;
pub mod guided;
pub mod helpindex;
