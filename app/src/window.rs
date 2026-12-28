//! 하나뿐인 창과 트레이 아이콘.

use crate::draw::*;
use crate::lang::{self, name, t};
use crate::name::{DATE, VERSION};
use crate::{divert, startup, ui, update};
use dnsapp_core::doh::{Doh, Resolver, PROVIDERS};
use dnsapp_core::engine::{filter, Engine, Split, Wire};
use dnsapp_core::settings::Settings;
use dnsapp_core::update::{newer, Release};
use dnsapp_core::wide;
use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const POWER: i32 = 100;
const SPLIT: i32 = 101;
const DNS: i32 = 102;
const SCOPE: i32 = 103;
const SITES: i32 = 104;
const EXCEPT: i32 = 105;
const AUTO: i32 = 106;
const LANG: i32 = 107;
const UPDATE: i32 = 108;
const ABOUT: i32 = 109;
const LAST: i32 = ABOUT;
const PICK_SPLIT: i32 = 200;
const PICK_DNS: i32 = 210;
const PICK_SCOPE: i32 = 220;
const OPEN: i32 = 300;
const QUIT: i32 = 301;

const TRAY: u32 = WM_APP + 1;
const ANSWER: u32 = WM_APP + 2;
const CHECK: usize = 2;
const WIDTH: i32 = 400;
const TOP: i32 = 236;
const ROW: i32 = 60;
const GAP: i32 = 10;
const SIDE: i32 = 16;
/// 전원 단추를 감싸는 빛의 가운데.
const LAMP: (i32, i32) = (WIDTH / 2, 90);

/// 시크릿DNS 의 예외 목록. 읽기만 한다.
fn secret_dns() -> PathBuf {
    startup::test_folder().unwrap_or_else(|| r"C:\ProgramData\SecretDNS".into()).join("WhiteList.txt")
}

fn today() -> String {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
}

struct App {
    h: HWND,
    set: Settings,
    engine: Option<Engine>,
    error: String,
    /// 마지막으로 그린 상태. 달라졌을 때만 다시 그린다.
    shown: String,
    auto: bool,
    /// 나온 새 판과, 지금 받고 있는지.
    found: Option<Release>,
    busy: bool,
    /// 다른 실행 파일이 보내는 「창을 보여라」와, 작업 표시줄이 새로 생겼다는 알림.
    show_msg: u32,
    bar_msg: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// 시험용으로 켠 것과 진짜가 서로를 찾지 않게 이름을 달리한다.
fn class_name() -> Vec<u16> {
    wide(if startup::test_folder().is_some() { "DnsAppWindowTest" } else { "DnsAppWindow" })
}

fn show_message() -> u32 {
    unsafe { RegisterWindowMessageW(wide("DnsAppShow").as_ptr()) }
}

/// 이미 켜져 있으면 그 창을 앞으로 부르고 참을 돌려준다. 관리자 권한을 묻기 전에 본다.
pub fn show_running(tray: bool) -> bool {
    unsafe {
        let h = FindWindowW(class_name().as_ptr(), null());
        if h.is_null() {
            return false;
        }
        if !tray {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            AllowSetForegroundWindow(pid);
            PostMessageW(h, show_message(), 0, 0);
        }
        true
    }
}

/// 물어본 뒤 켜져 있는 것을 끝내고 모두 지운다.
pub fn uninstall() {
    unsafe {
        lang::set(&Settings::load(&startup::data_folder()).lang);
        ui::init();
        let s = t(
            "열리길을 지울까요?\r\n\r\n자동 시작, Program Files에 둔 사본, 설정과 사이트 목록을 모두 지웁니다.",
            "Uninstall RoadDNS?\r\n\r\nThis removes automatic start, the copy in Program Files, your settings and your site lists.",
        );
        if !ui::ask(null_mut(), s, &[t("지우기", "Uninstall"), t("취소", "Cancel")]) {
            return;
        }
        let h = FindWindowW(class_name().as_ptr(), null());
        if !h.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            PostMessageW(h, WM_COMMAND, QUIT as usize, 0);
            update::wait_for(pid);
        }
        let copy = startup::running_copy();
        match startup::uninstall() {
            Ok(()) if copy => {
                ui::tell(null_mut(), t("지웠습니다. 압축을 푼 폴더가 남아 있으면 그 폴더도 지우세요.", "Removed. If you still have the unzipped folder, delete it too."));
                startup::finish();
            }
            Ok(()) => ui::tell(null_mut(), &format!("{}\r\n{}", t("지웠습니다. 마지막으로 이 폴더를 지우세요.", "Removed. Finally, delete this folder:"), startup::own_folder().display())),
            Err(e) => ui::tell(null_mut(), &format!("{}\r\n{e}", t("다 지우지 못했습니다. PC를 다시 켠 뒤 해 보세요.", "Could not remove everything. Restart the PC and try again."))),
        }
    }
}

pub fn run(tray: bool, updated: bool) {
    unsafe {
        let m = CreateMutexW(null(), 0, wide(format!("{}-one", String::from_utf16_lossy(&class_name()).trim_end_matches('\0'))).as_ptr());
        if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let mut set = Settings::load(&startup::data_folder());
        // 처음 켤 때 한 번, 쓰던 시크릿DNS 의 예외 사이트를 가져온다.
        let mut taken = 0;
        if set.fresh {
            if let Ok(b) = std::fs::read(secret_dns()) {
                taken = set.rules.except.add(&String::from_utf8_lossy(&b));
                let _ = set.save();
            }
        }
        lang::set(&set.lang);
        ui::init();
        update::clean();
        startup::refresh();
        let class = class_name();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: ui::instance(),
            hIcon: ui::icon(1, GetSystemMetrics(SM_CXICON)),
            hIconSm: ui::icon(1, GetSystemMetrics(SM_CXSMICON)),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush(BACK),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let h = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide(name()).as_ptr(), style, CW_USEDEFAULT, 0, 10, 10, null_mut(), null_mut(), ui::instance(), null());
        ui::dark_title(h);
        let (show_msg, bar_msg) = (show_message(), RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        // 권한이 낮은 탐색기와 두 번째 실행이 보내는 알림도 받는다.
        for m in [show_msg, bar_msg, TRAY] {
            ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, null_mut());
        }
        let on = set.on;
        let app = App { h, set, engine: None, error: String::new(), shown: String::new(), auto: startup::enabled(), found: None, busy: false, show_msg, bar_msg };
        APP.with(|a| *a.borrow_mut() = Some(app));
        build();
        if on {
            // 로그온할 때 다른 프로그램과 한꺼번에 드라이버를 올리지 않는다.
            match startup::rival().filter(|_| tray) {
                Some(n) => drop(with(|a| a.error = if lang::english() { format!("{n} is running.") } else { format!("{n} 프로그램이 켜져 있습니다.") })),
                None => drop(with(App::start)),
            }
        }
        with(|a| a.refresh(true));
        if !tray {
            show();
        }
        let news = match (updated, taken, lang::english()) {
            (true, _, false) => format!("{VERSION}({DATE}) 버전으로 업데이트했습니다."),
            (true, _, true) => format!("Updated to {VERSION} ({DATE})."),
            (_, 0, _) => String::new(),
            (_, n, false) => format!("시크릿DNS의 예외 사이트 {n}곳을 가져왔습니다."),
            (_, n, true) => format!("Imported {n} exceptions from SecretDNS."),
        };
        if !news.is_empty() {
            with(|a| a.balloon(&news));
        }
        // 로그온 바로 뒤에는 인터넷이 아직 없을 수 있다.
        SetTimer(h, CHECK, if startup::test_folder().is_some() { 300 } else { 30_000 }, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        // 엔진을 먼저 멈추고 드라이버를 내린다.
        APP.with(|a| a.borrow_mut().take());
        if startup::test_folder().is_none() {
            divert::unload(&startup::own_folder());
        }
    }
}

fn show() {
    if let Some(h) = with(|a| a.h) {
        unsafe {
            if startup::test_folder().is_some() {
                // 시험은 쓰고 있는 창을 가로채지 않는다.
                ShowWindow(h, SW_SHOWNOACTIVATE);
                return;
            }
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        }
    }
}

/// 창 안의 단추를 새로 놓는다. 언어와 적용할 곳이 바뀔 때마다 부른다.
fn build() {
    let Some((h, rows)) = with(|a| (a.h, a.layout())) else { return };
    unsafe {
        let d = ui::dpi(h);
        let k = |v: i32| v * d as i32 / 96;
        let height = rows.last().map_or(TOP, |r| r.1 + ROW) + 48;
        let mut r = RECT { left: 0, top: 0, right: k(WIDTH), bottom: k(height) };
        AdjustWindowRectExForDpi(&mut r, GetWindowLongW(h, GWL_STYLE) as u32, 0, 0, d);
        SetWindowPos(h, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        SetWindowTextW(h, wide(name()).as_ptr());
        let mut want = vec![(POWER, [LAMP.0 - 64, LAMP.1 - 64, 128, 128])];
        want.extend(rows.iter().map(|(id, y, ..)| (*id, [SIDE, *y, WIDTH - SIDE * 2, ROW])));
        want.push((ABOUT, [12, height - 36, 240, 26]));
        want.push((LANG, [WIDTH - 96, height - 36, 84, 26]));
        for id in SPLIT..=LAST {
            let c = GetDlgItem(h, id);
            if !c.is_null() && !want.iter().any(|w| w.0 == id) {
                DestroyWindow(c);
            }
        }
        let mut after = HWND_TOP;
        for (id, [x, y, w, hh]) in want {
            let mut c = GetDlgItem(h, id);
            if c.is_null() {
                let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32;
                c = CreateWindowExW(0, wide("BUTTON").as_ptr(), null(), style, 0, 0, 1, 1, h, id as isize as HMENU, ui::instance(), null());
                ui::hover(c);
            }
            SetWindowPos(c, after, k(x), k(y), k(w), k(hh), SWP_NOACTIVATE);
            after = c;
        }
        InvalidateRect(h, null(), 1);
    }
}

impl App {
    fn rows(&self) -> Vec<i32> {
        let mut v = vec![SPLIT, DNS, SCOPE, SITES, EXCEPT, AUTO];
        if self.found.is_some() {
            v.insert(0, UPDATE);
        }
        if !self.set.rules.only {
            v.retain(|i| *i != SITES);
        }
        v
    }

    /// 묶음마다 카드 하나. (번호, 위치, 카드의 처음인지, 끝인지)
    fn layout(&self) -> Vec<(i32, i32, bool, bool)> {
        let group = |id: i32| match id {
            UPDATE => 0,
            SPLIT | DNS => 1,
            AUTO => 3,
            _ => 2,
        };
        let rows = self.rows();
        let mut y = TOP;
        let mut out = Vec::new();
        for (i, id) in rows.iter().enumerate() {
            let first = i == 0 || group(rows[i - 1]) != group(*id);
            let last = rows.get(i + 1).is_none_or(|n| group(*n) != group(*id));
            if first && i > 0 {
                y += GAP;
            }
            out.push((*id, y, first, last));
            y += ROW;
        }
        out
    }

    /// 지금 상태를 나타내는 빛깔과 세기.
    fn light(&self) -> (COLORREF, f32) {
        match (&self.engine, self.set.on) {
            (Some(_), _) => (ACCENT, 0.34),
            (None, true) => (WARN, 0.24),
            _ => (DIM, 0.10),
        }
    }

    fn start(&mut self) {
        self.engine = None;
        self.error.clear();
        let split = self.set.split != Split::Off;
        if !split && self.set.dns.is_none() {
            self.error = t("나눠 보내기와 암호화 DNS가 모두 꺼져 있습니다.", "Both features are turned off.").into();
            return;
        }
        let wire = match startup::test_folder() {
            Some(_) => Ok(Arc::new(divert::Nothing::default()) as Arc<dyn Wire>),
            None => divert::open(&startup::own_folder(), &filter(split, self.set.dns.is_some())),
        };
        match wire {
            Ok(w) => {
                let r = self.set.dns.map(|i| Arc::new(Doh::new(i)) as Arc<dyn Resolver>);
                self.engine = Some(Engine::start(w, r, self.set.split, self.set.rules.clone()));
                if self.set.dns.is_some() && startup::test_folder().is_none() {
                    flush_dns();
                }
            }
            Err(e) => self.error = e,
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.set.save() {
            self.balloon(&format!("{}\r\n{e}", t("설정을 저장하지 못했습니다. 다시 켜면 바꾸기 전으로 돌아갑니다.", "Could not save the settings. They will be lost when the program restarts.")));
        }
    }

    /// 설정이 바뀌면 저장하고, 켜져 있으면 새 설정으로 다시 켠다.
    fn changed(&mut self) {
        self.error.clear();
        if self.set.on {
            self.start();
        }
        self.save();
        self.refresh(true);
    }

    fn title(&self) -> &'static str {
        match (&self.engine, self.set.on) {
            (Some(_), _) => t("켜져 있습니다", "On"),
            (None, true) => t("켜지 못했습니다", "Could not turn on"),
            _ => t("꺼져 있습니다", "Off"),
        }
    }

    fn status(&self) -> String {
        match &self.engine {
            Some(e) if e.dns_waiting() => t("암호화 DNS에 연결하는 중입니다. 그동안 평소 DNS를 씁니다.", "Connecting to encrypted DNS. Using your usual DNS for now.").into(),
            Some(e) => {
                let c = e.counts();
                let (s, d) = (c.split.load(Relaxed), c.dns.load(Relaxed));
                if s + d == 0 {
                    return t("지금부터 여는 사이트에 적용됩니다", "Applies to sites you open from now on").into();
                }
                match (lang::english(), self.set.split != Split::Off, self.set.dns.is_some()) {
                    (false, true, true) => format!("접속 {s}번을 나눠 보내고 DNS {d}번을 암호화했습니다"),
                    (false, true, false) => format!("접속 {s}번을 나눠 보냈습니다"),
                    (false, ..) => format!("DNS {d}번을 암호화했습니다"),
                    (true, true, true) => format!("{s} connections split, {d} DNS lookups encrypted"),
                    (true, true, false) => format!("{s} connections split"),
                    (true, ..) => format!("{d} DNS lookups encrypted"),
                }
            }
            None if self.set.on => self.error.clone(),
            None => t("단추를 누르면 켜집니다", "Press the button to turn on").into(),
        }
    }

    fn row(&self, id: i32) -> (String, String, String) {
        let count = |n: usize| if lang::english() { format!("{n}") } else { format!("{n}곳") };
        match id {
            SPLIT => (
                t("접속 이름 나눠 보내기", "Split site names").into(),
                t("어느 사이트에 접속하는지 알아보기 어렵게 합니다", "Makes it hard to see which site you visit").into(),
                match self.set.split {
                    Split::Off => t("쓰지 않음", "Off"),
                    Split::Normal => t("보통", "Normal"),
                    Split::Reverse => t("강하게", "Strong"),
                }
                .into(),
            ),
            DNS => (
                t("암호화 DNS", "Encrypted DNS").into(),
                t("사이트 주소를 묻는 내용을 암호화합니다", "Encrypts site address lookups").into(),
                self.set.dns.map_or(t("쓰지 않음", "Off"), |i| t(PROVIDERS[i].ko, PROVIDERS[i].en)).into(),
            ),
            SCOPE => (
                t("적용할 곳", "Apply to").into(),
                t("모든 사이트에 쓸지, 고른 사이트에만 쓸지 정합니다", "All sites, or only the ones you list").into(),
                if self.set.rules.only { t("지정한 사이트만", "Listed sites only") } else { t("모든 사이트", "All sites") }.into(),
            ),
            SITES => (t("지정한 사이트", "Listed sites").into(), t("여기 적은 사이트에만 적용합니다", "Only these sites are covered").into(), count(self.set.rules.sites.len())),
            UPDATE => {
                let r = self.found.as_ref();
                let (v, d) = r.map_or(("", ""), |r| (&r.version, &r.date));
                (
                    if lang::english() { format!("Version {v} is out") } else { format!("새 버전 {v}") },
                    if lang::english() { format!("Released {d}") } else { format!("{d}에 나왔습니다") },
                    if self.busy { t("받는 중…", "Downloading…") } else { t("업데이트", "Update") }.into(),
                )
            }
            EXCEPT => (t("예외 사이트", "Exceptions").into(), t("여기 적은 사이트에는 적용하지 않습니다", "These sites are left alone").into(), count(self.set.rules.except.len())),
            _ => (
                t("윈도를 켤 때 자동 시작", "Start with Windows").into(),
                t("켜면 Program Files에 복사해 둡니다", "Keeps a copy in Program Files").into(),
                String::new(),
            ),
        }
    }

    /// 상태가 바뀌었으면 창과 트레이를 고친다.
    fn refresh(&mut self, all: bool) {
        if self.engine.as_ref().is_some_and(|e| !e.alive()) {
            self.engine = None;
            self.error = t("드라이버가 멈췄습니다. 껐다가 다시 켜 주세요.", "The driver stopped. Turn it off and on again.").into();
        }
        let now = format!("{}\n{}", self.title(), self.status());
        if now == self.shown && !all {
            return;
        }
        let old = std::mem::replace(&mut self.shown, now);
        unsafe {
            for id in POWER..=LAST {
                let c = GetDlgItem(self.h, id);
                if c.is_null() {
                    continue;
                }
                // 화면 낭독기는 이 글을 읽는다.
                let s = match id {
                    POWER => format!("{}{} — {}", self.title(), if self.error.is_empty() { String::new() } else { format!(": {}", self.error) }, if self.set.on { t("끄기", "Turn off") } else { t("켜기", "Turn on") }),
                    AUTO => format!("{}: {}", self.row(id).0, if self.auto { t("켬", "On") } else { t("끔", "Off") }),
                    LANG => t("English", "한국어").into(),
                    ABOUT => format!("{} {VERSION} — {}", name(), t("정보", "About")),
                    _ => format!("{}: {}", self.row(id).0, self.row(id).2),
                };
                let new = ui_text(c) != s;
                if new {
                    SetWindowTextW(c, wide(&s).as_ptr());
                }
                if all || new {
                    InvalidateRect(c, null(), 0);
                }
            }
            InvalidateRect(self.h, null(), 0);
            if all || old.split('\n').next() != self.shown.split('\n').next() {
                self.tray(if old.is_empty() { NIM_ADD } else { NIM_MODIFY });
            }
            if self.engine.is_some() {
                SetTimer(self.h, 1, 1000, None);
            } else {
                KillTimer(self.h, 1);
            }
        }
    }

    fn tray(&self, what: NOTIFY_ICON_MESSAGE) {
        unsafe {
            let mut n: NOTIFYICONDATAW = std::mem::zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.h;
            n.uID = 1;
            n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            n.uCallbackMessage = TRAY;
            n.hIcon = ui::icon(if self.engine.is_some() { 1 } else { 2 }, GetSystemMetrics(SM_CXSMICON));
            put(&mut n.szTip, &format!("{} — {}", name(), self.title()));
            if what == NIM_MODIFY && Shell_NotifyIconW(NIM_MODIFY, &n) != 0 {
                return;
            }
            Shell_NotifyIconW(if what == NIM_DELETE { what } else { NIM_ADD }, &n);
        }
    }

    fn balloon(&self, text: &str) {
        unsafe {
            let mut n: NOTIFYICONDATAW = std::mem::zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.h;
            n.uID = 1;
            n.uFlags = NIF_INFO;
            n.dwInfoFlags = NIIF_NOSOUND;
            put(&mut n.szInfoTitle, name());
            put(&mut n.szInfo, text);
            Shell_NotifyIconW(NIM_MODIFY, &n);
        }
    }

    fn paint(&self, dc: HDC) {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.h, &mut r);
            let mut c = Canvas::new(dc, &r, ui::dpi(self.h), BACK);
            let (color, strength) = self.light();
            c.glow(LAMP.0, LAMP.1, 145, color, strength);
            let bad = self.set.on && self.engine.is_none();
            c.text(self.title(), [10, 162, WIDTH - 20, 32], 15, true, if bad { WARN } else { TEXT }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            c.text(&self.status(), [20, 194, WIDTH - 40, 36], 9, false, DIM, DT_CENTER | DT_WORDBREAK);
        }
    }

    fn draw(&self, d: &DRAWITEMSTRUCT) {
        let id = d.CtlID as i32;
        let down = d.itemState & ODS_SELECTED != 0;
        let over = ui::hovered(d.hwndItem);
        let mut c = Canvas::new(d.hDC, &d.rcItem, ui::dpi(self.h), BACK);
        let (w, h) = (c.w * 96 / c.dpi as i32, c.h * 96 / c.dpi as i32);
        // 글쇠로 옮겨 다닐 때만 테두리를 보인다.
        let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
        let one = DT_SINGLELINE | DT_VCENTER;
        match id {
            POWER => {
                let (color, strength) = self.light();
                c.glow(w / 2, h / 2, 145, color, strength);
                let (top, bottom, mark) = match (&self.engine, self.set.on) {
                    (Some(_), _) => (LIGHT, DEEP, INK),
                    (None, true) => (rgb(252, 210, 160), rgb(236, 170, 104), INK),
                    _ => (rgb(66, 72, 90), rgb(48, 53, 68), LIGHT),
                };
                // 바깥 고리, 고리 안쪽 틈, 단추 차례.
                c.round(6, 6, w - 12, h - 12, w / 2 - 6, if focus { TEXT } else if over { mix(BACK, color, 60) } else { mix(BACK, color, 38) });
                c.round(9, 9, w - 18, h - 18, w / 2 - 9, mix(BACK, color, 14));
                let m = if down { 18 } else { 16 };
                c.fade(m, m, w - m * 2, h - m * 2, w / 2 - m, (top, bottom));
                c.power(w / 2, h / 2 + 2, 20, 6, mark);
            }
            ABOUT | LANG => {
                if focus {
                    c.round(0, 0, w, h, 6, DIM);
                    c.round(1, 1, w - 2, h - 2, 5, BACK);
                }
                let color = if down || over { TEXT } else { DIM };
                if id == ABOUT {
                    c.icon(0xE946, [4, 0, 20, h], 9, color);
                    c.text(&format!("{} {VERSION} ({DATE}) · {}", name(), t("정보", "About")), [28, 0, w - 28, h], 9, false, color, one);
                } else {
                    c.text(t("English", "한국어"), [0, 0, w - 8, h], 9, false, color, one | DT_RIGHT);
                }
            }
            _ => {
                let (_, _, first, last) = self.layout().into_iter().find(|r| r.0 == id).unwrap_or((id, 0, true, true));
                // 카드의 가운데 부분은 둥근 모서리를 바깥으로 밀어내 보이지 않게 한다.
                let (y0, y1) = (if first { 0 } else { -30 }, if last { h } else { h + 30 });
                let (title, note, value) = self.row(id);
                if id == UPDATE {
                    c.fade(0, 0, w, h, 12, if down { (DEEP, DEEP) } else if over { (rgb(200, 222, 255), ACCENT) } else { (LIGHT, DEEP) });
                    c.icon(0xE896, [12, 0, 32, h], 13, INK);
                    c.text(&title, [56, 9, w - 170, 22], 10, true, INK, one);
                    c.text(&note, [56, 31, w - 170, 19], 9, false, rgb(48, 62, 100), one);
                    let b = c.width(&value, 9, true) + 28;
                    c.round(w - 14 - b, h / 2 - 15, b, 30, 15, INK);
                    c.text(&value, [w - 14 - b, h / 2 - 15, b, 30], 9, true, LIGHT, one | DT_CENTER);
                    return;
                }
                if focus {
                    c.round(0, y0, w, y1 - y0, 12, ACCENT);
                    c.round(1, y0.max(0) + 1, w - 2, y1.min(h) - y0.max(0) - 2, 11, CARD);
                } else {
                    c.round(0, y0, w, y1 - y0, 12, if down { PRESSED } else if over { HOVER } else { CARD });
                }
                if !first && !focus {
                    c.round(58, 0, w - 72, 1, 0, LINE);
                }
                let (code, active) = match id {
                    SPLIT => (0xE8C6, self.set.split != Split::Off),
                    DNS => (0xE72E, self.set.dns.is_some()),
                    SCOPE => (0xE774, true),
                    SITES => (0xE8FD, true),
                    EXCEPT => (0xE71C, !self.set.rules.except.is_empty()),
                    _ => (0xE770, self.auto),
                };
                c.round(13, h / 2 - 16, 32, 32, 9, TILE);
                c.icon(code, [13, h / 2 - 16, 32, 32], 11, if active { ACCENT } else { DIM });
                c.text(&title, [58, 9, 190, 22], 10, true, TEXT, one);
                c.text(&note, [58, 31, w - 74, 19], 9, false, DIM, one);
                if id == AUTO {
                    let x = w - 14 - 42;
                    c.round(x, h / 2 - 12, 42, 24, 12, if self.auto { ACCENT } else { OFF });
                    c.round(if self.auto { x + 21 } else { x + 3 }, h / 2 - 9, 18, 18, 9, if self.auto { INK } else { TEXT });
                } else {
                    c.text(&value, [w - 190, 9, 158, 22], 10, false, if active { ACCENT } else { DIM }, one | DT_RIGHT);
                    c.icon(if id == SITES || id == EXCEPT { 0xE76C } else { 0xE70D }, [w - 30, 9, 18, 23], 7, DIM);
                }
            }
        }
    }
}

fn put(to: &mut [u16], s: &str) {
    let w = wide(s);
    let n = w.len().min(to.len());
    to[..n].copy_from_slice(&w[..n]);
    to[to.len() - 1] = 0;
}

fn ui_text(h: HWND) -> String {
    unsafe {
        let mut b = [0u16; 256];
        let n = GetWindowTextW(h, b.as_mut_ptr(), 256);
        String::from_utf16_lossy(&b[..n as usize])
    }
}

/// 켜기 전에 윈도가 기억해 둔 주소를 비운다. 설정은 바뀌지 않는다.
fn flush_dns() {
    unsafe {
        let m = LoadLibraryExW(wide("dnsapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if let Some(f) = GetProcAddress(m, c"DnsFlushResolverCache".as_ptr() as _) {
            let f: unsafe extern "system" fn() -> i32 = std::mem::transmute(f);
            f();
        }
    }
}

/// 고르는 메뉴. 고른 것은 `WM_COMMAND` 로 돌아온다.
fn menu(h: HWND, items: &[(i32, &str, bool)], at: Option<i32>) {
    unsafe {
        let m = CreatePopupMenu();
        for (id, s, on) in items {
            match *id {
                0 => AppendMenuW(m, MF_SEPARATOR, 0, null()),
                _ => AppendMenuW(m, MF_STRING | if *on { MF_CHECKED } else { 0 }, *id as usize, wide(s).as_ptr()),
            };
        }
        let mut p: POINT = std::mem::zeroed();
        let mut flags = TPM_RIGHTBUTTON;
        match at.map(|id| GetDlgItem(h, id)) {
            Some(c) => {
                let mut r: RECT = std::mem::zeroed();
                GetWindowRect(c, &mut r);
                p = POINT { x: r.right, y: r.bottom };
                flags |= TPM_RIGHTALIGN;
            }
            None => {
                GetCursorPos(&mut p);
                // 이렇게 해야 바깥을 누를 때 메뉴가 닫힌다.
                SetForegroundWindow(h);
            }
        }
        TrackPopupMenu(m, flags, p.x, p.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
    }
}

fn command(h: HWND, id: i32) {
    let Some((set, auto)) = with(|a| (a.set.clone(), a.auto)) else { return };
    let r = &set.rules;
    match id {
        POWER => {
            if !set.on {
                if let Some(n) = startup::rival() {
                    let s = if lang::english() {
                        format!("{n} is running. Using both at once handles the same connection twice. Turn that one off first.")
                    } else {
                        format!("{n} 프로그램이 켜져 있습니다. 함께 쓰면 같은 접속을 두 번 처리하게 됩니다. 그 프로그램을 먼저 끄는 것이 좋습니다.")
                    };
                    if !ui::ask(h, &s, &[t("그래도 켜기", "Turn on anyway"), t("취소", "Cancel")]) {
                        return;
                    }
                }
            }
            with(|a| {
                a.set.on = !a.set.on;
                a.engine = None;
                a.changed();
            });
        }
        SPLIT => menu(
            h,
            &[
                (PICK_SPLIT, t("보통", "Normal"), set.split == Split::Normal),
                (PICK_SPLIT + 1, t("강하게 — 보통으로 열리지 않는 사이트가 있을 때", "Strong — if some sites still do not open"), set.split == Split::Reverse),
                (PICK_SPLIT + 2, t("쓰지 않음", "Off"), set.split == Split::Off),
            ],
            Some(id),
        ),
        DNS => {
            let mut v: Vec<(i32, &str, bool)> = PROVIDERS.iter().enumerate().map(|(i, p)| (PICK_DNS + 1 + i as i32, t(p.ko, p.en), set.dns == Some(i))).collect();
            v[3].1 = t("애드가드 — 광고 주소도 막음", "AdGuard — also blocks ads");
            v.push((PICK_DNS, t("쓰지 않음", "Off"), set.dns.is_none()));
            menu(h, &v, Some(id));
        }
        SCOPE => menu(h, &[(PICK_SCOPE, t("모든 사이트", "All sites"), !r.only), (PICK_SCOPE + 1, t("지정한 사이트만", "Listed sites only"), r.only)], Some(id)),
        SITES => {
            if let Some(l) = ui::edit_list(h, t("지정한 사이트", "Listed sites"), &r.sites, None) {
                with(|a| {
                    a.set.rules.sites = l;
                    a.changed();
                });
            }
        }
        EXCEPT => {
            let file = secret_dns();
            if let Some(l) = ui::edit_list(h, t("예외 사이트", "Exceptions"), &r.except, file.is_file().then_some(&*file)) {
                with(|a| {
                    a.set.rules.except = l;
                    a.changed();
                });
            }
        }
        AUTO => {
            let done = if auto { startup::disable() } else { startup::enable() };
            with(|a| {
                a.auto = startup::enabled();
                a.refresh(true);
            });
            if let Err(e) = done {
                ui::tell(h, &format!("{}\r\n{e}", t("자동 시작을 바꾸지 못했습니다.", "Could not change the startup setting.")));
            }
        }
        LANG => {
            let to = if lang::english() { "ko" } else { "en" };
            lang::set(to);
            with(|a| {
                a.set.lang = to.into();
                a.save();
            });
            build();
            with(|a| a.refresh(true));
        }
        _ if (PICK_SPLIT..PICK_SPLIT + 3).contains(&id) => {
            with(|a| {
                a.set.split = [Split::Normal, Split::Reverse, Split::Off][(id - PICK_SPLIT) as usize];
                a.changed();
            });
        }
        _ if (PICK_DNS..=PICK_DNS + PROVIDERS.len() as i32).contains(&id) => {
            with(|a| {
                a.set.dns = (id > PICK_DNS).then(|| (id - PICK_DNS - 1) as usize);
                a.changed();
            });
        }
        PICK_SCOPE | 221 => {
            with(|a| {
                a.set.rules.only = id != PICK_SCOPE;
                a.changed();
            });
            build();
            with(|a| a.refresh(true));
        }
        UPDATE => {
            let r = with(|a| {
                let r = a.found.clone().filter(|_| !a.busy);
                a.busy |= r.is_some();
                a.refresh(true);
                r
            });
            if let Some(r) = r.flatten() {
                update::fetch(h, ANSWER, r);
            }
        }
        ABOUT => {
            let r = ui::about(h, set.update, &set.checked);
            with(|a| {
                a.set.update = r.daily;
                a.save();
            });
            if r.erase {
                // 묻고 지우는 일은 따로 뜬 프로그램이 한다. 지우기로 하면 이 창을 닫는다.
                let _ = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("/uninstall").spawn());
            }
            if r.check {
                update::check(h, ANSWER, true);
            }
        }
        OPEN => show(),
        QUIT => unsafe {
            DestroyWindow(h);
        },
        _ => {}
    }
}

/// 다른 창이 떠 있으면 트레이로, 아니면 대화 상자로 알린다.
fn inform(h: HWND, s: &str) {
    if unsafe { IsWindowEnabled(h) != 0 && IsWindowVisible(h) != 0 } {
        ui::tell(h, s);
    } else {
        with(|a| a.balloon(s));
    }
}

fn answered(h: HWND, answer: update::Answer) {
    let code = |e: u32| if e == 0 { t("서명이나 파일 내용이 맞지 않습니다.", "The signature or a file does not match.").into() } else { format!("({e})") };
    match answer {
        update::Answer::Checked(r, asked) => {
            if let Err(e) = r {
                if asked {
                    inform(h, &format!("{} {}", t("새 버전이 있는지 확인하지 못했습니다.", "Could not check for a new version."), code(e)));
                }
                return;
            }
            let found = r.ok().flatten();
            let none = found.is_none();
            with(|a| {
                a.set.checked = today();
                if let Some(r) = &found {
                    // 같은 판은 한 번만 알린다. 창에는 계속 보인다.
                    if a.set.noticed != r.version {
                        a.set.noticed = r.version.clone();
                        let s = if lang::english() { format!("Version {} ({}) is out. Open the window and press Update.", r.version, r.date) } else { format!("새 버전 {}({})이 나왔습니다. 창에서 「업데이트」를 누르세요.", r.version, r.date) };
                        a.balloon(&s);
                    }
                }
                a.found = found;
                a.save();
            });
            build();
            with(|a| a.refresh(true));
            if none && asked {
                inform(h, &format!("{} {VERSION} ({DATE})", t("지금 쓰는 것이 최신 버전입니다.", "You have the latest version.")));
            }
        }
        update::Answer::Fetched(r) => {
            let done = r.map_err(code).and_then(|files| {
                // 쓰고 있는 드라이버를 바꿀 때만 먼저 멈춘다.
                if files.iter().any(|f| f.0.ends_with(divert::SYS)) {
                    with(|a| a.engine = None);
                    if startup::test_folder().is_none() {
                        divert::unload(&startup::own_folder());
                    }
                }
                update::replace(&files).and_then(|_| update::restart(unsafe { IsWindowVisible(h) == 0 }).inspect_err(|_| update::undo(files.iter().map(|f| &f.0)))).map_err(|e| e.to_string())
            });
            match done {
                Ok(()) => drop(unsafe { DestroyWindow(h) }),
                Err(e) => {
                    with(|a| {
                        a.busy = false;
                        if a.set.on && a.engine.is_none() {
                            a.start();
                        }
                        a.refresh(true);
                    });
                    inform(h, &format!("{}\r\n{e}", t("업데이트하지 못했습니다. 지금 버전을 그대로 씁니다.", "Could not update. Keeping the current version.")));
                }
            }
        }
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if wp >> 16 == 0 => command(h, (wp & 0xFFFF) as i32),
        WM_DRAWITEM => {
            with(|a| a.draw(&*(lp as *const DRAWITEMSTRUCT)));
            return 1;
        }
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            with(|a| a.paint(dc));
            EndPaint(h, &p);
        }
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if wp as HWND != h && (lp & 0xFFFF) as u32 == HTCLIENT => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_TIMER if wp == CHECK => {
            SetTimer(h, CHECK, 3_600_000, None);
            // 이미 아는 새 판이 있으면 다시 켰을 때도 보이게 한다.
            if with(|a| a.set.update && a.found.is_none() && (a.set.checked != today() || newer(&a.set.noticed, VERSION))).unwrap_or(false) {
                update::check(h, ANSWER, false);
            }
        }
        ANSWER => {
            for a in update::answers() {
                answered(h, a);
            }
        }
        WM_TIMER => {
            with(|a| a.refresh(false));
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(h, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            build();
        }
        // 잠에서 깨면 옛 연결이 끊겨 있으므로 새로 켠다.
        WM_POWERBROADCAST if wp as u32 == PBT_APMRESUMEAUTOMATIC => {
            with(|a| {
                if a.engine.is_some() {
                    a.start();
                }
                a.refresh(true);
            });
        }
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            // 창을 그리느라 올라온 메모리를 윈도에 돌려준다. 다시 열면 필요한 만큼만 올라온다.
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            with(|a| {
                if !a.set.told {
                    a.set.told = true;
                    a.save();
                    a.balloon(t("창을 닫아도 트레이에 남아 있습니다. 완전히 끝내려면 아이콘을 오른쪽 클릭하세요.", "Still running in the tray. Right-click the icon to quit."));
                }
            });
        }
        WM_DESTROY => {
            with(|a| a.tray(NIM_DELETE));
            PostQuitMessage(0);
        }
        TRAY => match lp as u32 {
            WM_LBUTTONUP => show(),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let on = with(|a| a.set.on).unwrap_or(false);
                let items = [(POWER, if on { t("끄기", "Turn off") } else { t("켜기", "Turn on") }, false), (OPEN, t("열기", "Open"), false), (ABOUT, t("정보", "About"), false), (0, "", false), (QUIT, t("끝내기", "Quit"), false)];
                menu(h, &items, None);
            }
            _ => {}
        },
        _ => {
            let (show_msg, bar_msg) = with(|a| (a.show_msg, a.bar_msg)).unwrap_or((0, 0));
            if msg != 0 && msg == show_msg {
                show();
            } else if msg != 0 && msg == bar_msg {
                with(|a| a.tray(NIM_ADD));
            } else {
                return DefWindowProcW(h, msg, wp, lp);
            }
        }
    }
    0
}
