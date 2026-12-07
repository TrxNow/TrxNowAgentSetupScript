//! =============================================================
//!    TrxNow Agent PC Setup
//! =============================================================
//!    Version 2.1.0
//!    Last Updated: 12/4/2026
//!    Developer: Gavin Norwood
//!    Email: gavin.norwood@trx-now.com
//! =============================================================
//!    2.1.0  Shortcut, bookmarks and wallpaper apply to all users.
//!           Allied Dispatch location picker. Pass/fail checklist
//!           with Retry Failed. Full install skips software that
//!           is already installed. The app is code signed.
//!    2.0.0  Rust window UI replaces the batch menu. The PC rename
//!           question now comes first in the full install, with a
//!           restart prompt and automatic resume after restarting.
//!    1.0.4  Last batch version.
//! =============================================================
//!    To release a new version, change it in Cargo.toml (the UI
//!    reads it from there), LAST_UPDATED below and this header,
//!    then run build.ps1.

#![windows_subsystem = "windows"]

mod actions;
mod ui;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LAST_UPDATED: &str = "12/4/2026";
pub const DEVELOPER: &str = "Gavin Norwood";
pub const EMAIL: &str = "gavin.norwood@trx-now.com";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    actions::PREVIEW.store(has("--preview"), std::sync::atomic::Ordering::Relaxed);
    let site = args
        .iter()
        .find_map(|a| a.strip_prefix("--site="))
        .and_then(|n| n.parse().ok())
        .filter(|n| *n < actions::SITES.len());
    ui::run(has("--resume-full").then_some(site));
}
