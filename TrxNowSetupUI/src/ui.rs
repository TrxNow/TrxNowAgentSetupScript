//! Window, menu and prompts. Plain Win32, so it runs on any Windows PC.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::actions::{self, Outcome, Step};

const WIDTH: i32 = 1040;
const HEIGHT: i32 = 640;
const MENU_TOP: i32 = 236;
const ROW: i32 = 30;
const LIST_TOP: i32 = MENU_TOP + 34;
const LIST_ROW: i32 = 18;

const BLACK: COLORREF = rgb(12, 12, 12);
const PANEL: COLORREF = rgb(32, 32, 32);
const HOVER: COLORREF = rgb(60, 60, 60);
const RED: COLORREF = rgb(231, 72, 86);
const BLUE: COLORREF = rgb(80, 145, 255);
const YELLOW: COLORREF = rgb(249, 241, 165);
const WHITE: COLORREF = rgb(220, 220, 220);
const GREY: COLORREF = rgb(110, 110, 110);
const GREEN: COLORREF = rgb(80, 200, 100);

const WM_APP_LOG: u32 = WM_APP + 1;
const WM_APP_DONE: u32 = WM_APP + 2;
const WM_APP_RENAMED: u32 = WM_APP + 3;
const WM_APP_RESUME: u32 = WM_APP + 4;
const WM_APP_RESTART: u32 = WM_APP + 5;
const WM_APP_STEP: u32 = WM_APP + 6;

const ID_FIRST: usize = 101; // menu item N has id ID_FIRST + N - 1
const ID_EDIT: usize = 200;
const ID_RETRY: usize = 130;
const ID_SITE_FIRST: usize = 301;
const ID_SITE_SKIP: usize = 305;
const READY: &str = "Ready. Choose an option (1-12).";
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETLIMITTEXT: u32 = 0x00C5;

const MENU: [&str; 12] = [
    "1.  Full Installation (All Software)",
    "2.  Install Chrome Only",
    "3.  Install ClassroomSpy Pro Only",
    "4.  Create Local Account (CSS)",
    "5.  Install Syncro Only",
    "6.  Copy Salesforce Shortcut Only",
    "7.  Set Wallpaper/Lock Screen Only",
    "8.  Rename PC Only",
    "9.  Install Windows App Only",
    "10. Set Time Zone to EST Only",
    "11. Install Allied Dispatch Only",
    "12. Exit",
];

const LOGO: [(&str, &str); 6] = [
    (r" _______          ", r"_   _                "),
    (r"|__   __|        ", r"| \ | |               "),
    (r"   | |_ ____  __ ", r"|  \| | _____      __ "),
    (r"   | | '__\ \/ / ", r"| . ` |/ _ \ \ /\ / /"),
    (r"   | | |   >  <  ", r"| |\  | (_) \ V  V / "),
    (r"   |_|_|  /_/\_\ ", r"|_| \_|\___/ \_/\_/  "),
];

static LOG_BOX: AtomicIsize = AtomicIsize::new(0);
static STATUS: AtomicIsize = AtomicIsize::new(0);
static FONT: AtomicIsize = AtomicIsize::new(0);
static LOG_BRUSH: AtomicIsize = AtomicIsize::new(0);
static SCALE: AtomicIsize = AtomicIsize::new(1000);
static BUSY: AtomicBool = AtomicBool::new(false);
static SITE: AtomicIsize = AtomicIsize::new(-1); // location for the current full install

#[derive(Clone, Copy, PartialEq)]
enum State {
    Pending,
    Running,
    Pass,
    Fail,
    Skip,
}

thread_local! {
    /// The pass/fail checklist. Only the window thread touches it.
    static CHECKLIST: RefCell<Vec<(Step, State)>> = const { RefCell::new(Vec::new()) };
}

fn site() -> Option<usize> {
    usize::try_from(SITE.load(Ordering::Relaxed)).ok()
}

fn set_site(site: Option<usize>) {
    SITE.store(site.map_or(-1, |s| s as isize), Ordering::Relaxed);
}

/// Adds the step to the checklist (or reuses its line) and returns the line number.
fn list_step(step: Step, state: State) -> usize {
    CHECKLIST.with_borrow_mut(|list| {
        let kind = std::mem::discriminant(&step);
        match list.iter().position(|(s, _)| std::mem::discriminant(s) == kind) {
            Some(row) => {
                list[row] = (step, state);
                row
            }
            None => {
                list.push((step, state));
                list.len() - 1
            }
        }
    })
}

fn clear_list() {
    CHECKLIST.with_borrow_mut(Vec::clear);
}

fn failed_steps() -> Vec<Step> {
    CHECKLIST.with_borrow(|list| {
        list.iter()
            .filter(|(step, state)| *state == State::Fail && *step != Step::Rename)
            .map(|(step, _)| *step)
            .collect()
    })
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Scales a design unit to screen pixels.
fn px(v: i32) -> i32 {
    (v as isize * SCALE.load(Ordering::Relaxed) / 1000) as i32
}

fn font() -> HFONT {
    FONT.load(Ordering::Relaxed) as HFONT
}

unsafe fn make_font(height: i32) -> HFONT {
    CreateFontW(-px(height), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, FIXED_PITCH as u32, wide("Consolas").as_ptr())
}

#[allow(clippy::too_many_arguments)]
unsafe fn child(parent: HWND, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
    let hwnd = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, px(x), px(y), px(w), px(h), parent, id as HMENU, GetModuleHandleW(null()), null());
    SendMessageW(hwnd, WM_SETFONT, font() as WPARAM, 1);
    hwnd
}

unsafe fn register(class: &str, proc: WNDPROC, background: HBRUSH) {
    let name = wide(class);
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: GetModuleHandleW(null()),
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: background,
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
    };
    RegisterClassW(&wc);
}

/// `resume` is set when reopening after a restart, with the chosen location.
pub fn run(resume: Option<Option<usize>>) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        // Follow the display scaling, but shrink if the window would not fit on screen.
        let mut work: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as *mut _, 0);
        let dpi = GetDpiForSystem() as i32 * 1000 / 96;
        let fit_w = (work.right - work.left - 30) * 1000 / WIDTH;
        let fit_h = (work.bottom - work.top - 60) * 1000 / HEIGHT;
        SCALE.store(dpi.min(fit_w).min(fit_h) as isize, Ordering::Relaxed);
        FONT.store(make_font(15) as isize, Ordering::Relaxed);
        LOG_BRUSH.store(CreateSolidBrush(PANEL) as isize, Ordering::Relaxed);

        register("TrxNowSetup", Some(main_proc), CreateSolidBrush(BLACK));
        register("TrxNowPrompt", Some(prompt_proc), (COLOR_BTNFACE + 1) as usize as HBRUSH);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut rect = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
        AdjustWindowRectEx(&mut rect, style, 0, 0);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let suffix = if actions::preview() { " [PREVIEW - no changes made]" } else { "" };
        let title = format!("TrxNow Agent PC Setup v{}{suffix}", crate::VERSION);
        let hwnd = CreateWindowExW(0, wide("TrxNowSetup").as_ptr(), wide(&title).as_ptr(), style,
            work.left + (work.right - work.left - w) / 2, work.top + (work.bottom - work.top - h) / 2, w, h,
            null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(GetDlgItem(hwnd, ID_FIRST as i32));
        if let Some(chosen) = resume {
            set_site(chosen);
            PostMessageW(hwnd, WM_APP_RESUME, 0, 0);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe fn create_controls(hwnd: HWND) {
    for (i, label) in MENU.iter().enumerate() {
        child(hwnd, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, 20, LIST_TOP + i as i32 * ROW, 400, ROW - 3, ID_FIRST + i);
    }
    let status = child(hwnd, "STATIC", READY, 0, 440, MENU_TOP + 8, 580, 20, 0);
    let retry_top = LIST_TOP + 5 * LIST_ROW + 4;
    let retry = child(hwnd, "BUTTON", "Retry Failed Steps", WS_TABSTOP | BS_OWNERDRAW as u32, 440, retry_top, 220, 26, ID_RETRY);
    EnableWindow(retry, 0);
    let log_top = retry_top + 32;
    let log_style = WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
    let log = child(hwnd, "EDIT", "", log_style, 440, log_top, 580, LIST_TOP + MENU.len() as i32 * ROW - 3 - log_top, 0);
    SendMessageW(log, EM_SETLIMITTEXT, 0x100000, 0);
    STATUS.store(status as isize, Ordering::Relaxed);
    LOG_BOX.store(log as isize, Ordering::Relaxed);
}

/// Two columns of five lines above the log.
unsafe fn paint_checklist(dc: HDC) {
    CHECKLIST.with_borrow(|list| {
        if list.is_empty() {
            text(dc, px(440), px(LIST_TOP), GREY, "Step results will be listed here.");
        }
        for (i, (step, state)) in list.iter().enumerate() {
            let x = px(440 + (i as i32 / 5) * 295);
            let y = px(LIST_TOP + (i as i32 % 5) * LIST_ROW);
            let (mark, color) = match state {
                State::Pending => ("[    ]", GREY),
                State::Running => ("[ .. ]", YELLOW),
                State::Pass => ("[PASS]", GREEN),
                State::Skip => ("[SKIP]", BLUE),
                State::Fail => ("[FAIL]", RED),
            };
            let x = text(dc, x, y, color, mark);
            text(dc, x, y, WHITE, &format!(" {}", step.label()));
        }
    });
}

unsafe fn refresh_checklist(hwnd: HWND) {
    let area = RECT { left: px(440), top: px(LIST_TOP), right: px(WIDTH), bottom: px(LIST_TOP + 5 * LIST_ROW) };
    InvalidateRect(hwnd, &area, 1);
}

unsafe fn text(dc: HDC, x: i32, y: i32, color: COLORREF, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    SetTextColor(dc, color);
    TextOutW(dc, x, y, w.as_ptr(), w.len() as i32);
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size);
    x + size.cx
}

unsafe fn text_width(dc: HDC, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size);
    size.cx
}

/// Left edge that centers `s` across the window.
unsafe fn centered(dc: HDC, s: &str) -> i32 {
    (px(WIDTH) - text_width(dc, s)) / 2
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    SetBkMode(dc, TRANSPARENT as _);
    let old = SelectObject(dc, font() as HGDIOBJ);

    // The logo is centered as one block so its columns stay lined up.
    let logo_width = LOGO
        .iter()
        .map(|(red, blue)| text_width(dc, format!("{red}{blue}").trim_end()))
        .max()
        .unwrap_or(0);
    let logo_left = (px(WIDTH) - logo_width) / 2;
    for (i, (red, blue)) in LOGO.iter().enumerate() {
        let y = px(10 + i as i32 * 16);
        let x = text(dc, logo_left, y, RED, red);
        text(dc, x, y, BLUE, blue);
    }
    let rule = "=".repeat(61);
    let rule_left = centered(dc, &rule);
    text(dc, rule_left, px(108), WHITE, &rule);
    let x = text(dc, centered(dc, "TrxNow Agent PC Setup Script"), px(124), RED, "Trx");
    let x = text(dc, x, px(124), BLUE, "Now");
    text(dc, x, px(124), WHITE, " Agent PC Setup Script");
    text(dc, rule_left, px(140), WHITE, &rule);
    let info = [
        format!("Version {}", crate::VERSION),
        format!("Last Updated: {}", crate::LAST_UPDATED),
        format!("Developer: {}", crate::DEVELOPER),
        format!("Email: {}", crate::EMAIL),
    ];
    for (i, line) in info.iter().enumerate() {
        text(dc, centered(dc, line), px(156 + i as i32 * 16), YELLOW, line);
    }
    text(dc, rule_left, px(220), WHITE, &rule);
    text(dc, px(150), px(MENU_TOP + 8), WHITE, "INSTALLATION MENU");

    paint_checklist(dc);

    SelectObject(dc, old);
    EndPaint(hwnd, &ps);
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let pressed = item.itemState & ODS_SELECTED != 0;
    let brush = CreateSolidBrush(if pressed { HOVER } else { PANEL });
    FillRect(item.hDC, &item.rcItem, brush);
    DeleteObject(brush as HGDIOBJ);
    if item.itemState & ODS_FOCUS != 0 {
        let edge = CreateSolidBrush(BLUE);
        FrameRect(item.hDC, &item.rcItem, edge);
        DeleteObject(edge as HGDIOBJ);
    }
    let mut label = [0u16; 80];
    let len = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
    SetBkMode(item.hDC, TRANSPARENT as _);
    SetTextColor(item.hDC, if item.itemState & ODS_DISABLED != 0 { GREY } else { BLUE });
    SelectObject(item.hDC, font() as HGDIOBJ);
    let mut rect = item.rcItem;
    rect.left += px(14);
    DrawTextW(item.hDC, label.as_ptr(), len, &mut rect, DT_SINGLELINE | DT_VCENTER | DT_LEFT);
}

unsafe fn append_log(line: &str) {
    let log = LOG_BOX.load(Ordering::Relaxed) as HWND;
    let end = GetWindowTextLengthW(log);
    SendMessageW(log, EM_SETSEL, end as WPARAM, end as LPARAM);
    let line = wide(&format!("{line}\r\n"));
    SendMessageW(log, EM_REPLACESEL, 0, line.as_ptr() as LPARAM);
}

unsafe fn set_status(s: &str) {
    let status = STATUS.load(Ordering::Relaxed) as HWND;
    SetWindowTextW(status, wide(s).as_ptr());
    InvalidateRect(status, null(), 1);
}

unsafe fn set_busy(hwnd: HWND, busy: bool) {
    BUSY.store(busy, Ordering::Relaxed);
    for i in 0..MENU.len() {
        EnableWindow(GetDlgItem(hwnd, (ID_FIRST + i) as i32), (!busy) as i32);
    }
    let can_retry = !busy && !failed_steps().is_empty();
    EnableWindow(GetDlgItem(hwnd, ID_RETRY as i32), can_retry as i32);
    refresh_checklist(hwnd);
    set_status(if busy { "Working... please wait." } else { READY });
    if !busy {
        SetFocus(GetDlgItem(hwnd, ID_FIRST as i32));
    }
}

unsafe fn ask(hwnd: HWND, message: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(hwnd, wide(message).as_ptr(), wide("TrxNow Agent PC Setup").as_ptr(), flags)
}

/// Runs `job` off the UI thread; it reports back with the message it returns.
unsafe fn spawn(hwnd: HWND, job: impl FnOnce(actions::Log) -> (u32, usize, isize) + Send + 'static) {
    set_busy(hwnd, true);
    let target = hwnd as isize;
    std::thread::spawn(move || {
        let log = move |line: &str| {
            let boxed = Box::into_raw(Box::new(line.to_string()));
            unsafe {
                if PostMessageW(target as HWND, WM_APP_LOG, 0, boxed as LPARAM) == 0 {
                    drop(Box::from_raw(boxed));
                }
            }
        };
        let (msg, w, l) = job(&log);
        unsafe { PostMessageW(target as HWND, msg, w, l) };
    });
}

/// Runs steps in order; a failure does not stop the rest. `full` marks a full installation.
unsafe fn start_steps(hwnd: HWND, steps: Vec<Step>, full: bool) {
    let rows: Vec<(usize, Step)> = steps.into_iter().map(|s| (list_step(s, State::Pending), s)).collect();
    let target = hwnd as isize;
    spawn(hwnd, move |log| {
        let mut failed = 0;
        for (row, step) in rows {
            let report = |state: State| unsafe {
                PostMessageW(target as HWND, WM_APP_STEP, row, state as isize);
            };
            report(State::Running);
            // Only the full installation skips; single options and retries always run.
            match actions::run_step(step, full, log) {
                Outcome::Done => report(State::Pass),
                Outcome::Skipped => report(State::Skip),
                Outcome::Failed => {
                    report(State::Fail);
                    failed += 1;
                }
            }
        }
        if full {
            log("====================================");
            if failed == 0 {
                log("Agent PC Installation complete!");
            } else {
                log(&format!("Agent PC Installation finished with {failed} failed step(s)."));
            }
        }
        (WM_APP_DONE, full as usize, failed)
    });
}

unsafe fn start_full(hwnd: HWND) {
    start_steps(hwnd, actions::full_install_steps(site()), true);
}

unsafe fn start_rename(hwnd: HWND, name: String, full: bool) {
    list_step(Step::Rename, State::Running);
    spawn(hwnd, move |log| (WM_APP_RENAMED, actions::rename_pc(&name, log) as usize, full as isize));
}

/// All the full-install questions, asked before anything runs. Rename comes first.
unsafe fn begin_full(hwnd: HWND) {
    let name = match ask(hwnd, "Would you like to rename this PC?", MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => match prompt_name(hwnd) {
            Some(name) => Some(name),
            None => return,
        },
        IDNO => None,
        _ => return,
    };
    let Some(chosen) = prompt_site(hwnd, true) else { return };
    set_site(chosen);
    clear_list();
    match name {
        Some(name) => start_rename(hwnd, name, true),
        None => start_full(hwnd),
    }
}

unsafe fn choose(hwnd: HWND, number: usize) {
    if BUSY.load(Ordering::Relaxed) {
        return;
    }
    let step = match number {
        1 => {
            begin_full(hwnd);
            return;
        }
        2 => Step::Chrome,
        3 => Step::ClassroomSpy,
        4 => Step::LocalAccount,
        5 => Step::Syncro,
        6 => Step::Salesforce,
        7 => Step::Wallpaper,
        8 => {
            if let Some(name) = prompt_name(hwnd) {
                start_rename(hwnd, name, false);
            }
            return;
        }
        9 => Step::WindowsApp,
        10 => Step::TimeZone,
        11 => match prompt_site(hwnd, false) {
            Some(Some(chosen)) => Step::AlliedDispatch(chosen),
            _ => return,
        },
        _ => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            return;
        }
    };
    start_steps(hwnd, vec![step], false);
}

unsafe fn after_rename(hwnd: HWND, renamed: bool, full: bool) {
    list_step(Step::Rename, if renamed { State::Pass } else { State::Fail });
    set_busy(hwnd, false);
    if !renamed {
        if !full {
            ask(hwnd, "The PC could not be renamed. See the log for details.", MB_OK | MB_ICONERROR);
        } else if ask(hwnd, "The PC could not be renamed (see the log).\n\nContinue the full installation anyway?", MB_YESNO | MB_ICONWARNING) == IDYES {
            start_full(hwnd);
        }
        return;
    }
    let question = if full {
        "PC renamed. A restart is required for the change to take effect.\n\nRestart now? The full installation will resume after you sign back in (leave the USB drive plugged in).\n\nChoose No to keep installing and restart later."
    } else {
        "PC renamed. A restart is required for the change to take effect.\n\nRestart now?"
    };
    if ask(hwnd, question, MB_YESNO | MB_ICONQUESTION) == IDYES {
        let chosen = site();
        spawn(hwnd, move |log| {
            let ready = !full || actions::schedule_resume(chosen, log);
            (WM_APP_RESTART, ready as usize, 0)
        });
    } else if full {
        start_full(hwnd);
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            create_controls(hwnd);
            0
        }
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_DRAWITEM => {
            draw_button(&*(lparam as *const DRAWITEMSTRUCT));
            1
        }
        // A read-only edit box reports itself as "static", so tell the two apart by handle.
        WM_CTLCOLORSTATIC => {
            let dc = wparam as HDC;
            if lparam == LOG_BOX.load(Ordering::Relaxed) {
                SetTextColor(dc, WHITE);
                SetBkColor(dc, PANEL);
                LOG_BRUSH.load(Ordering::Relaxed)
            } else {
                SetTextColor(dc, YELLOW);
                SetBkColor(dc, BLACK);
                SetDCBrushColor(dc, BLACK);
                GetStockObject(DC_BRUSH) as LRESULT
            }
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if (ID_FIRST..ID_FIRST + MENU.len()).contains(&id) {
                choose(hwnd, id - ID_FIRST + 1);
            } else if id == ID_RETRY && !BUSY.load(Ordering::Relaxed) {
                start_steps(hwnd, failed_steps(), false);
            }
            0
        }
        WM_APP_LOG => {
            append_log(&Box::from_raw(lparam as *mut String));
            0
        }
        WM_APP_STEP => {
            let state = match lparam {
                1 => State::Running,
                2 => State::Pass,
                3 => State::Fail,
                4 => State::Skip,
                _ => State::Pending,
            };
            CHECKLIST.with_borrow_mut(|list| {
                if let Some(line) = list.get_mut(wparam) {
                    line.1 = state;
                }
            });
            refresh_checklist(hwnd);
            0
        }
        WM_APP_DONE => {
            set_busy(hwnd, false);
            let failed = lparam;
            if wparam == 1 {
                let head = if failed == 0 {
                    "Agent PC Installation complete!".to_string()
                } else {
                    format!("Installation finished with {failed} failed step(s). Use Retry Failed Steps on the menu.")
                };
                if ask(hwnd, &format!("{head}\n\nReturn to menu? (No closes the program.)"), MB_YESNO | MB_ICONINFORMATION) == IDNO {
                    DestroyWindow(hwnd);
                }
            } else if failed != 0 {
                set_status("Something failed. See the log, then Retry Failed Steps.");
            }
            0
        }
        WM_APP_RENAMED => {
            after_rename(hwnd, wparam != 0, lparam != 0);
            0
        }
        WM_APP_RESTART => {
            // wparam 0 means the resume task could not be created.
            let go = wparam != 0
                || ask(hwnd, "Could not set up automatic resume.\n\nRestart anyway? You would need to run the full installation again.\nNo continues installing now.", MB_YESNO | MB_ICONWARNING) == IDYES;
            if go {
                spawn(hwnd, |log| (WM_APP_DONE, 0, (!actions::restart_pc(log)) as isize));
            } else {
                start_full(hwnd);
            }
            0
        }
        WM_APP_RESUME => {
            append_log("Resuming the full installation after restart...");
            list_step(Step::Rename, State::Pass);
            start_full(hwnd);
            0
        }
        WM_CLOSE => {
            if !BUSY.load(Ordering::Relaxed)
                || ask(hwnd, "A step is still running. Close anyway?", MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
            {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---- "Enter the new PC name" box ----------------------------------------

static PROMPT_RESULT: AtomicIsize = AtomicIsize::new(0); // 0 while open, else IDOK / IDCANCEL

unsafe extern "system" fn prompt_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let is_site = (ID_SITE_FIRST as i32..=ID_SITE_SKIP as i32).contains(&id);
            if id == IDOK || id == IDCANCEL || is_site {
                PROMPT_RESULT.store(id as isize, Ordering::Relaxed);
            }
            0
        }
        WM_CLOSE => {
            PROMPT_RESULT.store(IDCANCEL as isize, Ordering::Relaxed);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Creates an empty pop-up centered on the main window.
unsafe fn open_dialog(owner: HWND, title: &str, width: i32, height: i32) -> HWND {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let mut rect = RECT { left: 0, top: 0, right: px(width), bottom: px(height) };
    AdjustWindowRectEx(&mut rect, style, 0, 0);
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let mut parent: RECT = std::mem::zeroed();
    GetWindowRect(owner, &mut parent);
    CreateWindowExW(WS_EX_DLGMODALFRAME, wide("TrxNowPrompt").as_ptr(), wide(title).as_ptr(), style,
        (parent.left + parent.right - w) / 2, (parent.top + parent.bottom - h) / 2, w, h,
        owner, null_mut(), GetModuleHandleW(null()), null())
}

/// Waits for a button in the pop-up and returns its id.
unsafe fn wait_for_button(dialog: HWND) -> i32 {
    PROMPT_RESULT.store(0, Ordering::Relaxed);
    let mut msg: MSG = std::mem::zeroed();
    while PROMPT_RESULT.load(Ordering::Relaxed) == 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if IsDialogMessageW(dialog, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    match PROMPT_RESULT.load(Ordering::Relaxed) as i32 {
        0 => IDCANCEL,
        id => id,
    }
}

unsafe fn close_dialog(owner: HWND, dialog: HWND) {
    EnableWindow(owner, 1);
    DestroyWindow(dialog);
}

/// None if cancelled, Some(None) if skipped, otherwise the chosen location.
unsafe fn prompt_site(owner: HWND, can_skip: bool) -> Option<Option<usize>> {
    let height = if can_skip { 240 } else { 204 };
    let dialog = open_dialog(owner, "Allied Dispatch", 300, height);
    child(dialog, "STATIC", "Which location is this PC for?", 0, 16, 14, 270, 20, 0);
    let mut y = 42;
    let mut first = null_mut();
    for (i, name) in actions::SITES.iter().enumerate() {
        let button = child(dialog, "BUTTON", name, WS_TABSTOP, 16, y, 268, 28, ID_SITE_FIRST + i);
        if i == 0 {
            first = button;
        }
        y += 32;
    }
    if can_skip {
        child(dialog, "BUTTON", "Skip Allied Dispatch", WS_TABSTOP, 16, y + 4, 268, 28, ID_SITE_SKIP);
        y += 36;
    }
    child(dialog, "BUTTON", "Cancel", WS_TABSTOP, 194, y + 4, 90, 28, IDCANCEL as usize);

    EnableWindow(owner, 0);
    ShowWindow(dialog, SW_SHOW);
    SetFocus(first);
    let id = wait_for_button(dialog) as usize;
    close_dialog(owner, dialog);
    match id {
        ID_SITE_SKIP => Some(None),
        id if (ID_SITE_FIRST..ID_SITE_SKIP).contains(&id) => Some(Some(id - ID_SITE_FIRST)),
        _ => None,
    }
}

/// Returns a valid computer name, or None if cancelled.
unsafe fn prompt_name(owner: HWND) -> Option<String> {
    let dialog = open_dialog(owner, "Rename PC", 380, 130);
    child(dialog, "STATIC", "Enter the new PC name (max 15):", 0, 16, 14, 350, 20, 0);
    let edit = child(dialog, "EDIT", "", WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32, 16, 42, 348, 26, ID_EDIT);
    child(dialog, "BUTTON", "OK", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 176, 84, 90, 30, IDOK as usize);
    child(dialog, "BUTTON", "Cancel", WS_TABSTOP, 274, 84, 90, 30, IDCANCEL as usize);

    EnableWindow(owner, 0);
    ShowWindow(dialog, SW_SHOW);
    SetFocus(edit);

    let result = loop {
        if wait_for_button(dialog) != IDOK {
            break None;
        }
        let mut buf = [0u16; 64];
        let len = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        let name = String::from_utf16_lossy(&buf[..len as usize]).trim().to_string();
        match actions::check_pc_name(&name) {
            Ok(()) => break Some(name),
            Err(why) => {
                ask(dialog, why, MB_OK | MB_ICONWARNING);
                SetFocus(edit);
            }
        }
    };

    close_dialog(owner, dialog);
    result
}
