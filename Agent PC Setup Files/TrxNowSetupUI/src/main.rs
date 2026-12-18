//! =============================================================
//!    TrxNow Agent PC Setup
//! =============================================================
//!    Version 2.7.0
//!    Last Updated: 12/18/2026
//!    Developer: Gavin Norwood
//!    Email: gavin.norwood@trx-now.com
//! =============================================================
//!    2.7.0  Syncro: installs the .NET Framework first if it is missing.
//!           ClassroomSpy Pro: started and confirmed running after the install.
//!           New menu item 11 adds a password to the signed-in account if it
//!           has none. It starts unticked in the full install.
//!    2.6.0  New menu item 10 adds the USB unlock tray icon on PCs where
//!           the USB block was run. Other PCs skip it. It is part of the full install.
//!    2.5.0  New menu item 10 wipes the Canon UFRII printers, ports and
//!           drivers and reinstalls the driver from the USB drive.
//!    2.4.1  Confirms the lock screen shows the same image as the desktop.
//!    2.4.0  The wallpaper can be chosen by hand. Final Check shows
//!           whether the PC is ready to hand over. The app has an icon.
//!    2.3.0  The wallpaper depends on location: TrxNow in the US,
//!           DAA in Canada.
//!    2.2.0  Every menu item has a tick box, in the order the full
//!           install runs them, and the full install runs only the
//!           ticked ones. Allied Dispatch and Windows App removed.
//!           Tow truck animation. The PC restarts by force after the
//!           rename. The full install checks for problems first.
//!    2.1.0  Shortcut, bookmarks and wallpaper apply to all users.
//!           Pass/fail checklist with Retry Failed. Full install skips software that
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

mod account;
mod actions;
mod ui;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LAST_UPDATED: &str = "12/18/2026";
pub const DEVELOPER: &str = "Gavin Norwood";
pub const EMAIL: &str = "gavin.norwood@trx-now.com";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    actions::cleanup_old_update();
    actions::PREVIEW.store(has("--preview"), std::sync::atomic::Ordering::Relaxed);
    // Which menu items were ticked, so a resumed full install runs the same ones.
    let ticks = args
        .iter()
        .find_map(|a| a.strip_prefix("--ticks="))
        .and_then(|n| n.parse().ok())
        .unwrap_or(u32::MAX);
    if let Some(label) = args.iter().find_map(|a| a.strip_prefix("--wallpaper=")) {
        actions::Wallpaper::from_label(label).select();
    }
    ui::run(has("--resume-full").then_some(ticks));
}
