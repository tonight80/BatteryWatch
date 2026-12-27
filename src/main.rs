#![windows_subsystem = "windows"]
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    ptr::{null, null_mut},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
mod data;
include!("view.rs");
#[repr(C)]
#[derive(Default)]
struct Battery {
    ac: u8,
    present: u8,
    charging: u8,
    discharging: u8,
    spare: [u8; 4],
    max: u32,
    remaining: u32,
    rate: u32,
    estimate: u32,
    alert1: u32,
    alert2: u32,
}
#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(
        level: i32,
        input: *const u8,
        ilen: u32,
        output: *mut Battery,
        olen: u32,
    ) -> i32;
}
fn duration(hours: f64) -> String {
    let mins = (hours * 60.0).round() as u64;
    format!("{} ч {} мин", mins / 60, mins % 60)
}

#[derive(Default)]
struct Panel {
    title: String,
    percent: String,
    power: String,
    eta: String,
    history: VecDeque<(u64, f64, bool)>,
    page: usize,
    caps: (Option<i32>, Option<i32>),
    setting: String,
    warning: String,
}
thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}
fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BatteryWatch")
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn sample(p: &mut Panel) {
    let mut b = Battery::default();
    let code = unsafe {
        CallNtPowerInformation(5, null(), 0, &mut b, std::mem::size_of::<Battery>() as u32)
    };

    if code != 0 || b.present == 0 {
        p.title = "Батарея недоступна".into();
        p.percent = "—".into();
        p.power.clear();
        p.eta.clear();
    } else {
        let mode = if b.discharging != 0 {
            "discharge"
        } else if b.charging != 0 {
            "charge"
        } else if b.ac != 0 {
            "ac"
        } else {
            "idle"
        };
        let capacity = b.max > 0 && b.max != u32::MAX && b.remaining <= b.max;
        let percent = capacity
            .then(|| format!("{:.1}", 100.0 * b.remaining as f64 / b.max as f64))
            .unwrap_or_default();
        let rate = (b.rate as i32).unsigned_abs();
        let moving = matches!(mode, "discharge" | "charge");
        let known = moving && b.rate != u32::MAX && rate > 0 && rate < i32::MAX as u32;
        let watts = known
            .then(|| format!("{:.2}", rate as f64 / 1000.0))
            .unwrap_or_default();
        let eta = if mode == "discharge" && b.estimate > 0 && b.estimate != u32::MAX {
            Some(duration(b.estimate as f64 / 3600.0))
        } else if known && capacity {
            let delta = if mode == "charge" {
                b.max - b.remaining
            } else {
                b.remaining
            };
            Some(duration(delta as f64 / rate as f64))
        } else {
            None
        };
        let label = match mode {
            "charge" => "Зарядка",
            "discharge" => "Разряд",
            "ac" => "Питание от сети",
            _ => "Ожидание",
        };

        p.title = label.into();
        p.percent = if percent.is_empty() {
            "—".into()
        } else {
            format!("{percent} %")
        };
        p.power = if known {
            format!("{} Вт", watts)
        } else {
            "— Вт".into()
        };
        p.eta = if moving {
            format!(
                "{} · {}",
                if mode == "charge" {
                    "До полной зарядки"
                } else {
                    "Осталось работы"
                },
                eta.unwrap_or_else(|| "нет оценки".into())
            )
        } else {
            "".into()
        };
        if known {
            p.history
                .push_back((data::now(), rate as f64 / 1000., mode == "charge"));
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let save = || -> std::io::Result<()> {
            fs::create_dir_all(dir())?;
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir().join("history.csv"))?;
            if f.metadata()?.len() == 0 {
                writeln!(f, "unix_seconds,mode,percent,rate_W,remaining_mWh,full_mWh")?;
            }
            let cap = |v: u32| {
                if capacity {
                    v.to_string()
                } else {
                    String::new()
                }
            };
            writeln!(
                f,
                "{now},{mode},{percent},{watts},{},{}",
                cap(b.remaining),
                cap(b.max)
            )
        };
        p.warning = if save().is_err() {
            "Не удалось записать историю".into()
        } else {
            String::new()
        };
    }
    let cutoff = data::now().saturating_sub(86400);
    while p.history.front().is_some_and(|r| r.0 < cutoff) || p.history.len() > 3000 {
        p.history.pop_front();
    }
}
const CALLBACK: u32 = WM_APP + 1;
unsafe fn icon(h: HWND, op: u32) {
    let mut n: NOTIFYICONDATAW = std::mem::zeroed();
    n.cbSize = std::mem::size_of_val(&n) as u32;
    n.hWnd = h;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = CALLBACK;
    // Monochrome battery outline on a transparent 16x16 canvas.
    let mut and = [255u8; 32];
    let mut xor = [0u8; 32];
    for y in 4..12 {
        for x in 1..15 {
            if x == 1
                || ((x == 13 || x == 14) && (6..10).contains(&y))
                || ((y == 4 || y == 11 || x <= 8 || x == 12) && x <= 12)
            {
                let i = y * 2 + x / 8;
                let mask = 128 >> (x % 8);
                and[i] &= !mask;
                xor[i] |= mask;
            }
        }
    }
    n.hIcon = CreateIcon(null_mut(), 16, 16, 1, 1, and.as_ptr(), xor.as_ptr());
    let tip = wide(
        &PANEL.with(|p| format!("BatteryWatch · {} {}", p.borrow().title, p.borrow().percent)),
    );
    let len = tip.len().min(127);
    n.szTip[..len].copy_from_slice(&tip[..len]);
    Shell_NotifyIconW(op, &n);
    DestroyIcon(n.hIcon);
}
unsafe fn label(dc: HDC, x: i32, y: i32, size: i32, color: u32, s: &str) {
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let w = wide(s);
    TextOutW(dc, x, y, w.as_ptr(), (w.len() - 1) as i32);
    SelectObject(dc, old);
    DeleteObject(font);
}
unsafe fn show(h: HWND) {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = std::mem::size_of_val(&m) as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut m);
    let r = m.rcWork;
    SetWindowPos(
        h,
        HWND_TOPMOST,
        (pt.x - 170).clamp(r.left, (r.right - 478).max(r.left)),
        (pt.y - 424).clamp(r.top, (r.bottom - 424).max(r.top)),
        478,
        424,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(h);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_DRAWITEM => {
            draw_button(&*(l as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT));
            return 1;
        }
        WM_PAINT => draw(h),
        WM_TIMER => {
            PANEL.with(|p| sample(&mut p.borrow_mut()));
            icon(h, NIM_MODIFY);
            InvalidateRect(h, null(), 0);
        }
        CALLBACK if l as u32 == WM_LBUTTONUP => {
            if IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
            } else {
                show(h);
            }
        }
        CALLBACK if l as u32 == WM_RBUTTONUP => {
            let m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, 1, wide("Открыть BatteryWatch").as_ptr());
            AppendMenuW(m, MF_STRING, 4, wide("Выход").as_ptr());
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(h);
            TrackPopupMenu(m, TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
            DestroyMenu(m);
        }
        WM_ACTIVATE if w & 65535 == 0 => {
            ShowWindow(h, SW_HIDE);
        }
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
        }
        WM_COMMAND => match w & 65535 {
            1 => show(h),
            5..=8 => page(h, (w & 65535) - 5),
            9 => {
                let result = data::toggle();
                page(h, 3);
                if let Err(code) = result {
                    PANEL.with(|p| p.borrow_mut().setting = format!("Ошибка Windows · {code}"));
                }
            }
            4 => {
                DestroyWindow(h);
            }
            _ => {}
        },
        WM_DESTROY => {
            icon(h, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ => {
            if msg == RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) {
                icon(h, NIM_ADD);
            } else {
                return DefWindowProcW(h, msg, w, l);
            }
        }
    }
    0
}
fn main() {
    unsafe {
        let class = wide("BatteryWatchDeskV3");
        let existing = FindWindowW(class.as_ptr(), null());
        if !existing.is_null() {
            show(existing);
            return;
        }
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.lpfnWndProc = Some(proc);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("BatteryWatch").as_ptr(),
            WS_POPUP | WS_BORDER,
            0,
            0,
            478,
            424,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        for (id, x, y, width, name) in [
            (5, 20, 52, 103, "Обзор"),
            (6, 130, 52, 103, "Состояние"),
            (7, 240, 52, 103, "История"),
            (8, 350, 52, 104, "Настройки"),
            (9, 40, 225, 222, "Переключить автозапуск"),
        ] {
            let button = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(name).as_ptr(),
                WS_CHILD | BS_OWNERDRAW as u32 | WS_TABSTOP | if id == 9 { 0 } else { WS_VISIBLE },
                x,
                y,
                width,
                31,
                h,
                id as HMENU,
                instance,
                null(),
            );
            SendMessageW(
                button,
                WM_SETFONT,
                GetStockObject(DEFAULT_GUI_FONT) as usize,
                1,
            );
        }
        PANEL.with(|p| p.borrow_mut().history = data::load_points());
        PANEL.with(|p| sample(&mut p.borrow_mut()));
        icon(h, NIM_ADD);
        SetTimer(h, 1, 60000, None);
        if !std::env::args().any(|a| a == "--tray") {
            show(h);
        }
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
