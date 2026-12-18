//! The setup steps, ported from ...RunToSetupNewAgentPCLegacy.bat.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PAYLOAD_FOLDER: &str = "Agent PC Setup Files";
const WALLPAPER: &str = "TrxNow Background.jpg";
/// The Canadian wallpaper is built into the program, so an updated program has it on any drive.
const WALLPAPER_CA: &str = "DAA Background.png";
const WALLPAPER_CA_IMAGE: &[u8] = include_bytes!("DAA Background.png");
const SHORTCUT: &str = "Login - Salesforce.url";
const RESUME_TASK: &str = "TrxNowSetupResume";
const BOOKMARKS_PS: &str = include_str!("bookmarks.ps1");
const WALLPAPER_PS: &str = include_str!("set-wallpaper.ps1");
const WALLPAPER_TASK_PS: &str = include_str!("wallpaper-task.ps1");
const USB_WATCH_PS: &str = include_str!("usb-watch.ps1");
const USB_UNLOCK_PS: &str = include_str!("usb-unlock.ps1");
const USB_LOCK_PS: &str = include_str!("usb-lock.ps1");
const USB_TRAY_TASK_PS: &str = include_str!("usb-tray-task.ps1");
const SYNCRO_DEPS_PS: &str = include_str!("syncro-deps.ps1");
/// Optional offline .NET Framework 4.8 installer on the USB drive, for PCs without internet.
const NET_OFFLINE: &str = "ndp48-x86-x64-allos-enu.exe";
const CLASSROOM_PS: &str = include_str!("classroom-launch.ps1");
const CANON_PS: &str = include_str!("reset-canon-printers.ps1");
/// The extracted Canon UFRII driver goes in this folder inside "Agent PC Setup Files" on the USB drive.
const CANON_FOLDER: &str = "Canon UFRII Driver";

/// `--preview`: log what would happen without changing anything on the PC.
pub static PREVIEW: AtomicBool = AtomicBool::new(false);

pub fn preview() -> bool {
    PREVIEW.load(Ordering::Relaxed)
}

pub type Log<'a> = &'a dyn Fn(&str);

/// Which wallpaper to set: chosen by location, or forced by the technician.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wallpaper {
    Auto,
    TrxNow,
    Daa,
}

static WALLPAPER_CHOICE: AtomicU8 = AtomicU8::new(0);

impl Wallpaper {
    pub fn current() -> Self {
        match WALLPAPER_CHOICE.load(Ordering::Relaxed) {
            1 => Wallpaper::TrxNow,
            2 => Wallpaper::Daa,
            _ => Wallpaper::Auto,
        }
    }

    pub fn select(self) {
        WALLPAPER_CHOICE.store(self as u8, Ordering::Relaxed);
    }

    pub fn next(self) -> Self {
        match self {
            Wallpaper::Auto => Wallpaper::TrxNow,
            Wallpaper::TrxNow => Wallpaper::Daa,
            Wallpaper::Daa => Wallpaper::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Wallpaper::Auto => "Auto",
            Wallpaper::TrxNow => "TrxNow",
            Wallpaper::Daa => "DAA",
        }
    }

    /// Reads a label back, for the install that resumes after a restart.
    pub fn from_label(text: &str) -> Self {
        [Wallpaper::TrxNow, Wallpaper::Daa]
            .into_iter()
            .find(|w| w.label() == text)
            .unwrap_or(Wallpaper::Auto)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    /// Only listed in the checklist; renaming needs a name, so it runs through `rename_pc`.
    Rename,
    Chrome,
    ClassroomSpy,
    LocalAccount,
    Syncro,
    Salesforce,
    Wallpaper,
    TimeZone,
    /// Adds the unlock tray icon on PCs where the USB block script was run; skips other PCs.
    UsbTray,
    /// Adds a password to the signed-in account if it has none.
    Password,
    /// Wipes the Canon UFRII printers and drivers and reinstalls them. Not part of the full install.
    CanonPrinter,
}

impl Step {
    pub fn label(self) -> String {
        match self {
            Step::Rename => "Rename PC".into(),
            Step::Chrome => "Chrome + bookmarks".into(),
            Step::ClassroomSpy => "ClassroomSpy Pro".into(),
            Step::LocalAccount => "CSS account".into(),
            Step::Syncro => "Syncro".into(),
            Step::Salesforce => "Salesforce shortcut".into(),
            Step::Wallpaper => "Wallpaper/lock".into(),
            Step::TimeZone => "Time zone (EST)".into(),
            Step::UsbTray => "USB unlock tray icon".into(),
            Step::Password => "Account password".into(),
            Step::CanonPrinter => "Canon UFRII reset".into(),
        }
    }
}

/// Folder holding the installers: next to the .exe, or in "Agent PC Setup Files" beside it.
fn payload_dir() -> PathBuf {
    let here = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    let sub = here.join(PAYLOAD_FOLDER);
    if sub.is_dir() {
        sub
    } else {
        here
    }
}

fn payload(name: &str) -> Result<PathBuf, String> {
    let path = payload_dir().join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("File not found: {}", path.display()))
    }
}

fn run_installer(file: &str, log: Log) -> Result<(), String> {
    let path = payload(file)?;
    if preview() {
        log(&format!("[preview] would run {}", path.display()));
        return Ok(());
    }
    let status = Command::new(&path)
        .current_dir(payload_dir())
        .status()
        .map_err(|e| format!("Could not start {file}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{file} exited with {status}"))
    }
}

/// Runs a hidden console program and copies its output to the log.
fn run_hidden(program: &str, args: &[&str], vars: &[(&str, &str)], log: Log) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in vars {
        cmd.env(key, value);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Could not start {program}: {e}"))?;
    // Drain stderr on its own thread so neither pipe can fill up and stall the child.
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    if let Some(s) = child.stdout.take() {
        for line in BufReader::new(s).split(b'\n').map_while(Result::ok) {
            let text = String::from_utf8_lossy(&line);
            if !text.trim().is_empty() {
                log(text.trim_end());
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    for line in errors.join().unwrap_or_default().lines() {
        if !line.trim().is_empty() {
            log(line.trim_end());
        }
    }
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

/// Values are passed as environment variables, never pasted into the script text.
fn powershell(script: &str, vars: &[(&str, &str)], what: &str, log: Log) -> Result<(), String> {
    if preview() {
        log(&format!("[preview] would {what}"));
        return Ok(());
    }
    let wrapped = format!(
        "$ProgressPreference = 'SilentlyContinue'; try {{ {script} }} catch {{ Write-Output $_.Exception.Message; exit 1 }}"
    );
    run_hidden(
        "powershell.exe",
        &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &wrapped],
        vars,
        log,
    )
    .map_err(|e| format!("Failed to {what} ({e})"))
}

fn chrome(log: Log) -> Result<(), String> {
    log("Installing Chrome...");
    let installed = run_installer("ChromeSetup.exe", log);
    if installed.is_ok() {
        log("Chrome installation complete.");
    }
    // The batch script adds the bookmarks whatever the installer returned.
    log("Adding default Chrome bookmarks (merge if present)...");
    installed.and(bookmarks_for_all_users(log))
}

/// Every existing profile, plus "Default", which Windows copies for new users.
fn user_profiles() -> Result<Vec<PathBuf>, String> {
    let drive = env::var("SystemDrive").map_err(|_| "SystemDrive is not set")?;
    let users = PathBuf::from(format!("{drive}\\Users"));
    let entries = fs::read_dir(&users).map_err(|e| format!("Cannot list {}: {e}", users.display()))?;
    Ok(entries
        .flatten()
        // "All Users" and "Default User" are links to other folders.
        .filter(|e| e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false))
        .filter(|e| !e.file_name().eq_ignore_ascii_case("Public"))
        .map(|e| e.path())
        .filter(|p| p.join("AppData").join("Local").is_dir())
        .collect())
}

fn bookmarks_for_all_users(log: Log) -> Result<(), String> {
    let mut failed = Vec::new();
    for profile in user_profiles()? {
        let name = profile.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let file = profile.join(r"AppData\Local\Google\Chrome\User Data\Default\Bookmarks");
        let file = file.to_string_lossy();
        let what = format!("add bookmarks for {name}");
        match powershell(BOOKMARKS_PS, &[("TRX_BOOKMARKS", &file)], &what, log) {
            Ok(()) => log(&format!("Bookmarks checked for profile: {name}")),
            Err(e) => {
                log(&e);
                failed.push(name);
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("Bookmarks failed for: {}", failed.join(", ")))
    }
}

fn classroom_spy(log: Log) -> Result<(), String> {
    log("Installing ClassroomSpy Pro...");
    run_installer("classroomspypro 4.8.3.exe", log)?;
    log("ClassroomSpy Pro installation complete.");
    launch_classroom_spy(log)
}

/// Starts the agent service and/or the Console, whichever is installed, and confirms it runs.
fn launch_classroom_spy(log: Log) -> Result<(), String> {
    log("Making sure ClassroomSpy Pro is running...");
    powershell(CLASSROOM_PS, &[("TRX_CHECK", "0")], "launch ClassroomSpy Pro", log)
}

/// Read-only, for the final check.
fn classroom_spy_check() -> Check {
    let what = "ClassroomSpy Pro";
    if already_installed(Step::ClassroomSpy).is_none() {
        return Check { what, ok: false, found: "not installed".into() };
    }
    let answer = capture_powershell(CLASSROOM_PS, &[("TRX_CHECK", "1")]).unwrap_or_default();
    match answer.lines().last().and_then(|line| line.trim().split_once('|')) {
        Some((state, found)) => Check { what, ok: state == "ok", found: found.into() },
        None => Check { what, ok: false, found: "installed, but could not check that it runs".into() },
    }
}

fn local_account(log: Log) -> Result<(), String> {
    log("Creating local account (CSS)...");
    if preview() {
        log("[preview] would create local account CSS");
        return Ok(());
    }
    if run_hidden("net.exe", &["user", "CSS"], &[], &|_| {}).is_ok() {
        log("Local account CSS already exists. Left unchanged.");
        return Ok(());
    }
    run_hidden("net.exe", &["user", "CSS", "ADS", "/add"], &[], log)
        .map_err(|e| format!("Local account CSS was not created ({e})"))?;
    log("Local account CSS created with password ADS.");
    Ok(())
}

fn syncro(log: Log) -> Result<(), String> {
    log("Checking what Syncro needs (.NET Framework 4.6.2 or newer)...");
    let offline = payload_dir().join(NET_OFFLINE);
    powershell(
        SYNCRO_DEPS_PS,
        &[("TRX_NET_OFFLINE", &offline.to_string_lossy())],
        "install the .NET Framework for Syncro",
        log,
    )?;
    log("INSTALLING SYNCRO...");
    run_installer(".SyncroSetup.exe", log)?;
    log("Syncro installation complete.");
    Ok(())
}

fn salesforce(log: Log) -> Result<(), String> {
    log("Copying Login Salesforce shortcut to the Desktop of all users...");
    let source = payload(SHORTCUT)?;
    let public = env::var_os("PUBLIC").ok_or("PUBLIC is not set")?;
    let target = PathBuf::from(public).join("Desktop").join(SHORTCUT);
    if preview() {
        log(&format!("[preview] would copy to {}", target.display()));
        return Ok(());
    }
    fs::copy(&source, &target).map_err(|e| format!("Copy failed: {e}"))?;
    log("Shortcut added to the Public Desktop.");
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Country {
    Us,
    Ca,
}

/// Prints "<country of the internet address>|<Windows region number>"; either part may be empty.
const LOCATION_PS: &str = r#"$ip = ''; $region = ''
try { $t = (Invoke-WebRequest -Uri 'https://www.cloudflare.com/cdn-cgi/trace' -UseBasicParsing -TimeoutSec 10).Content; if ($t -match '(?m)^loc=([A-Z]{2})') { $ip = $Matches[1] } } catch {}
try { $region = (Get-WinHomeLocation).GeoId } catch {}
Write-Output "$ip|$region""#;

/// The internet address decides. The Windows region is used only if that gives neither country.
fn pick_country(answer: &str) -> Option<(Country, &'static str)> {
    let (ip, region) = answer.trim().split_once('|')?;
    const ADDRESS: &str = "internet address";
    const REGION: &str = "Windows region setting";
    match (ip, region) {
        ("US", _) => Some((Country::Us, ADDRESS)),
        ("CA", _) => Some((Country::Ca, ADDRESS)),
        (_, "244") => Some((Country::Us, REGION)),
        (_, "39") => Some((Country::Ca, REGION)),
        _ => None,
    }
}

fn locate(log: Log) -> Country {
    log("Checking whether this PC is in the US or Canada...");
    let found = capture_powershell(LOCATION_PS, &[]).ok().and_then(|out| pick_country(&out));
    match found {
        Some((country, source)) => {
            let name = if country == Country::Ca { "Canada" } else { "United States" };
            log(&format!("Location: {name} (from the {source})."));
            country
        }
        None => {
            log("WARNING: Could not tell whether this PC is in the US or Canada. Using the TrxNow wallpaper.");
            Country::Us
        }
    }
}

fn wallpaper(log: Log) -> Result<(), String> {
    log("Setting wallpaper and lock screen...");
    let country = match Wallpaper::current() {
        Wallpaper::Auto => locate(log),
        choice => {
            log(&format!("Wallpaper chosen by hand: {}.", choice.label()));
            if choice == Wallpaper::Daa { Country::Ca } else { Country::Us }
        }
    };
    let (name, source) = match country {
        Country::Us => (WALLPAPER, Some(payload(WALLPAPER)?)),
        Country::Ca => (WALLPAPER_CA, None),
    };
    log(&format!("Using {name}."));
    // Copy to the PC first so the lock screen still works after the USB is removed.
    let folder = PathBuf::from(env::var_os("ProgramData").ok_or("ProgramData is not set")?).join("TrxNow");
    let local = folder.join(name);
    if !preview() {
        fs::create_dir_all(&folder)
            .and_then(|_| match &source {
                Some(file) => fs::copy(file, &local).map(drop),
                None => fs::write(&local, WALLPAPER_CA_IMAGE),
            })
            .map_err(|e| format!("Could not copy the background to the PC: {e}"))?;
    }
    let image = local.to_string_lossy().into_owned();
    let vars = [("TRX_IMAGE", image.as_str())];
    let desktop = powershell(
        "Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class Wallpaper { [DllImport(\"user32.dll\", CharSet=CharSet.Auto)] public static extern int SystemParametersInfo(int uAction, int uParam, string lpvParam, int fuWinIni); }'; if ([Wallpaper]::SystemParametersInfo(0x0014, 0, $env:TRX_IMAGE, 3) -eq 0) { throw 'Windows rejected the wallpaper change' }; Write-Output 'Wallpaper set successfully'",
        &vars,
        "set the wallpaper",
        log,
    );
    log("Attempting lock screen (requires admin)...");
    let lock = powershell(
        "$ErrorActionPreference = 'Stop'; $regPath = 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PersonalizationCSP'; if (!(Test-Path $regPath)) { New-Item -Path $regPath -Force | Out-Null }; New-ItemProperty -Path $regPath -Name LockScreenImagePath -Value $env:TRX_IMAGE -PropertyType String -Force | Out-Null; New-ItemProperty -Path $regPath -Name LockScreenImageUrl -Value $env:TRX_IMAGE -PropertyType String -Force | Out-Null; New-ItemProperty -Path $regPath -Name LockScreenImageStatus -Value 1 -PropertyType DWord -Force | Out-Null; Write-Output 'Lock screen set successfully'",
        &vars,
        "set the lock screen",
        log,
    );
    log("Setting the wallpaper for other users at their next sign-in...");
    let others = wallpaper_for_other_users(&folder, &image, log);
    desktop.and(lock).and(others)?;
    if !preview() {
        // Read both settings back: the lock screen must show the same image as the desktop.
        let check = lock_screen_now();
        if !check.ok {
            return Err(format!("The lock screen does not match the desktop: {}", check.found));
        }
        log(&format!("Confirmed lock screen: {}.", check.found));
    }
    log("Wallpaper and lock screen configuration complete.");
    Ok(())
}

/// Each user gets the wallpaper once, at sign-in, and can still change it afterwards.
fn wallpaper_for_other_users(folder: &Path, image: &str, log: Log) -> Result<(), String> {
    let script = folder.join("set-wallpaper.ps1");
    if !preview() {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let body = WALLPAPER_PS
            .replace("__IMAGE__", &image.replace('\'', "''"))
            .replace("__STAMP__", &stamp.to_string());
        // Replace rather than overwrite, so the new file belongs to the administrator.
        let _ = fs::remove_file(&script);
        fs::write(&script, body).map_err(|e| format!("Could not write {}: {e}", script.display()))?;
    }
    let path = script.to_string_lossy();
    powershell(
        WALLPAPER_TASK_PS,
        &[("TRX_SCRIPT_PATH", &path)],
        "create the sign-in wallpaper task",
        log,
    )
}

/// Where the USB block script keeps its files.
fn usb_block_dir() -> PathBuf {
    PathBuf::from(env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join("USBBlock")
}

/// Adds the unlock tray icon to a PC where the USB block script was run. The block itself is not changed.
/// A PC that never had the block is skipped.
fn usb_tray(log: Log) -> Result<Outcome, String> {
    log("Checking for the USB block...");
    let dir = usb_block_dir();
    let blocked = dir.join("Lock-USB.ps1").is_file()
        || run_hidden("schtasks.exe", &["/query", "/tn", "USBBlock-LockAtBoot"], &[], &|_| {}).is_ok();
    if !blocked {
        log("The USB block was never run on this PC. No tray icon needed.");
        return Ok(Outcome::Skipped);
    }
    if preview() {
        log("[preview] would add the USB unlock tray icon");
        return Ok(Outcome::Done);
    }
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    // The tray icon is always refreshed. The unlock and re-lock scripts are only added if missing,
    // so a PC that already has them keeps its own copies.
    for (name, text, always) in [
        ("Watch-USB.ps1", USB_WATCH_PS, true),
        ("Unlock-USB.ps1", USB_UNLOCK_PS, false),
        ("Lock-USB.ps1", USB_LOCK_PS, false),
    ] {
        let path = dir.join(name);
        if always || !path.is_file() {
            // Windows line endings, whatever the source file uses.
            fs::write(&path, text.replace("\r\n", "\n").replace('\n', "\r\n"))
                .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            log(&format!("Wrote {name}"));
        }
    }
    powershell(USB_TRAY_TASK_PS, &[("TRX_USB_DIR", &dir.to_string_lossy())], "add the USB unlock tray icon", log)?;
    log("USB unlock tray icon added. Right-click it, then Unlock USB storage, to unlock with an admin password.");
    Ok(Outcome::Done)
}

/// Removes every Canon UFRII printer, port and driver, then installs the driver from the USB drive
/// and adds the printers back. The driver is checked first, so nothing is removed without it.
fn canon_printers(log: Log) -> Result<(), String> {
    log("Resetting Canon UFRII printers and drivers...");
    let folder = payload_dir().join(CANON_FOLDER);
    let data = env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let backup = PathBuf::from(data).join("TrxNow").join(format!("canon-printers-{stamp}.json"));
    powershell(
        CANON_PS,
        &[
            ("TRX_CANON_DRIVERS", &folder.to_string_lossy()),
            ("TRX_CANON_BACKUP", &backup.to_string_lossy()),
        ],
        "reset the Canon UFRII printers",
        log,
    )
}

fn time_zone(log: Log) -> Result<(), String> {
    log("Setting time zone to Eastern Standard Time...");
    powershell(
        "Set-TimeZone -Id 'Eastern Standard Time' -ErrorAction Stop",
        &[],
        "set the time zone",
        log,
    )?;
    log("Time zone set to EST.");
    Ok(())
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    Skipped,
    Failed,
}

/// Reads one registry key in both the 64-bit and 32-bit views.
fn registry_has(key: &str) -> bool {
    ["/reg:64", "/reg:32"]
        .iter()
        .any(|view| run_hidden("reg.exe", &["query", key, view], &[], &|_| {}).is_ok())
}

/// The name of the step's software if it is already on this PC.
fn already_installed(step: Step) -> Option<&'static str> {
    const UNINSTALL: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const SERVICES: &str = r"HKLM\SYSTEM\CurrentControlSet\Services";
    let uninstall = |name: &str| registry_has(&format!("{UNINSTALL}\\{name}"));
    let service = |name: &str| registry_has(&format!("{SERVICES}\\{name}"));
    let (found, name) = match step {
        Step::Chrome => (
            // Machine-wide copies only; one user's private copy does not count.
            ["ProgramFiles", "ProgramFiles(x86)"].iter().any(|var| {
                env::var_os(var)
                    .is_some_and(|dir| PathBuf::from(dir).join(r"Google\Chrome\Application\chrome.exe").is_file())
            }),
            "Chrome",
        ),
        Step::ClassroomSpy => (
            // A stealth install of the agent has no uninstall entry, only its folder.
            uninstall("Classroom Spy Pro")
                || env::var_os("windir").is_some_and(|dir| {
                    ["SysWOW64", "System32"]
                        .iter()
                        .any(|sub| Path::new(&dir).join(sub).join(r"nlcspro\bin\csp_agtconfig.exe").is_file())
                }),
            "ClassroomSpy Pro",
        ),
        Step::Syncro => (service("Syncro"), "Syncro"),
        _ => (false, ""),
    };
    found.then_some(name)
}

/// Runs one step. With `skip_installed`, software already on the PC is not reinstalled.
pub fn run_step(step: Step, skip_installed: bool, log: Log) -> Outcome {
    log("====================================");
    let present = if skip_installed { already_installed(step) } else { None };
    let result = match (step, present) {
        (Step::Chrome, Some(name)) => {
            log(&format!("{name} is already installed. Skipping the installer."));
            log("Adding default Chrome bookmarks (merge if present)...");
            bookmarks_for_all_users(log).map(|_| Outcome::Skipped)
        }
        (Step::ClassroomSpy, Some(name)) => {
            log(&format!("{name} is already installed. Skipping the installer."));
            launch_classroom_spy(log).map(|_| Outcome::Skipped)
        }
        (Step::UsbTray, _) => usb_tray(log),
        (Step::Password, _) => crate::account::run(log),
        (_, Some(name)) => {
            log(&format!("{name} is already installed. Skipping."));
            Ok(Outcome::Skipped)
        }
        (_, None) => match step {
            Step::Rename => Err("Use the Rename PC option to rename the PC.".into()),
            Step::Chrome => chrome(log),
            Step::ClassroomSpy => classroom_spy(log),
            Step::LocalAccount => local_account(log),
            Step::Syncro => syncro(log),
            Step::Salesforce => salesforce(log),
            Step::Wallpaper => wallpaper(log),
            Step::TimeZone => time_zone(log),
            Step::UsbTray | Step::Password => Ok(()), // handled above
            Step::CanonPrinter => canon_printers(log),
        }
        .map(|_| Outcome::Done),
    };
    result.unwrap_or_else(|e| {
        log(&format!("ERROR: {e}"));
        Outcome::Failed
    })
}

/// The file a step needs from the USB drive, if any.
fn step_file(step: Step) -> Option<&'static str> {
    match step {
        Step::Chrome => Some("ChromeSetup.exe"),
        Step::ClassroomSpy => Some("classroomspypro 4.8.3.exe"),
        Step::Syncro => Some(".SyncroSetup.exe"),
        Step::Salesforce => Some(SHORTCUT),
        Step::Wallpaper => Some(WALLPAPER),
        _ => None,
    }
}

const ADMIN_CHECK: &str = "if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { exit 1 }";

/// Problems that would make the steps fail, found before anything runs. Empty if all is well.
pub fn preflight(steps: &[Step]) -> Vec<String> {
    let mut problems = Vec::new();
    if !preview() && powershell(ADMIN_CHECK, &[], "check administrator rights", &|_| {}).is_err() {
        problems.push("Not running as administrator. Installs, the rename and the lock screen will fail.".to_string());
    }
    for &step in steps {
        let Some(file) = step_file(step) else { continue };
        // Software that is already installed will be skipped, so its installer is not needed.
        if already_installed(step).is_some() {
            continue;
        }
        if let Err(e) = payload(file) {
            problems.push(format!("{}: {e}", step.label()));
        }
    }
    problems
}

// ---- Final check -----------------------------------------------------------

/// One line of the final check: what was looked at, whether it is ready, and what was found.
pub struct Check {
    pub what: &'static str,
    pub ok: bool,
    pub found: String,
}

/// Runs a console program and returns what it printed, or None if it failed.
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The text of a REG_SZ value, from what `reg query` prints.
fn reg_value(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        // Registry names ignore case.
        let (start, rest) = line.trim().split_at_checked(name.len())?;
        if !start.eq_ignore_ascii_case(name) {
            return None;
        }
        Some(rest.trim().strip_prefix("REG_SZ")?.trim().to_string())
    })
}

fn registry_text(key: &str, name: &str) -> Option<String> {
    reg_value(&output_of("reg.exe", &["query", key, "/v", name, "/reg:64"])?, name)
}

fn pc_name_check(active: Option<String>, pending: Option<String>) -> Check {
    let (ok, found) = match (active, pending) {
        (Some(active), Some(pending)) if !active.eq_ignore_ascii_case(&pending) => {
            (false, format!("{active}, restart to become {pending}"))
        }
        (Some(active), _) => {
            let upper = active.to_ascii_uppercase();
            if upper.starts_with("DESKTOP-") || upper.starts_with("LAPTOP-") {
                (false, format!("{active} (still the factory name)"))
            } else {
                (true, active)
            }
        }
        (None, _) => (false, "could not be read".into()),
    };
    Check { what: "PC name", ok, found }
}

/// Ready only if the lock screen is one of our wallpapers, the same file as the desktop,
/// and no Group Policy image overrides it.
fn lock_screen_check(desktop: Option<String>, lock: Option<String>, policy: Option<String>) -> Check {
    let file = |path: &str| path.rsplit('\\').next().unwrap_or(path).to_string();
    let (ok, found) = match (policy.filter(|p| !p.is_empty()), lock) {
        (Some(policy), _) => (false, format!("overridden by a Group Policy image, {policy}")),
        (None, None) => (false, "not set".into()),
        (None, Some(lock)) => {
            let name = file(&lock);
            let desktop = desktop.unwrap_or_default();
            if !desktop.eq_ignore_ascii_case(&lock) {
                let other = if desktop.is_empty() { "not set".into() } else { file(&desktop) };
                (false, format!("{name}, but the desktop is {other}"))
            } else if name != WALLPAPER && name != WALLPAPER_CA {
                (false, format!("{name} is not a company wallpaper"))
            } else if !Path::new(&lock).is_file() {
                (false, format!("{name} is missing from the PC"))
            } else {
                (true, format!("{name}, same as the desktop"))
            }
        }
    };
    Check { what: "Lock screen", ok, found }
}

fn lock_screen_now() -> Check {
    lock_screen_check(
        registry_text(r"HKCU\Control Panel\Desktop", "Wallpaper"),
        registry_text(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\PersonalizationCSP", "LockScreenImagePath"),
        registry_text(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization", "LockScreenImage"),
    )
}

/// Looks at the PC and changes nothing.
pub fn final_check() -> Vec<Check> {
    const NAMES: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\ComputerName";
    let yes_no = |what, ok: bool, good: &str, bad: &str| Check {
        what,
        ok,
        found: if ok { good } else { bad }.to_string(),
    };
    let installed = |what, step| yes_no(what, already_installed(step).is_some(), "installed", "not installed");

    let shortcut = env::var_os("PUBLIC").is_some_and(|p| PathBuf::from(p).join("Desktop").join(SHORTCUT).is_file());
    let zone = output_of("tzutil.exe", &["/g"]).unwrap_or_default();

    vec![
        pc_name_check(
            registry_text(&format!("{NAMES}\\ActiveComputerName"), "ComputerName"),
            registry_text(&format!("{NAMES}\\ComputerName"), "ComputerName"),
        ),
        installed("Chrome", Step::Chrome),
        classroom_spy_check(),
        installed("Syncro", Step::Syncro),
        yes_no("CSS account", output_of("net.exe", &["user", "CSS"]).is_some(), "exists", "missing"),
        yes_no("Salesforce shortcut", shortcut, "on the Public Desktop", "missing"),
        lock_screen_now(),
        Check { what: "Time zone", ok: zone.starts_with("Eastern Standard Time"), found: zone },
    ]
}

/// The final check as text, headed by whether the PC is ready to hand over.
pub fn final_report(checks: &[Check]) -> String {
    let problems = checks.iter().filter(|c| !c.ok).count();
    let head = if problems == 0 {
        "FINAL CHECK: ready to hand over.".to_string()
    } else {
        format!("FINAL CHECK: {problems} item(s) need attention.")
    };
    let lines = checks
        .iter()
        .map(|c| format!("{} {}: {}", if c.ok { "[ OK ]" } else { "[ !! ]" }, c.what, c.found));
    std::iter::once(head).chain(lines).collect::<Vec<_>>().join("\n")
}

// ---- Updates from GitHub releases ----------------------------------------

/// The releases of this repository hold the newest program (a signed .exe).
const REPO: &str = "TrxNow/TrxNowAgentSetupScript";
/// Optional file next to the program holding a GitHub token, needed only while the repository is private.
const TOKEN_FILE: &str = "update-token.txt";

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub url: String,
}

pub enum UpdateCheck {
    Latest,
    Available(Release),
    Failed(String),
}

fn token() -> String {
    let here = env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    [here, payload_dir()]
        .iter()
        .find_map(|dir| fs::read_to_string(dir.join(TOKEN_FILE)).ok())
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

/// Runs PowerShell hidden and returns what it printed.
fn capture_powershell(script: &str, vars: &[(&str, &str)]) -> Result<String, String> {
    let wrapped = format!(
        "$ProgressPreference = 'SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; try {{ {script} }} catch {{ Write-Output $_.Exception.Message; exit 1 }}"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &wrapped])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null());
    for (key, value) in vars {
        cmd.env(key, value);
    }
    let out = cmd.output().map_err(|e| format!("Could not start PowerShell: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}

/// "v2.10.1" -> [2, 10, 1]
fn parse_version(text: &str) -> Option<Vec<u32>> {
    text.trim().trim_start_matches(['v', 'V']).split('.').map(|part| part.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a > b
        }
        _ => false,
    }
}

const CHECK_SCRIPT: &str = r#"$h = @{ 'User-Agent' = 'TrxNowSetup'; 'Accept' = 'application/vnd.github+json' }
if ($env:TRX_TOKEN) { $h['Authorization'] = "Bearer $env:TRX_TOKEN" }
try { $r = Invoke-RestMethod -Uri "https://api.github.com/repos/$env:TRX_REPO/releases/latest" -Headers $h -TimeoutSec 10 }
catch { $code = 0; if ($_.Exception.Response) { $code = [int]$_.Exception.Response.StatusCode }; Write-Output "ERR|$code"; exit 0 }
$a = $r.assets | Where-Object { $_.name -like '*.exe' } | Select-Object -First 1
Write-Output ("OK|" + $r.tag_name + "|" + $a.url)"#;

/// Asks GitHub for the newest release and compares it with this version.
pub fn check_update() -> UpdateCheck {
    let token = token();
    let out = match capture_powershell(CHECK_SCRIPT, &[("TRX_REPO", REPO), ("TRX_TOKEN", &token)]) {
        Ok(out) => out,
        Err(e) => return UpdateCheck::Failed(format!("Update check failed: {e}")),
    };
    let line = out.lines().last().unwrap_or_default().trim();
    let parts: Vec<&str> = line.split('|').collect();
    match parts.as_slice() {
        ["OK", tag, url] if !url.is_empty() => {
            if is_newer(tag, crate::VERSION) {
                UpdateCheck::Available(Release { version: tag.trim_start_matches(['v', 'V']).to_string(), url: url.to_string() })
            } else {
                UpdateCheck::Latest
            }
        }
        ["OK", ..] => UpdateCheck::Failed("The latest release has no .exe file attached.".into()),
        ["ERR", "404"] => UpdateCheck::Failed(
            "No release found. The repository has no releases yet, or it is private (put a token in update-token.txt next to the program).".into(),
        ),
        ["ERR", "401"] | ["ERR", "403"] => UpdateCheck::Failed("GitHub refused access. Check the token in update-token.txt.".into()),
        ["ERR", "0"] => UpdateCheck::Failed("Could not reach GitHub. Check the internet connection.".into()),
        _ => UpdateCheck::Failed(format!("Unexpected answer from GitHub: {line}")),
    }
}

/// Downloads the file, then checks it is a program signed by the same certificate as this one.
const DOWNLOAD_SCRIPT: &str = r#"$h = @{ 'User-Agent' = 'TrxNowSetup'; 'Accept' = 'application/octet-stream' }
if ($env:TRX_TOKEN) { $h['Authorization'] = "Bearer $env:TRX_TOKEN" }
Invoke-WebRequest -Uri $env:TRX_URL -Headers $h -OutFile $env:TRX_OUT -UseBasicParsing -TimeoutSec 300
$f = [IO.File]::OpenRead($env:TRX_OUT); $m = New-Object byte[] 2; $null = $f.Read($m, 0, 2); $f.Close()
if ($m[0] -ne 77 -or $m[1] -ne 90 -or (Get-Item $env:TRX_OUT).Length -lt 100000) { throw 'The download is not a valid program.' }
$current = (Get-AuthenticodeSignature -FilePath $env:TRX_CURRENT).SignerCertificate
if ($current) {
    $new = Get-AuthenticodeSignature -FilePath $env:TRX_OUT
    if ($new.Status -eq 'HashMismatch' -or -not $new.SignerCertificate -or $new.SignerCertificate.Thumbprint -ne $current.Thumbprint) {
        Remove-Item $env:TRX_OUT -Force
        throw 'The update is not signed with the same certificate as this program, so it was not installed.'
    }
}
Write-Output 'Download verified.'"#;

fn old_copy(exe: &Path) -> PathBuf {
    PathBuf::from(format!("{}.old", exe.display()))
}

/// Removes the previous program left behind by the last update.
pub fn cleanup_old_update() {
    if let Ok(exe) = env::current_exe() {
        let _ = fs::remove_file(old_copy(&exe));
    }
}

/// Replaces this program with the release and starts the new one. Ok(false) in preview.
pub fn install_update(release: &Release, log: Log) -> Result<bool, String> {
    log("====================================");
    if preview() {
        log(&format!("[preview] would download version {} and restart into it", release.version));
        return Ok(false);
    }
    log(&format!("Downloading version {}...", release.version));
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let download = env::temp_dir().join("trxnow-setup-update.exe");
    let (out, current, token) = (download.to_string_lossy().into_owned(), exe.to_string_lossy().into_owned(), token());
    powershell(
        DOWNLOAD_SCRIPT,
        &[("TRX_URL", &release.url), ("TRX_TOKEN", &token), ("TRX_OUT", &out), ("TRX_CURRENT", &current)],
        "download the update",
        log,
    )?;
    // A running program can be renamed, so the old one stays until the next start.
    let old = old_copy(&exe);
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| format!("Could not move the current program aside: {e}"))?;
    if let Err(e) = fs::copy(&download, &exe) {
        let _ = fs::remove_file(&exe);
        let _ = fs::rename(&old, &exe);
        return Err(format!("Could not write the new program: {e}"));
    }
    let _ = fs::remove_file(&download);
    Command::new(&exe)
        .args(env::args().skip(1))
        .spawn()
        .map_err(|e| format!("Updated, but could not restart the program: {e}"))?;
    log("Update installed. Restarting...");
    Ok(true)
}

/// Windows computer-name rules.
pub fn check_pc_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err("Enter a name.")
    } else if name.len() > 15 {
        Err("The name can be at most 15 characters.")
    } else if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Err("Use only letters, numbers and hyphens.")
    } else if name.starts_with('-') || name.ends_with('-') {
        Err("The name cannot start or end with a hyphen.")
    } else if name.chars().all(|c| c.is_ascii_digit()) {
        Err("The name cannot be only numbers.")
    } else {
        Ok(())
    }
}

pub fn rename_pc(name: &str, log: Log) -> bool {
    log("====================================");
    log(&format!("Renaming PC to {name}..."));
    let result = powershell(
        "Rename-Computer -NewName $env:TRX_NAME -Force -ErrorAction Stop",
        &[("TRX_NAME", name)],
        "rename the PC",
        log,
    );
    match result {
        Ok(()) => {
            log("PC has been renamed. A restart will be required for the change to take effect.");
            true
        }
        Err(e) => {
            log(&format!("ERROR: {e}"));
            false
        }
    }
}

/// One-time logon task that reopens this program to finish the full install.
/// It deletes itself first, and looks on every drive in case the USB letter changes.
const RESUME_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$exe = $env:TRX_EXE.Replace("'", "''")
$run = "Unregister-ScheduledTask -TaskName '$env:TRX_TASK' -Confirm:`$false; `$exe = '$exe'; `$rel = `$exe.Substring(3); for (`$i = 0; `$i -lt 30; `$i++) { foreach (`$p in @(`$exe) + @(Get-PSDrive -PSProvider FileSystem | ForEach-Object { `$_.Root + `$rel })) { if (Test-Path -LiteralPath `$p) { Start-Process -FilePath `$p -ArgumentList '$env:TRX_ARGS'; exit } }; Start-Sleep -Seconds 2 }"
$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command `"$run`""
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName $env:TRX_TASK -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
Write-Output 'The full installation will resume after you sign back in.'"#;

/// `ticks` is the menu's tick-box mask, so the resumed install runs the same items.
pub fn schedule_resume(ticks: u32, log: Log) -> bool {
    let args = format!("--resume-full --ticks={ticks} --wallpaper={}", Wallpaper::current().label());
    let exe = match env::current_exe() {
        Ok(p) => p.to_string_lossy().into_owned(),
        Err(e) => {
            log(&format!("ERROR: {e}"));
            return false;
        }
    };
    let result = powershell(
        RESUME_SCRIPT,
        &[("TRX_EXE", &exe), ("TRX_TASK", RESUME_TASK), ("TRX_ARGS", &args)],
        "schedule the install to resume after restart",
        log,
    );
    match result {
        Ok(()) => true,
        Err(e) => {
            log(&format!("ERROR: {e}"));
            false
        }
    }
}

pub fn restart_pc(log: Log) -> bool {
    if preview() {
        log("[preview] would restart the PC now");
        return true;
    }
    log("The PC has been renamed. Forcing a restart in 5 seconds...");
    // /f closes any open programs without waiting for them.
    match run_hidden("shutdown.exe", &["/r", "/f", "/t", "5"], &[], log) {
        Ok(()) => true,
        Err(e) => {
            log(&format!("ERROR: restart failed ({e})"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only: prints what the skip check finds on the build PC.
    #[test]
    fn detection() {
        for step in [Step::Chrome, Step::ClassroomSpy, Step::Syncro] {
            println!("{}: {:?}", step.label(), already_installed(step));
        }
        assert!(!registry_has(r"HKLM\SOFTWARE\TrxNowNoSuchKey"));
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer("v2.3.0", "2.2.0"));
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(is_newer("v3", "2.9.9"));
        assert!(!is_newer("2.2.0", "2.2.0"));
        assert!(!is_newer("2.2", "2.2.0"));
        assert!(!is_newer("2.1.9", "2.2.0"));
        assert!(!is_newer("nightly", "2.2.0"));
    }

    #[test]
    fn country_choice() {
        let country = |answer| pick_country(answer).map(|(country, _)| country);
        assert_eq!(country("US|39"), Some(Country::Us));
        assert_eq!(country("CA|244"), Some(Country::Ca));
        assert_eq!(country("|39"), Some(Country::Ca));
        assert_eq!(country("GB|244"), Some(Country::Us));
        assert_eq!(country("|"), None);
        assert_eq!(country("garbage"), None);
    }

    /// Read-only: prints where the build PC appears to be.
    #[test]
    fn location_lookup() {
        let out = capture_powershell(LOCATION_PS, &[]).unwrap();
        println!("{out} -> {:?}", pick_country(&out));
        assert!(out.contains('|'), "{out}");
    }

    #[test]
    fn wallpaper_labels() {
        for choice in [Wallpaper::Auto, Wallpaper::TrxNow, Wallpaper::Daa] {
            assert_eq!(Wallpaper::from_label(choice.label()), choice);
            assert_eq!(choice.next().next().next(), choice);
        }
        assert_eq!(Wallpaper::from_label("nonsense"), Wallpaper::Auto);
    }

    #[test]
    fn final_check_pc_name() {
        let check = |a: &str, p: &str| pc_name_check(Some(a.into()), Some(p.into())).ok;
        assert!(check("TRX-01", "TRX-01"));
        assert!(!check("TRX-01", "TRX-02"));
        assert!(!check("DESKTOP-AB12", "DESKTOP-AB12"));
        let output = "HKEY_LOCAL_MACHINE\\X\r\n    ComputerName    REG_SZ    TRX-01\r\n";
        assert_eq!(reg_value(output, "ComputerName").as_deref(), Some("TRX-01"));
    }

    #[test]
    fn lock_screen_matches_desktop() {
        // The image has to exist, so use a real file with a company wallpaper's name.
        let folder = env::temp_dir().join(format!("trxnow-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let ours = folder.join(WALLPAPER_CA);
        fs::write(&ours, b"x").unwrap();
        let ours = ours.to_string_lossy().into_owned();
        let other = folder.join(WALLPAPER).to_string_lossy().into_owned();
        let check = |desktop: &str, lock: &str, policy: Option<&str>| {
            lock_screen_check(Some(desktop.into()), Some(lock.into()), policy.map(String::from)).ok
        };
        assert!(check(&ours, &ours, None));
        assert!(check(&ours.to_uppercase(), &ours, None));
        assert!(!check(&other, &ours, None));
        assert!(!check(&ours, &ours, Some(r"C:\policy.jpg")));
        assert!(!check(&other, &other, None), "missing file");
        assert!(!lock_screen_check(Some(ours), None, None).ok);
        fs::remove_dir_all(folder).unwrap();
    }

    /// Read-only: prints the final check for the build PC.
    #[test]
    fn final_check_runs() {
        println!("{}", final_report(&final_check()));
    }

    #[test]
    fn pc_names() {
        assert!(check_pc_name("TRX-AGENT-01").is_ok());
        for bad in ["", "ABCDEFGHIJKLMNOP", "my pc", "a'b", "-a", "a-", "12345"] {
            assert!(check_pc_name(bad).is_err(), "{bad}");
        }
    }

    /// Parses (never runs) the embedded PowerShell.
    #[test]
    fn embedded_powershell_parses() {
        for script in [BOOKMARKS_PS, WALLPAPER_PS, WALLPAPER_TASK_PS, RESUME_SCRIPT, LOCATION_PS, SYNCRO_DEPS_PS, CLASSROOM_PS] {
            let ok = Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", "$e=$null; $t=$null; $null=[System.Management.Automation.Language.Parser]::ParseInput($env:TRX_SCRIPT,[ref]$t,[ref]$e); exit $e.Count"])
                .env("TRX_SCRIPT", script)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{script}");
        }
    }
}
