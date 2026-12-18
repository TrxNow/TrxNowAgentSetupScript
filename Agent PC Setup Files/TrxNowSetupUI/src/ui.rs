//! Window, menu and prompts. Plain Win32, so it runs on any Windows PC.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::account;
use crate::actions::{self, Outcome, Step, Wallpaper};

const WIDTH: i32 = 1040;
const HEIGHT: i32 = 640;
const MENU_TOP: i32 = 236;
const ROW: i32 = 23;
const LIST_TOP: i32 = MENU_TOP + 34;
const LIST_ROW: i32 = 18;
const LIST_ROWS: i32 = 6; // checklist lines per column

const BLACK: COLORREF = rgb(12, 12, 12);
const PANEL: COLORREF = rgb(32, 32, 32);
const HOVER: COLORREF = rgb(60, 60, 60);
const RED: COLORREF = rgb(231, 72, 86);
const BLUE: COLORREF = rgb(80, 145, 255);
const YELLOW: COLORREF = rgb(249, 241, 165);
const WHITE: COLORREF = rgb(220, 220, 220);
const GREY: COLORREF = rgb(110, 110, 110);
const GREEN: COLORREF = rgb(80, 200, 100);
const DIM: COLORREF = rgb(140, 140, 140);
const EDGE: COLORREF = rgb(58, 58, 58);

// The road along the bottom of the window, where the tow truck drives while a step runs.
const STRIP_TOP: i32 = 576;
const ROAD_TOP: i32 = 50; // from the top of the strip
const ID_TIMER: usize = 1;

const WM_APP_LOG: u32 = WM_APP + 1;
const WM_APP_DONE: u32 = WM_APP + 2;
const WM_APP_RENAMED: u32 = WM_APP + 3;
const WM_APP_RESUME: u32 = WM_APP + 4;
const WM_APP_RESTART: u32 = WM_APP + 5;
const WM_APP_STEP: u32 = WM_APP + 6;
const WM_APP_UPDATE_CHECKED: u32 = WM_APP + 7;
const WM_APP_UPDATED: u32 = WM_APP + 8;
const WM_APP_CHECKED: u32 = WM_APP + 9;

const ID_FIRST: usize = 101; // menu item N has id ID_FIRST + N - 1
const ID_EDIT: usize = 200;
const ID_EDIT_AGAIN: usize = 201;
const SS_NOPREFIX: u32 = 0x80; // show "&" in an account name as it is
const ID_RETRY: usize = 130;
const ID_UPDATE: usize = 131;
const ID_TOGGLE: usize = 140; // "Tick All" / "Untick All"
const ID_WALLPAPER: usize = 141; // which wallpaper: Auto / TrxNow / DAA
const ID_CHECK: usize = 142; // "Final Check"
const ID_TICK: usize = 401; // tick box of menu item N has id ID_TICK + N - 1
const READY: &str = "Ready. Choose an option (1-13).";
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETLIMITTEXT: u32 = 0x00C5;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Runs every ticked item below.
    Full,
    /// Asks for a name; runs through `rename_pc`.
    Rename,
    Run(Step),
    Exit,
}

/// In the order the full installation runs them. Every item between Full and Exit has a tick box.
const MENU: [(&str, Kind); 13] = [
    ("1.  Full Installation (Ticked Items)", Kind::Full),
    ("2.  Rename PC Only", Kind::Rename),
    ("3.  Install Chrome Only", Kind::Run(Step::Chrome)),
    ("4.  Install ClassroomSpy Pro Only", Kind::Run(Step::ClassroomSpy)),
    ("5.  Copy Salesforce Shortcut Only", Kind::Run(Step::Salesforce)),
    ("6.  Install Syncro Only", Kind::Run(Step::Syncro)),
    ("7.  Create Local Account (CSS)", Kind::Run(Step::LocalAccount)),
    ("8.  Set Wallpaper/Lock Screen", Kind::Run(Step::Wallpaper)),
    ("9.  Set Time Zone to EST Only", Kind::Run(Step::TimeZone)),
    ("10. USB Unlock Tray Icon (if USB Blocked)", Kind::Run(Step::UsbTray)),
    ("11. Add Password to This Account (if None)", Kind::Run(Step::Password)),
    ("12. Reset Canon UFRII Printers/Drivers", Kind::Run(Step::CanonPrinter)),
    ("13. Exit", Kind::Exit),
];
/// The password item starts unticked, so a full installation only asks for one when wanted.
const DEFAULT_TICKS: u32 = !(1 << 10);

fn has_tick(kind: Kind) -> bool {
    // The Canon reset wipes things, so it is never part of the full installation.
    !matches!(kind, Kind::Full | Kind::Exit | Kind::Run(Step::CanonPrinter))
}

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
static MAIN: AtomicIsize = AtomicIsize::new(0); // the main window
static OFFX: AtomicIsize = AtomicIsize::new(0); // where the (scaled) content starts inside the window
static OFFY: AtomicIsize = AtomicIsize::new(0);
static FRAME: AtomicIsize = AtomicIsize::new(0); // animation frame, counts up while busy
static TICKS: AtomicU32 = AtomicU32::new(DEFAULT_TICKS); // bit N set = menu item N is ticked for the full install

enum UpdateState {
    Checking,
    Latest,
    Available(actions::Release),
    Failed,
}

static UPDATE: Mutex<UpdateState> = Mutex::new(UpdateState::Checking);
/// The latest final check, written by the worker thread and shown by the window.
static REPORT: Mutex<String> = Mutex::new(String::new());

fn set_update(state: UpdateState) {
    *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = state;
}

/// The button text, whether it can be clicked, and whether an update is waiting.
fn update_view() -> (String, bool, bool) {
    match &*UPDATE.lock().unwrap_or_else(|e| e.into_inner()) {
        UpdateState::Checking => ("Checking for updates...".into(), false, false),
        UpdateState::Latest => ("Up to date - click to recheck".into(), true, false),
        UpdateState::Available(release) => (format!("Update v{} available - Install", release.version), true, true),
        UpdateState::Failed => ("Update check failed - retry".into(), true, false),
    }
}

unsafe fn refresh_update(hwnd: HWND) {
    let (label, clickable, _) = update_view();
    let button = GetDlgItem(hwnd, ID_UPDATE as i32);
    SetWindowTextW(button, wide(&label).as_ptr());
    EnableWindow(button, (clickable && !BUSY.load(Ordering::Relaxed)) as i32);
    InvalidateRect(button, null(), 1);
}

/// Looks for a newer release in the background; the answer arrives as WM_APP_UPDATE_CHECKED.
unsafe fn start_update_check(hwnd: HWND) {
    set_update(UpdateState::Checking);
    refresh_update(hwnd);
    let target = hwnd as isize;
    std::thread::spawn(move || {
        let boxed = Box::into_raw(Box::new(actions::check_update()));
        unsafe {
            if PostMessageW(target as HWND, WM_APP_UPDATE_CHECKED, 0, boxed as LPARAM) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

unsafe fn install_update(hwnd: HWND) {
    let release = match &*UPDATE.lock().unwrap_or_else(|e| e.into_inner()) {
        UpdateState::Available(release) => release.clone(),
        _ => return,
    };
    let question = format!(
        "Update to version {}?\n\nThe program restarts afterwards. Only the program is updated, not the installers on the drive.",
        release.version
    );
    if ask(hwnd, &question, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    spawn(hwnd, move |log| match actions::install_update(&release, log) {
        Ok(true) => (WM_APP_UPDATED, 1, 0),
        Ok(false) => (WM_APP_UPDATED, 0, 0),
        Err(e) => {
            log(&format!("ERROR: {e}"));
            (WM_APP_UPDATED, 0, 1)
        }
    });
}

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
    /// Every control of the main window as (handle, x, y, width, height) in design units, for resizing.
    static LAYOUT: RefCell<Vec<(isize, i32, i32, i32, i32)>> = const { RefCell::new(Vec::new()) };
}

const MAIN_STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME | WS_CLIPCHILDREN;
/// The smallest the window can be made, as a share (in thousandths) of the design size.
const MIN_SCALE: i32 = 560;

fn ox() -> i32 {
    OFFX.load(Ordering::Relaxed) as i32
}

fn oy() -> i32 {
    OFFY.load(Ordering::Relaxed) as i32
}

fn ticked(index: usize) -> bool {
    TICKS.load(Ordering::Relaxed) >> index & 1 == 1
}

fn all_ticked() -> bool {
    MENU.iter().enumerate().all(|(i, (_, kind))| !has_tick(*kind) || ticked(i))
}

fn toggle_label() -> &'static str {
    if all_ticked() {
        "Untick All"
    } else {
        "Tick All"
    }
}

fn kind_ticked(kind: Kind) -> bool {
    MENU.iter().enumerate().any(|(i, (_, k))| *k == kind && ticked(i))
}

/// The ticked steps in menu order. Rename is asked for separately, before anything runs.
fn full_steps() -> Vec<Step> {
    MENU.iter()
        .enumerate()
        .filter(|(i, _)| ticked(*i))
        .filter_map(|(_, (_, kind))| match kind {
            Kind::Run(step) => Some(*step),
            _ => None,
        })
        .collect()
}

/// Redraws every tick box and the Tick All button after the ticks changed.
unsafe fn refresh_ticks(hwnd: HWND) {
    let toggle = GetDlgItem(hwnd, ID_TOGGLE as i32);
    SetWindowTextW(toggle, wide(toggle_label()).as_ptr());
    InvalidateRect(toggle, null(), 1);
    for i in 0..MENU.len() {
        InvalidateRect(GetDlgItem(hwnd, (ID_TICK + i) as i32), null(), 1);
        InvalidateRect(GetDlgItem(hwnd, (ID_FIRST + i) as i32), null(), 1);
    }
}

unsafe fn toggle_tick(hwnd: HWND, index: usize) {
    TICKS.fetch_xor(1 << index, Ordering::Relaxed);
    refresh_ticks(hwnd);
}

/// Unticks everything if all items are ticked, otherwise ticks everything.
unsafe fn toggle_all(hwnd: HWND) {
    let want = !all_ticked();
    let mut mask = TICKS.load(Ordering::Relaxed);
    for (i, (_, kind)) in MENU.iter().enumerate() {
        if has_tick(*kind) {
            mask = if want { mask | 1 << i } else { mask & !(1 << i) };
        }
    }
    TICKS.store(mask, Ordering::Relaxed);
    refresh_ticks(hwnd);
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
    if parent as isize == MAIN.load(Ordering::Relaxed) {
        LAYOUT.with_borrow_mut(|layout| layout.push((hwnd as isize, x, y, w, h)));
    }
    hwnd
}

/// Fits the content to the window: scales it to the largest size that fits, centered, and
/// moves every control to match.
unsafe fn relayout(hwnd: HWND) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
    if cw <= 0 || ch <= 0 {
        return;
    }
    let scale = (cw as isize * 1000 / WIDTH as isize).min(ch as isize * 1000 / HEIGHT as isize).max(300);
    SCALE.store(scale, Ordering::Relaxed);
    OFFX.store(((cw - px(WIDTH)) / 2).max(0) as isize, Ordering::Relaxed);
    OFFY.store(((ch - px(HEIGHT)) / 2).max(0) as isize, Ordering::Relaxed);
    let old = font();
    FONT.store(make_font(15) as isize, Ordering::Relaxed);
    LAYOUT.with_borrow(|layout| {
        for &(handle, x, y, w, h) in layout {
            MoveWindow(handle as HWND, ox() + px(x), oy() + px(y), px(w), px(h), 1);
            SendMessageW(handle as HWND, WM_SETFONT, font() as WPARAM, 1);
        }
    });
    DeleteObject(old as HGDIOBJ);
    InvalidateRect(hwnd, null(), 1);
}

unsafe fn register(class: &str, proc: WNDPROC, background: HBRUSH) {
    let name = wide(class);
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: GetModuleHandleW(null()),
        hIcon: LoadIconW(GetModuleHandleW(null()), 1 as *const u16), // the icon build.rs embeds
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: background,
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
    };
    RegisterClassW(&wc);
}

/// `resume` is set when reopening after a restart, with the ticked items.
pub fn run(resume: Option<u32>) {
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

        let style = MAIN_STYLE;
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
        start_update_check(hwnd);
        SetFocus(GetDlgItem(hwnd, ID_FIRST as i32));
        if let Some(ticks) = resume {
            TICKS.store(ticks, Ordering::Relaxed);
            refresh_ticks(hwnd);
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
    for (i, (label, kind)) in MENU.iter().enumerate() {
        let y = LIST_TOP + i as i32 * ROW;
        if has_tick(*kind) {
            child(hwnd, "BUTTON", "", WS_TABSTOP | BS_OWNERDRAW as u32, 20, y, 26, ROW - 3, ID_TICK + i);
            // The wallpaper item shares its row with the choice of wallpaper.
            let wallpaper = *kind == Kind::Run(Step::Wallpaper);
            let width = if wallpaper { 276 } else { 372 };
            child(hwnd, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, 48, y, width, ROW - 3, ID_FIRST + i);
            if wallpaper {
                let choice = Wallpaper::current().label();
                child(hwnd, "BUTTON", choice, WS_TABSTOP | BS_OWNERDRAW as u32, 326, y, 94, ROW - 3, ID_WALLPAPER);
            }
        } else {
            child(hwnd, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, 20, y, 400, ROW - 3, ID_FIRST + i);
        }
    }
    child(hwnd, "BUTTON", "Final Check", WS_TABSTOP | BS_OWNERDRAW as u32, 190, MENU_TOP + 4, 122, 24, ID_CHECK);
    child(hwnd, "BUTTON", toggle_label(), WS_TABSTOP | BS_OWNERDRAW as u32, 318, MENU_TOP + 4, 102, 24, ID_TOGGLE);
    let status = child(hwnd, "STATIC", READY, 0, 440, MENU_TOP + 8, 580, 20, 0);
    let retry_top = LIST_TOP + LIST_ROWS * LIST_ROW + 4;
    let retry = child(hwnd, "BUTTON", "Retry Failed Steps", WS_TABSTOP | BS_OWNERDRAW as u32, 440, retry_top, 220, 26, ID_RETRY);
    EnableWindow(retry, 0);
    child(hwnd, "BUTTON", &update_view().0, WS_TABSTOP | BS_OWNERDRAW as u32, 670, retry_top, 350, 26, ID_UPDATE);
    let log_top = retry_top + 32;
    let log_style = WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
    let log = child(hwnd, "EDIT", "", log_style, 440, log_top, 580, LIST_TOP + MENU.len() as i32 * ROW - 3 - log_top, 0);
    SendMessageW(log, EM_SETLIMITTEXT, 0x100000, 0);
    STATUS.store(status as isize, Ordering::Relaxed);
    LOG_BOX.store(log as isize, Ordering::Relaxed);
}

/// Two columns of LIST_ROWS lines above the log.
unsafe fn paint_checklist(dc: HDC) {
    CHECKLIST.with_borrow(|list| {
        if list.is_empty() {
            text(dc, px(440), px(LIST_TOP), GREY, "Step results will be listed here.");
        }
        for (i, (step, state)) in list.iter().enumerate() {
            let x = px(440 + (i as i32 / LIST_ROWS) * 295);
            let y = px(LIST_TOP + (i as i32 % LIST_ROWS) * LIST_ROW);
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
    let area = RECT { left: ox() + px(440), top: oy() + px(LIST_TOP), right: ox() + px(WIDTH), bottom: oy() + px(LIST_TOP + LIST_ROWS * LIST_ROW) };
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
    SetViewportOrgEx(dc, ox(), oy(), null_mut()); // the content is centered in the window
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
    let rule_width = text_width(dc, &rule);
    bar(dc, rule_left, px(116), rule_width);
    let x = text(dc, centered(dc, "TrxNow Agent PC Setup Script"), px(124), RED, "Trx");
    let x = text(dc, x, px(124), BLUE, "Now");
    text(dc, x, px(124), WHITE, " Agent PC Setup Script");
    bar(dc, rule_left, px(148), rule_width);
    let info = [
        format!("Version {}", crate::VERSION),
        format!("Last Updated: {}", crate::LAST_UPDATED),
        format!("Developer: {}", crate::DEVELOPER),
        format!("Email: {}", crate::EMAIL),
    ];
    for (i, line) in info.iter().enumerate() {
        text(dc, centered(dc, line), px(156 + i as i32 * 16), YELLOW, line);
    }
    bar(dc, rule_left, px(228), rule_width);
    text(dc, px(20), px(MENU_TOP + 8), WHITE, "INSTALLATION MENU");
    bar(dc, px(20), px(MENU_TOP + 28), px(400));

    paint_checklist(dc);
    SetViewportOrgEx(dc, 0, 0, null_mut());
    paint_strip(hwnd, dc);

    SelectObject(dc, old);
    EndPaint(hwnd, &ps);
}

/// A thin line, red on the left half and blue on the right like the logo.
unsafe fn bar(dc: HDC, left: i32, top: i32, width: i32) {
    let height = px(2);
    fill(dc, &RECT { left, top, right: left + width / 2, bottom: top + height }, RED);
    fill(dc, &RECT { left: left + width / 2, top, right: left + width, bottom: top + height }, BLUE);
}

unsafe fn fill(dc: HDC, rect: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, rect, brush);
    DeleteObject(brush as HGDIOBJ);
}

/// Draws a filled shape in one colour; `draw` makes the GDI call.
unsafe fn shape(dc: HDC, color: COLORREF, draw: impl FnOnce(HDC)) {
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, color);
    let (old_brush, old_pen) = (SelectObject(dc, brush as HGDIOBJ), SelectObject(dc, pen as HGDIOBJ));
    draw(dc);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(brush as HGDIOBJ);
    DeleteObject(pen as HGDIOBJ);
}

unsafe fn stroke(dc: HDC, color: COLORREF, width: i32, from: (i32, i32), to: (i32, i32)) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old = SelectObject(dc, pen as HGDIOBJ);
    MoveToEx(dc, from.0, from.1, null_mut());
    LineTo(dc, to.0, to.1);
    SelectObject(dc, old);
    DeleteObject(pen as HGDIOBJ);
}

unsafe fn circle(dc: HDC, color: COLORREF, cx: i32, cy: i32, r: i32) {
    shape(dc, color, |dc| {
        Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
    });
}

/// The tow truck, facing right. `x` is its left edge and `ground` the bottom of its wheels, in
/// device pixels; everything else is in design units.
unsafe fn draw_truck(dc: HDC, x: i32, ground: i32, frame: i32, moving: bool) {
    let ground = if moving && frame % 4 < 2 { ground - px(1) } else { ground }; // engine bounce
    let px_x = |v: i32| x + px(v);
    let px_y = |v: i32| ground - px(v); // v is the height above the ground

    // Exhaust puffs drifting back and up.
    if moving {
        for k in 0..3 {
            let age = (frame + k * 8) % 24;
            let shade = (120 - age * 4) as u8;
            circle(dc, rgb(shade, shade, shade), px_x(72 - age * 3 / 2), px_y(44 + age), px(2 + age / 6));
        }
    }
    // Flatbed.
    shape(dc, BLUE, |dc| {
        Rectangle(dc, px_x(0), px_y(20), px_x(74), px_y(12));
    });
    // Boom, cable and hook.
    stroke(dc, YELLOW, px(3), (px_x(40), px_y(20)), (px_x(10), px_y(46)));
    stroke(dc, WHITE, px(1), (px_x(10), px_y(46)), (px_x(10), px_y(30)));
    circle(dc, WHITE, px_x(10), px_y(28), px(2));
    // Cab.
    let cab = [(74, 8), (74, 42), (88, 42), (100, 28), (108, 28), (108, 8)]
        .map(|(cx, cy)| POINT { x: px_x(cx), y: px_y(cy) });
    shape(dc, RED, |dc| {
        Polygon(dc, cab.as_ptr(), cab.len() as i32);
    });
    let window = [(78, 38), (86, 38), (95, 29), (78, 29)].map(|(cx, cy)| POINT { x: px_x(cx), y: px_y(cy) });
    shape(dc, rgb(150, 200, 255), |dc| {
        Polygon(dc, window.as_ptr(), window.len() as i32);
    });
    shape(dc, YELLOW, |dc| {
        Rectangle(dc, px_x(106), px_y(20), px_x(109), px_y(15));
    });
    // Roof beacon flashes while driving.
    let beacon = if !moving { GREY } else if frame / 5 % 2 == 0 { rgb(255, 170, 0) } else { RED };
    shape(dc, beacon, |dc| {
        Rectangle(dc, px_x(79), px_y(46), px_x(86), px_y(42));
    });
    // Wheels, with spokes that turn.
    for cx in [18, 90] {
        let (wx, wy) = (px_x(cx), px_y(8));
        circle(dc, rgb(25, 25, 25), wx, wy, px(8));
        circle(dc, rgb(150, 150, 150), wx, wy, px(4));
        let angle = frame as f64 * 0.4;
        let (dx, dy) = ((angle.cos() * px(4) as f64) as i32, (angle.sin() * px(4) as f64) as i32);
        stroke(dc, rgb(25, 25, 25), px(1), (wx - dx, wy - dy), (wx + dx, wy + dy));
        stroke(dc, rgb(25, 25, 25), px(1), (wx + dy, wy - dx), (wx - dy, wy + dx));
    }
}

/// Night-time skyline, road and tow truck. Drawn off-screen first so it never flickers.
unsafe fn paint_strip(hwnd: HWND, dc: HDC) {
    const SKYLINE: [(i32, i32, i32); 13] = [
        (10, 40, 22), (60, 30, 34), (100, 46, 18), (160, 34, 30), (210, 28, 38), (250, 50, 20), (320, 36, 32),
        (370, 44, 24), (430, 30, 36), (480, 48, 20), (550, 34, 30), (600, 40, 26), (660, 30, 34),
    ];
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let top = oy() + px(STRIP_TOP);
    let (w, h) = (client.right - client.left, (client.bottom - client.top - top).max(px(HEIGHT - STRIP_TOP)));
    let wide_units = (w as isize * 1000 / SCALE.load(Ordering::Relaxed).max(1)) as i32; // window width in design units
    let mem = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, w, h);
    let old = SelectObject(mem, bitmap as HGDIOBJ);
    let moving = BUSY.load(Ordering::Relaxed);
    let frame = FRAME.load(Ordering::Relaxed) as i32;

    fill(mem, &RECT { left: 0, top: 0, right: w, bottom: h }, BLACK);
    // The skyline repeats across the window.
    for repeat in 0..=wide_units / 700 {
        for (bx, bw, bh) in SKYLINE {
            let left = px(bx + repeat * 700);
            fill(mem, &RECT { left, top: px(ROAD_TOP - bh), right: left + px(bw), bottom: px(ROAD_TOP) }, rgb(22, 24, 32));
        }
    }
    fill(mem, &RECT { left: 0, top: px(ROAD_TOP), right: w, bottom: h }, rgb(38, 38, 38));
    fill(mem, &RECT { left: 0, top: px(ROAD_TOP), right: w, bottom: px(ROAD_TOP + 2) }, EDGE);
    // Lane markings slide backwards while the truck drives.
    let shift = if moving { frame * 5 % 48 } else { 0 };
    let mut dash = -shift;
    while dash < wide_units {
        fill(mem, &RECT { left: px(dash), top: px(ROAD_TOP + 9), right: px(dash + 24), bottom: px(ROAD_TOP + 11) }, rgb(150, 150, 90));
        dash += 48;
    }
    let left = if moving { px(frame * 4 % (wide_units + 240) - 120) } else { ox() + px(24) };
    draw_truck(mem, left, px(ROAD_TOP + 5), frame, moving);

    BitBlt(dc, 0, top, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bitmap as HGDIOBJ);
    DeleteDC(mem);
}

/// The road spans the whole width of the window, below the content.
fn strip_rect() -> RECT {
    RECT { left: 0, top: oy() + px(STRIP_TOP), right: 100_000, bottom: 100_000 }
}

/// The small square next to a menu item: filled when the item is ticked for the full install.
unsafe fn draw_tick(item: &DRAWITEMSTRUCT, on: bool) {
    let disabled = item.itemState & ODS_DISABLED != 0;
    let panel = CreateSolidBrush(if item.itemState & ODS_SELECTED != 0 { HOVER } else { PANEL });
    FillRect(item.hDC, &item.rcItem, panel);
    DeleteObject(panel as HGDIOBJ);
    let ink = CreateSolidBrush(if disabled { GREY } else { BLUE });
    let side = px(14);
    let left = item.rcItem.left + (item.rcItem.right - item.rcItem.left - side) / 2;
    let top = item.rcItem.top + (item.rcItem.bottom - item.rcItem.top - side) / 2;
    let square = RECT { left, top, right: left + side, bottom: top + side };
    FrameRect(item.hDC, &square, ink);
    if on {
        let inner = RECT { left: left + px(3), top: top + px(3), right: left + side - px(3), bottom: top + side - px(3) };
        FillRect(item.hDC, &inner, ink);
    }
    if item.itemState & ODS_FOCUS != 0 {
        FrameRect(item.hDC, &item.rcItem, ink);
    }
    DeleteObject(ink as HGDIOBJ);
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as usize;
    if (ID_TICK..ID_TICK + MENU.len()).contains(&id) {
        draw_tick(item, ticked(id - ID_TICK));
        return;
    }
    let pressed = item.itemState & ODS_SELECTED != 0;
    let disabled = item.itemState & ODS_DISABLED != 0;
    let menu = id.checked_sub(ID_FIRST).filter(|i| *i < MENU.len());
    // The side stripe and label colour show what the item is, and whether it is ticked.
    let (accent, color) = match menu.map(|i| (MENU[i].1, ticked(i))) {
        _ if disabled => (EDGE, GREY),
        _ if id == ID_UPDATE && update_view().2 => (GREEN, GREEN),
        Some((Kind::Full, _)) => (GREEN, GREEN),
        Some((Kind::Exit, _)) => (RED, RED),
        Some((_, true)) => (GREEN, BLUE),
        Some((_, false)) => (GREY, DIM),
        None => (YELLOW, BLUE),
    };
    fill(item.hDC, &item.rcItem, if pressed { HOVER } else { PANEL });
    let edge = CreateSolidBrush(if item.itemState & ODS_FOCUS != 0 { BLUE } else { EDGE });
    FrameRect(item.hDC, &item.rcItem, edge);
    DeleteObject(edge as HGDIOBJ);
    let mut stripe = item.rcItem;
    stripe.right = stripe.left + px(4);
    fill(item.hDC, &stripe, accent);

    let mut label = [0u16; 80];
    let len = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
    SetBkMode(item.hDC, TRANSPARENT as _);
    SetTextColor(item.hDC, color);
    SelectObject(item.hDC, font() as HGDIOBJ);
    let mut rect = item.rcItem;
    rect.left += px(16);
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
    if busy {
        SetTimer(hwnd, ID_TIMER, 40, None);
    } else {
        KillTimer(hwnd, ID_TIMER);
        InvalidateRect(hwnd, &strip_rect(), 0); // the truck parks
    }
    for (i, (_, kind)) in MENU.iter().enumerate() {
        EnableWindow(GetDlgItem(hwnd, (ID_FIRST + i) as i32), (!busy) as i32);
        if has_tick(*kind) {
            EnableWindow(GetDlgItem(hwnd, (ID_TICK + i) as i32), (!busy) as i32);
        }
    }
    for id in [ID_TOGGLE, ID_WALLPAPER, ID_CHECK] {
        EnableWindow(GetDlgItem(hwnd, id as i32), (!busy) as i32);
    }
    let can_retry = !busy && !failed_steps().is_empty();
    EnableWindow(GetDlgItem(hwnd, ID_RETRY as i32), can_retry as i32);
    refresh_checklist(hwnd);
    refresh_update(hwnd);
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

/// Looks at the PC (changing nothing), logs what it found and keeps it for the window to show.
fn run_final_check(log: actions::Log) {
    log("====================================");
    let report = actions::final_report(&actions::final_check());
    report.lines().for_each(log);
    *REPORT.lock().unwrap_or_else(|e| e.into_inner()) = report;
}

fn report() -> String {
    REPORT.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
            run_final_check(log);
        }
        (WM_APP_DONE, full as usize, failed)
    });
}

unsafe fn start_full(hwnd: HWND) {
    start_steps(hwnd, full_steps(), true);
}

unsafe fn start_rename(hwnd: HWND, name: String, full: bool) {
    // A full installation adds the password before the restart, because it is kept only in memory.
    let password = (full && kind_ticked(Kind::Run(Step::Password))).then(|| list_step(Step::Password, State::Running));
    list_step(Step::Rename, State::Running);
    let target = hwnd as isize;
    spawn(hwnd, move |log| {
        if let Some(row) = password {
            let state = match actions::run_step(Step::Password, true, log) {
                Outcome::Done => State::Pass,
                Outcome::Skipped => State::Skip,
                Outcome::Failed => State::Fail,
            };
            unsafe { PostMessageW(target as HWND, WM_APP_STEP, row, state as isize) };
        }
        (WM_APP_RENAMED, actions::rename_pc(&name, log) as usize, full as isize)
    });
}

/// Runs the ticked items. Their questions are asked before anything runs. Rename comes first.
unsafe fn begin_full(hwnd: HWND) {
    if !MENU.iter().enumerate().any(|(i, (_, kind))| has_tick(*kind) && ticked(i)) {
        ask(hwnd, "Tick at least one item for the full installation.", MB_OK | MB_ICONINFORMATION);
        return;
    }
    let problems = actions::preflight(&full_steps());
    if !problems.is_empty() {
        let list = problems.iter().map(|p| format!("- {p}")).collect::<Vec<_>>().join("\n");
        let message = format!("Problems found before starting:\n\n{list}\n\nContinue anyway?");
        if ask(hwnd, &message, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    let name = if kind_ticked(Kind::Rename) {
        let Some(name) = prompt_name(hwnd) else { return };
        Some(name)
    } else {
        None
    };
    if kind_ticked(Kind::Run(Step::Password)) && !collect_password(hwnd) {
        return;
    }
    clear_list();
    match name {
        Some(name) => start_rename(hwnd, name, true),
        None => start_full(hwnd),
    }
}

unsafe fn choose(hwnd: HWND, index: usize) {
    if BUSY.load(Ordering::Relaxed) {
        return;
    }
    let step = match MENU[index].1 {
        Kind::Full => {
            begin_full(hwnd);
            return;
        }
        Kind::Rename => {
            if let Some(name) = prompt_name(hwnd) {
                start_rename(hwnd, name, false);
            }
            return;
        }
        Kind::Run(step) => step,
        Kind::Exit => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            return;
        }
    };
    if step == Step::CanonPrinter {
        let question = "Reset the Canon UFRII printers?

This removes every Canon printer, port and driver from this PC, then reinstalls the driver from the USB drive (Agent PC Setup Files\\Canon UFRII Driver) and adds the printers back with default settings.

The driver files are checked first. Make sure nobody is printing.";
        if ask(hwnd, question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    if step == Step::Password && !collect_password(hwnd) {
        return;
    }
    start_steps(hwnd, vec![step], false);
}

/// Asks for the new password if the signed-in account has none; otherwise the step itself
/// reports why nothing is needed. False if the technician cancelled.
unsafe fn collect_password(hwnd: HWND) -> bool {
    account::set_pending(None);
    if let Ok((user, account::Status::NoPassword)) = account::status() {
        let Some(password) = prompt_password(hwnd, &user) else { return false };
        account::set_pending(Some(password));
    }
    true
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
    // The new name needs a restart, so it always happens. A full install resumes after sign-in.
    let ticks = TICKS.load(Ordering::Relaxed);
    spawn(hwnd, move |log| {
        if full {
            log("The full installation will resume after the restart (leave the USB drive plugged in).");
        }
        let ready = !full || actions::schedule_resume(ticks, log);
        (WM_APP_RESTART, ready as usize, 0)
    });
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            MAIN.store(hwnd as isize, Ordering::Relaxed);
            create_controls(hwnd);
            0
        }
        WM_SIZE => {
            if wparam != 1 {
                // 1 = minimized
                relayout(hwnd);
            }
            0
        }
        WM_GETMINMAXINFO => {
            let mut rect = RECT { left: 0, top: 0, right: WIDTH * MIN_SCALE / 1000, bottom: HEIGHT * MIN_SCALE / 1000 };
            AdjustWindowRectEx(&mut rect, MAIN_STYLE, 0, 0);
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: rect.right - rect.left, y: rect.bottom - rect.top };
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
                choose(hwnd, id - ID_FIRST);
            } else if (ID_TICK..ID_TICK + MENU.len()).contains(&id) {
                if !BUSY.load(Ordering::Relaxed) {
                    toggle_tick(hwnd, id - ID_TICK);
                }
            } else if id == ID_UPDATE {
                if !BUSY.load(Ordering::Relaxed) {
                    if update_view().2 {
                        install_update(hwnd);
                    } else {
                        start_update_check(hwnd);
                    }
                }
            } else if id == ID_TOGGLE {
                if !BUSY.load(Ordering::Relaxed) {
                    toggle_all(hwnd);
                }
            } else if id == ID_WALLPAPER {
                if !BUSY.load(Ordering::Relaxed) {
                    let choice = Wallpaper::current().next();
                    choice.select();
                    let button = GetDlgItem(hwnd, ID_WALLPAPER as i32);
                    SetWindowTextW(button, wide(choice.label()).as_ptr());
                    InvalidateRect(button, null(), 1);
                }
            } else if id == ID_CHECK {
                if !BUSY.load(Ordering::Relaxed) {
                    spawn(hwnd, |log| {
                        run_final_check(log);
                        (WM_APP_CHECKED, 0, 0)
                    });
                }
            } else if id == ID_RETRY && !BUSY.load(Ordering::Relaxed) {
                let steps = failed_steps();
                if !steps.contains(&Step::Password) || collect_password(hwnd) {
                    start_steps(hwnd, steps, false);
                }
            }
            0
        }
        WM_TIMER => {
            FRAME.fetch_add(1, Ordering::Relaxed);
            InvalidateRect(hwnd, &strip_rect(), 0);
            0
        }
        WM_APP_UPDATE_CHECKED => {
            match *Box::from_raw(lparam as *mut actions::UpdateCheck) {
                actions::UpdateCheck::Latest => set_update(UpdateState::Latest),
                actions::UpdateCheck::Available(release) => {
                    append_log(&format!("Update available: version {} (this is {}).", release.version, crate::VERSION));
                    set_update(UpdateState::Available(release));
                }
                actions::UpdateCheck::Failed(why) => {
                    append_log(&why);
                    set_update(UpdateState::Failed);
                }
            }
            refresh_update(hwnd);
            0
        }
        WM_APP_CHECKED => {
            set_busy(hwnd, false);
            ask(hwnd, &report(), MB_OK | MB_ICONINFORMATION);
            0
        }
        WM_APP_UPDATED => {
            if wparam == 1 {
                DestroyWindow(hwnd); // the new copy is already starting
            } else {
                set_busy(hwnd, false);
                if lparam == 1 {
                    ask(hwnd, "The update failed. See the log for details.", MB_OK | MB_ICONERROR);
                }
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
                let message = format!("{head}\n\n{}\n\nReturn to menu? (No closes the program.)", report());
                if ask(hwnd, &message, MB_YESNO | MB_ICONINFORMATION) == IDNO {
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
                || ask(hwnd, "Could not set up automatic resume.\n\nRestart anyway? You would need to run the full installation again.\nNo continues installing now (restart later to apply the new name).", MB_YESNO | MB_ICONWARNING) == IDYES;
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
            if id == IDOK || id == IDCANCEL {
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

unsafe fn edit_text(edit: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..len as usize])
}

/// Asks for a new password twice. None if cancelled.
unsafe fn prompt_password(owner: HWND, user: &str) -> Option<String> {
    let dialog = open_dialog(owner, "Add a password", 420, 204);
    let field = WS_BORDER | WS_TABSTOP | (ES_AUTOHSCROLL | ES_PASSWORD) as u32;
    child(dialog, "STATIC", &format!("{user} has no password. New password:"), SS_NOPREFIX, 16, 14, 390, 20, 0);
    let first = child(dialog, "EDIT", "", field, 16, 40, 388, 26, ID_EDIT);
    child(dialog, "STATIC", "Type it again:", 0, 16, 80, 390, 20, 0);
    let again = child(dialog, "EDIT", "", field, 16, 106, 388, 26, ID_EDIT_AGAIN);
    for edit in [first, again] {
        SendMessageW(edit, EM_SETLIMITTEXT, 127, 0); // the longest Windows accepts at sign-in
    }
    child(dialog, "BUTTON", "OK", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 216, 156, 90, 30, IDOK as usize);
    child(dialog, "BUTTON", "Cancel", WS_TABSTOP, 314, 156, 90, 30, IDCANCEL as usize);

    EnableWindow(owner, 0);
    ShowWindow(dialog, SW_SHOW);
    SetFocus(first);

    let result = loop {
        if wait_for_button(dialog) != IDOK {
            break None;
        }
        let password = edit_text(first);
        match account::check_password(&password, &edit_text(again)) {
            Ok(()) => break Some(password),
            Err(why) => {
                ask(dialog, why, MB_OK | MB_ICONWARNING);
                SetFocus(if password.is_empty() { first } else { again });
            }
        }
    };

    close_dialog(owner, dialog);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_password_starts_unticked() {
        for (i, (label, kind)) in MENU.iter().enumerate() {
            assert_eq!(DEFAULT_TICKS >> i & 1 == 0, *kind == Kind::Run(Step::Password), "{label}");
            assert!(label.starts_with(&format!("{}.", i + 1)), "{label}");
        }
    }
}
