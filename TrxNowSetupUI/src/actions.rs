//! The setup steps, ported from ...RunToSetupNewAgentPCLegacy.bat.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PAYLOAD_FOLDER: &str = "Agent PC Setup Files";
const WALLPAPER: &str = "TrxNow Background.jpg";
const SHORTCUT: &str = "Login - Salesforce.url";
const RESUME_TASK: &str = "TrxNowSetupResume";
const BOOKMARKS_PS: &str = include_str!("bookmarks.ps1");
const WALLPAPER_PS: &str = include_str!("set-wallpaper.ps1");
const WALLPAPER_TASK_PS: &str = include_str!("wallpaper-task.ps1");

/// `--preview`: log what would happen without changing anything on the PC.
pub static PREVIEW: AtomicBool = AtomicBool::new(false);

pub fn preview() -> bool {
    PREVIEW.load(Ordering::Relaxed)
}

pub type Log<'a> = &'a dyn Fn(&str);

/// Allied Dispatch has one installer per location.
pub const SITES: [&str; 4] = ["Borla", "Kress", "London", "Sneedville"];

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    /// Only listed in the checklist; renaming needs a name, so it runs through `rename_pc`.
    Rename,
    AlliedDispatch(usize),
    Chrome,
    ClassroomSpy,
    LocalAccount,
    Syncro,
    Salesforce,
    Wallpaper,
    WindowsApp,
    TimeZone,
}

impl Step {
    pub fn label(self) -> String {
        match self {
            Step::Rename => "Rename PC".into(),
            Step::AlliedDispatch(site) => format!("Dispatch ({})", SITES[site]),
            Step::Chrome => "Chrome + bookmarks".into(),
            Step::ClassroomSpy => "ClassroomSpy Pro".into(),
            Step::LocalAccount => "CSS account".into(),
            Step::Syncro => "Syncro".into(),
            Step::Salesforce => "Salesforce shortcut".into(),
            Step::Wallpaper => "Wallpaper/lock".into(),
            Step::WindowsApp => "Windows App".into(),
            Step::TimeZone => "Time zone (EST)".into(),
        }
    }
}

/// Same order as the batch script, with Allied Dispatch after Syncro.
pub fn full_install_steps(site: Option<usize>) -> Vec<Step> {
    let mut steps = vec![Step::Chrome, Step::ClassroomSpy, Step::Salesforce, Step::Syncro];
    steps.extend(site.map(Step::AlliedDispatch));
    steps.extend([Step::LocalAccount, Step::Wallpaper, Step::TimeZone]);
    steps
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
    Ok(())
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

fn wallpaper(log: Log) -> Result<(), String> {
    log("Setting wallpaper and lock screen...");
    let source = payload(WALLPAPER)?;
    // Copy to the PC first so the lock screen still works after the USB is removed.
    let folder = PathBuf::from(env::var_os("ProgramData").ok_or("ProgramData is not set")?).join("TrxNow");
    let local = folder.join(WALLPAPER);
    if !preview() {
        fs::create_dir_all(&folder)
            .and_then(|_| fs::copy(&source, &local))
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

fn allied_dispatch(site: usize, log: Log) -> Result<(), String> {
    let name = SITES[site];
    log(&format!("Installing Allied Dispatch ({name})..."));
    let path = payload(&format!("setup_Allied_Dispatch_({name}).msi"))?;
    if preview() {
        log(&format!("[preview] would install {}", path.display()));
        return Ok(());
    }
    let status = Command::new("msiexec.exe")
        .arg("/i")
        .arg(&path)
        .status()
        .map_err(|e| format!("Could not start the installer: {e}"))?;
    match status.code() {
        Some(0) => log("Allied Dispatch installation complete."),
        Some(3010) => log("Allied Dispatch installed. A restart is required to finish."),
        _ => return Err(format!("Allied Dispatch installer ended with {status}")),
    }
    Ok(())
}

fn windows_app(log: Log) -> Result<(), String> {
    log("Installing Windows App...");
    run_installer("Windows_App_Installer.exe", log)?;
    log("Windows App installation complete.");
    Ok(())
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
        Step::ClassroomSpy => (uninstall("Classroom Spy Pro"), "ClassroomSpy Pro"),
        Step::Syncro => (service("Syncro"), "Syncro"),
        // All four location installers are the same Windows product (AteraAgent).
        Step::AlliedDispatch(_) => (
            uninstall("{E83F4131-EFD5-434E-95A9-685EE72D01AB}") || service("AteraAgent"),
            "The Allied Dispatch agent (AteraAgent; its location is not checked)",
        ),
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
        (_, Some(name)) => {
            log(&format!("{name} is already installed. Skipping."));
            Ok(Outcome::Skipped)
        }
        (_, None) => match step {
            Step::Rename => Err("Use option 8 to rename the PC.".into()),
            Step::AlliedDispatch(site) => allied_dispatch(site, log),
            Step::Chrome => chrome(log),
            Step::ClassroomSpy => classroom_spy(log),
            Step::LocalAccount => local_account(log),
            Step::Syncro => syncro(log),
            Step::Salesforce => salesforce(log),
            Step::Wallpaper => wallpaper(log),
            Step::WindowsApp => windows_app(log),
            Step::TimeZone => time_zone(log),
        }
        .map(|_| Outcome::Done),
    };
    result.unwrap_or_else(|e| {
        log(&format!("ERROR: {e}"));
        Outcome::Failed
    })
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

pub fn schedule_resume(site: Option<usize>, log: Log) -> bool {
    let mut args = String::from("--resume-full");
    if let Some(site) = site {
        args.push_str(&format!(" --site={site}"));
    }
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
    log("Restarting in 5 seconds...");
    match run_hidden("shutdown.exe", &["/r", "/t", "5"], &[], log) {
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
        for step in [Step::Chrome, Step::ClassroomSpy, Step::Syncro, Step::AlliedDispatch(0)] {
            println!("{}: {:?}", step.label(), already_installed(step));
        }
        assert!(!registry_has(r"HKLM\SOFTWARE\TrxNowNoSuchKey"));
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
        for script in [BOOKMARKS_PS, WALLPAPER_PS, WALLPAPER_TASK_PS, RESUME_SCRIPT] {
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
