//! Adds a password to the signed-in account, only if it has none.

use std::env;
use std::ptr::{null, null_mut};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::NetManagement::{
    NetApiBufferFree, NetUserChangePassword, NetUserGetInfo, USER_INFO_24,
};
use windows_sys::Win32::Security::{LogonUserW, LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT};
use windows_sys::Win32::System::RemoteDesktop::{
    WTSDomainName, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName, WTS_CURRENT_SERVER_HANDLE,
    WTS_CURRENT_SESSION, WTS_INFO_CLASS,
};

use crate::actions::{preview, Log, Outcome};

/// The password typed by the technician, until the step uses it. Never logged or written to disk.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

pub fn set_pending(password: Option<String>) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = password;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[derive(Debug, PartialEq)]
pub enum Status {
    NoPassword,
    HasPassword,
    /// Not a plain local account, so its password is managed elsewhere.
    Managed(&'static str),
}

fn session_text(class: WTS_INFO_CLASS) -> Option<String> {
    let mut text: *mut u16 = null_mut();
    let mut bytes = 0;
    unsafe {
        if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, class, &mut text, &mut bytes) == 0 {
            return None;
        }
        let len = (0..bytes as usize / 2).take_while(|i| *text.add(*i) != 0).count();
        let value = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        WTSFreeMemory(text as _);
        (!value.is_empty()).then_some(value)
    }
}

/// (computer or domain, user) signed in to this desktop. This is not always the user this program
/// runs as: a standard user can start it with someone else's administrator password.
fn signed_in_user() -> Result<(String, String), String> {
    match (session_text(WTSDomainName), session_text(WTSUserName)) {
        (Some(domain), Some(user)) => Ok((domain, user)),
        _ => Err("Could not tell which account is signed in.".into()),
    }
}

fn is_microsoft_account(user: &str) -> bool {
    let mut info: *mut u8 = null_mut();
    unsafe {
        if NetUserGetInfo(null(), wide(user).as_ptr(), 24, &mut info) != 0 || info.is_null() {
            return false;
        }
        let linked = (*(info as *const USER_INFO_24)).usri24_internet_identity != 0;
        NetApiBufferFree(info as _);
        linked
    }
}

/// What signing in with an empty password says about the account. 0 means it worked.
fn read_logon(error: u32) -> Result<Status, String> {
    match error {
        // The empty password was right; the other codes only refuse this kind of sign-in.
        0 | ERROR_ACCOUNT_RESTRICTION | ERROR_LOGON_TYPE_NOT_GRANTED | ERROR_PASSWORD_EXPIRED
        | ERROR_PASSWORD_MUST_CHANGE => Ok(Status::NoPassword),
        ERROR_LOGON_FAILURE => Ok(Status::HasPassword),
        code => Err(format!("Could not check whether the account has a password (Windows error {code}).")),
    }
}

fn status_of(domain: &str, user: &str) -> Result<Status, String> {
    let computer = env::var("COMPUTERNAME").unwrap_or_default();
    if !domain.eq_ignore_ascii_case(&computer) {
        return Ok(Status::Managed("a work or domain account"));
    }
    if is_microsoft_account(user) {
        return Ok(Status::Managed("a Microsoft account"));
    }
    let mut token: HANDLE = null_mut();
    let error = unsafe {
        let ok = LogonUserW(wide(user).as_ptr(), wide(".").as_ptr(), wide("").as_ptr(), LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, &mut token);
        if ok != 0 {
            CloseHandle(token);
            0
        } else {
            GetLastError()
        }
    };
    read_logon(error)
}

/// The signed-in account's name and whether it has a password. Changes nothing.
pub fn status() -> Result<(String, Status), String> {
    let (domain, user) = signed_in_user()?;
    let status = status_of(&domain, &user)?;
    Ok((user, status))
}

/// Windows itself checks that the current password is empty, so an existing one is never replaced.
fn add_password(user: &str, password: &str) -> Result<(), String> {
    let computer = env::var("COMPUTERNAME").map_err(|_| "COMPUTERNAME is not set")?;
    let code = unsafe {
        NetUserChangePassword(wide(&computer).as_ptr(), wide(user).as_ptr(), wide("").as_ptr(), wide(password).as_ptr())
    };
    match code {
        0 => Ok(()),
        ERROR_INVALID_PASSWORD => Err(format!("{user} already has a password. Left unchanged.")),
        ERROR_ACCESS_DENIED => Err(format!("Windows does not allow {user} to change its password.")),
        2245 => Err("The password does not meet this PC's password rules (length, complexity or history).".into()),
        code => Err(format!("The password was not added (Windows error {code}).")),
    }
}

pub fn check_password(password: &str, again: &str) -> Result<(), &'static str> {
    if password.is_empty() {
        Err("Enter a password.")
    } else if password != again {
        Err("The two passwords do not match.")
    } else {
        Ok(())
    }
}

/// The setup step. Uses the password given to `set_pending`.
pub fn run(log: Log) -> Result<Outcome, String> {
    let password = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
    log("Checking the signed-in account for a password...");
    let (user, status) = status()?;
    match status {
        Status::HasPassword => {
            log(&format!("{user} already has a password. Left unchanged."));
            return Ok(Outcome::Skipped);
        }
        Status::Managed(kind) => {
            log(&format!("{user} is {kind}. Its password is not set here."));
            return Ok(Outcome::Skipped);
        }
        Status::NoPassword => {}
    }
    if preview() {
        log(&format!("[preview] would add a password to {user}"));
        return Ok(Outcome::Done);
    }
    let password = password.ok_or("No password was entered. Use Retry Failed Steps to enter one.")?;
    add_password(&user, &password)?;
    log(&format!("Password added to {user}. It is needed at the next sign-in."));
    Ok(Outcome::Done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords() {
        assert!(check_password("Abc 123!", "Abc 123!").is_ok());
        assert!(check_password("", "").is_err());
        assert!(check_password("abc", "Abc").is_err());
    }

    #[test]
    fn logon_answers() {
        assert_eq!(read_logon(0), Ok(Status::NoPassword));
        assert_eq!(read_logon(ERROR_ACCOUNT_RESTRICTION), Ok(Status::NoPassword));
        assert_eq!(read_logon(ERROR_LOGON_FAILURE), Ok(Status::HasPassword));
        assert!(read_logon(ERROR_ACCOUNT_LOCKED_OUT).is_err());
    }

    /// Runs only on GitHub's throwaway PCs, because it creates a local account.
    #[test]
    fn adds_a_password_only_once() {
        if env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let net = |args: &[&str]| std::process::Command::new("net.exe").args(args).status().unwrap().success();
        let user = "TrxPwTest";
        let computer = env::var("COMPUTERNAME").unwrap();
        // A new account gets no password, which the runner's password rules may refuse.
        assert!(net(&["accounts", "/minpwlen:0", "/minpwage:0"]));
        assert!(net(&["user", user, "/add", "/passwordreq:no"]));
        let before = status_of(&computer, user);
        let first = add_password(user, "Trx-Test-4821!");
        let after = status_of(&computer, user);
        let second = add_password(user, "Other-Test-4821!");
        net(&["user", user, "/delete"]);
        assert_eq!(before, Ok(Status::NoPassword));
        assert_eq!(first, Ok(()));
        assert_eq!(after, Ok(Status::HasPassword));
        assert!(second.is_err());
    }
}
