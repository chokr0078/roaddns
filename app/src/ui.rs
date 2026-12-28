//! 어두운 대화 상자 — 알림, 사이트 목록 고치기, 프로그램 정보.

use crate::draw::*;
use crate::lang::{name, t};
use dnsapp_core::rules::{pretty, List};
use dnsapp_core::wide;
use std::cell::Cell;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

pub fn dpi(h: HWND) -> u32 {
    unsafe {
        match if h.is_null() { 0 } else { GetDpiForWindow(h) } {
            0 => GetDpiForSystem(),
            d => d,
        }
    }
}

pub fn icon(id: usize, size: i32) -> HICON {
    unsafe { LoadImageW(instance(), id as _, IMAGE_ICON, size, size, LR_SHARED) as HICON }
}

pub fn dark_title(h: HWND) {
    let on: i32 = 1;
    unsafe {
        DwmSetWindowAttribute(h, 20, &on as *const _ as _, 4);
        // 윈도 11 은 제목 표시줄도 창과 같은 색으로 칠할 수 있다. 윈도 10 은 그냥 지나간다.
        DwmSetWindowAttribute(h, 35, &BACK as *const _ as _, 4);
    }
}

thread_local! {
    static OVER: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// 마우스가 올라가 있는 단추인가.
pub fn hovered(h: HWND) -> bool {
    OVER.get() == h
}

/// 단추에 마우스가 올라가고 나갈 때 다시 그리게 한다.
pub fn hover(h: HWND) {
    unsafe { SetWindowSubclass(h, Some(watch), 1, 0) };
}

unsafe extern "system" fn watch(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    match msg {
        WM_MOUSEMOVE if !hovered(h) => {
            OVER.set(h);
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            InvalidateRect(h, null(), 0);
        }
        WM_MOUSELEAVE => {
            OVER.set(null_mut());
            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// 대화 상자의 둥근 단추와 목록 상자의 한 줄.
unsafe fn draw(owner: HWND, d: &DRAWITEMSTRUCT) {
    let mut c = Canvas::new(d.hDC, &d.rcItem, dpi(owner), if d.CtlType == ODT_LISTBOX { FIELD } else { BACK });
    let (w, h) = (c.w * 96 / c.dpi as i32, c.h * 96 / c.dpi as i32);
    let (down, one) = (d.itemState & ODS_SELECTED != 0, DT_SINGLELINE | DT_VCENTER);
    if d.CtlType == ODT_LISTBOX {
        if d.itemID == u32::MAX {
            return;
        }
        let mut b = vec![0u16; SendMessageW(d.hwndItem, LB_GETTEXTLEN, d.itemID as usize, 0).max(0) as usize + 1];
        SendMessageW(d.hwndItem, LB_GETTEXT, d.itemID as usize, b.as_mut_ptr() as isize);
        if down {
            c.round(3, 1, w - 6, h - 2, 6, TILE);
        }
        c.text(&String::from_utf16_lossy(&b[..b.len() - 1]), [12, 0, w - 16, h], 10, false, if down { LIGHT } else { TEXT }, one);
        return;
    }
    let mut b = [0u16; 128];
    let n = GetWindowTextW(d.hwndItem, b.as_mut_ptr(), 128);
    let main = [IDOK, ADD].contains(&(d.CtlID as i32));
    let over = hovered(d.hwndItem);
    if d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0 {
        c.round(0, 0, w, h, 8, TEXT);
        c.round(1, 1, w - 2, h - 2, 7, BACK);
    }
    let color = match (main, down, over) {
        (true, true, _) => (DEEP, DEEP),
        (true, _, true) => (rgb(200, 222, 255), ACCENT),
        (true, ..) => (LIGHT, DEEP),
        (_, true, _) => (PRESSED, PRESSED),
        (_, _, true) => (OFF, OFF),
        _ => (TILE, TILE),
    };
    c.fade(2, 2, w - 4, h - 4, 7, color);
    c.text(&String::from_utf16_lossy(&b[..n as usize]), [0, 0, w, h], 10, main, if main { INK } else { TEXT }, one | DT_CENTER);
}

fn class_name() -> Vec<u16> {
    wide("DnsAppDialog")
}

/// 메뉴와 스크롤 막대는 uxtheme 의 이름 없는 함수로만 어둡게 바꿀 수 있다.
pub fn init() {
    unsafe {
        let c = INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_STANDARD_CLASSES };
        InitCommonControlsEx(&c);
        let ux = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if let Some(f) = GetProcAddress(ux, 135 as _) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(2);
        }
        let name = class_name();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: instance(),
            hIcon: icon(1, 32),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush(BACK),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&class);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pressed = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Cell<i32>;
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let back = if msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX { FIELD } else { BACK };
            SetTextColor(wp as HDC, TEXT);
            SetBkColor(wp as HDC, back);
            brush(back) as LRESULT
        }
        WM_DRAWITEM => {
            draw(h, &*(lp as *const DRAWITEMSTRUCT));
            1
        }
        WM_COMMAND if !pressed.is_null() && wp >> 16 == 0 => {
            (*pressed).set((wp & 0xFFFF) as i32);
            0
        }
        WM_CLOSE if !pressed.is_null() => {
            (*pressed).set(IDCANCEL);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

struct Dialog {
    h: HWND,
    owner: HWND,
    pressed: Box<Cell<i32>>,
    /// 이 칸에서 엔터나 Delete 를 누르면 단추를 누른 것으로 본다.
    enter: Cell<(HWND, i32)>,
    delete: Cell<(HWND, i32)>,
}

const WIDTH: i32 = 440;
const PAD: i32 = 20;

impl Dialog {
    fn new(owner: HWND, title: &str) -> Dialog {
        unsafe {
            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
            let h = CreateWindowExW(WS_EX_DLGMODALFRAME, class_name().as_ptr(), wide(title).as_ptr(), style, 0, 0, 10, 10, owner, null_mut(), instance(), null());
            let pressed = Box::new(Cell::new(0));
            SetWindowLongPtrW(h, GWLP_USERDATA, &*pressed as *const Cell<i32> as isize);
            dark_title(h);
            Dialog { h, owner, pressed, enter: Cell::new((null_mut(), 0)), delete: Cell::new((null_mut(), 0)) }
        }
    }

    fn child(&self, class: &str, text: &str, style: u32, id: i32, r: [i32; 4]) -> HWND {
        unsafe {
            let d = dpi(self.h) as i32;
            let [x, y, w, h] = r.map(|v| v * d / 96);
            let c = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, x, y, w, h, self.h, id as isize as HMENU, instance(), null());
            SendMessageW(c, WM_SETFONT, font(d as u32, 10, false) as usize, 1);
            SetWindowTheme(c, wide("DarkMode_Explorer").as_ptr(), null());
            c
        }
    }

    fn button(&self, text: &str, id: i32, r: [i32; 4]) -> HWND {
        let b = self.child("BUTTON", text, WS_TABSTOP | BS_OWNERDRAW as u32, id, r);
        hover(b);
        b
    }

    /// 글을 놓고 아래쪽 위치를 돌려준다.
    fn text(&self, s: &str, y: i32) -> i32 {
        unsafe {
            let d = dpi(self.h) as i32;
            let dc = GetDC(self.h);
            let old = SelectObject(dc, font(d as u32, 10, false) as _);
            let mut r = RECT { left: 0, top: 0, right: (WIDTH - PAD * 2) * d / 96, bottom: 0 };
            DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
            SelectObject(dc, old);
            ReleaseDC(self.h, dc);
            let h = r.bottom * 96 / d + 3;
            self.child("STATIC", s, 0x80 | 0x2000, -1, [PAD, y, WIDTH - PAD * 2, h]);
            y + h
        }
    }

    /// 오른쪽 아래에 단추를 놓고 창을 보인다. `IDOK` 가 기본 단추.
    /// `IMPORT` 는 왼쪽 끝에 따로 둔다.
    fn show(&self, y: i32, buttons: &[(&str, i32)], focus: HWND) {
        let width = |s: &str| (s.chars().map(|c| if c.is_ascii() { 8 } else { 14 }).sum::<i32>() + 32).max(84);
        let mut x = WIDTH - PAD - buttons.iter().filter(|b| b.1 != IMPORT).map(|b| width(b.0) + 8).sum::<i32>() + 8;
        let mut first = focus;
        for (s, id) in buttons {
            let b = self.button(s, *id, [if *id == IMPORT { PAD } else { x }, y, width(s), 32]);
            if first.is_null() {
                first = b;
            }
            if *id != IMPORT {
                x += width(s) + 8;
            }
        }
        unsafe {
            let d = dpi(self.h);
            let k = d as i32;
            let mut r = RECT { left: 0, top: 0, right: WIDTH * k / 96, bottom: (y + 32 + PAD) * k / 96 };
            AdjustWindowRectExForDpi(&mut r, GetWindowLongW(self.h, GWL_STYLE) as u32, 0, WS_EX_DLGMODALFRAME, d);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let mut a: RECT = std::mem::zeroed();
            if IsWindowVisible(self.owner) != 0 && IsIconic(self.owner) == 0 {
                GetWindowRect(self.owner, &mut a);
            } else {
                SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut a as *mut _ as _, 0);
            }
            let (x, y) = (a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2);
            SetWindowPos(self.h, null_mut(), x.max(0), y.max(0), w, h, SWP_NOZORDER);
            EnableWindow(self.owner, 0);
            if crate::startup::test_folder().is_some() {
                ShowWindow(self.h, SW_SHOWNOACTIVATE);
                return;
            }
            ShowWindow(self.h, SW_SHOW);
            SetForegroundWindow(self.h);
            SetFocus(first);
        }
    }

    fn wait(&self) -> i32 {
        unsafe {
            loop {
                match self.pressed.replace(0) {
                    0 => {}
                    id => return id,
                }
                let mut m: MSG = std::mem::zeroed();
                if GetMessageW(&mut m, null_mut(), 0, 0) <= 0 {
                    PostQuitMessage(m.wParam as i32);
                    return IDCANCEL;
                }
                if m.message == WM_KEYDOWN {
                    let (enter, delete) = (self.enter.get(), self.delete.get());
                    if m.wParam == VK_RETURN as usize && m.hwnd == enter.0 && GetWindowTextLengthW(m.hwnd) > 0 {
                        return enter.1;
                    }
                    if m.wParam == VK_DELETE as usize && m.hwnd == delete.0 {
                        return delete.1;
                    }
                }
                if IsDialogMessageW(self.h, &m) == 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            // 주인 창을 먼저 살려야 다른 프로그램이 앞으로 나오지 않는다.
            EnableWindow(self.owner, 1);
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
        }
    }
}

/// 첫 단추를 눌렀으면 참.
pub fn ask(owner: HWND, text: &str, buttons: &[&str]) -> bool {
    let d = Dialog::new(owner, name());
    let y = d.text(text, PAD);
    let list: Vec<(&str, i32)> = buttons.iter().zip([IDOK, IDCANCEL]).map(|(s, i)| (*s, i)).collect();
    d.show(y + 18, &list, null_mut());
    d.wait() == IDOK
}

pub fn tell(owner: HWND, text: &str) {
    ask(owner, text, &[t("확인", "OK")]);
}

const EDIT: i32 = 400;
const IMPORT: i32 = 401;
const ADD: i32 = 402;
const REMOVE: i32 = 403;
const LIST: i32 = 404;
const DAILY: i32 = 405;
const ERASE: i32 = 406;

/// 목록 상자에 다시 채운다. 새로 넣은 것이 보이게 맨 아래로 내린다.
fn fill(b: HWND, l: &List, end: bool) {
    unsafe {
        let top = SendMessageW(b, LB_GETTOPINDEX, 0, 0);
        SendMessageW(b, WM_SETREDRAW, 0, 0);
        SendMessageW(b, LB_RESETCONTENT, 0, 0);
        for s in l.iter() {
            SendMessageW(b, LB_ADDSTRING, 0, wide(pretty(s)).as_ptr() as isize);
        }
        SendMessageW(b, LB_SETTOPINDEX, if end { l.len().saturating_sub(1) } else { top as usize }, 0);
        SendMessageW(b, WM_SETREDRAW, 1, 0);
        InvalidateRect(b, null(), 1);
    }
}

/// 사이트를 넣고 빼는 창. `import` 는 가져올 수 있는 시크릿DNS 목록 파일.
pub fn edit_list(owner: HWND, title: &str, list: &List, import: Option<&Path>) -> Option<List> {
    let mut l = list.clone();
    let d = Dialog::new(owner, title);
    let hint = t(
        "사이트 주소를 적고 「추가」를 누르세요. naver.com을 넣으면 mail.naver.com처럼 그 아래 주소도 모두 해당합니다.",
        "Type a site and press Add. example.com also covers everything under it, such as mail.example.com.",
    );
    let y = d.text(hint, PAD) + 10;
    let e = d.child("EDIT", "", WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32, EDIT, [PAD, y + 2, WIDTH - PAD * 2 - 92, 26]);
    unsafe { SendMessageW(e, EM_SETCUEBANNER, 1, wide(t("예: naver.com", "e.g. example.com")).as_ptr() as isize) };
    d.button(t("추가", "Add"), ADD, [WIDTH - PAD - 84, y, 84, 30]);
    let y = y + 40;
    let style = WS_TABSTOP | WS_BORDER | WS_VSCROLL | (LBS_EXTENDEDSEL | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32;
    let b = d.child("LISTBOX", "", style, LIST, [PAD, y, WIDTH - PAD * 2, 190]);
    unsafe { SendMessageW(b, LB_SETITEMHEIGHT, 0, (27 * dpi(d.h) / 96) as isize) };
    fill(b, &l, false);
    let y = y + 198;
    d.button(t("고른 사이트 빼기", "Remove selected"), REMOVE, [WIDTH - PAD - 150, y, 150, 30]);
    if import.is_some() {
        d.button(t("시크릿DNS에서 가져오기", "Import from SecretDNS"), IMPORT, [PAD, y, 200, 30]);
    }
    d.enter.set((e, ADD));
    d.delete.set((b, REMOVE));
    d.show(y + 50, &[(t("저장", "Save"), IDOK), (t("취소", "Cancel"), IDCANCEL)], e);
    let added = |l: &mut List| {
        let s = text_of(e);
        if s.trim().is_empty() {
            return true;
        }
        let ok = !List::parse(&s).is_empty();
        if ok {
            l.add(&s);
            fill(b, l, true);
            unsafe { SetWindowTextW(e, wide("").as_ptr()) };
        } else {
            tell(d.h, t("사이트 주소가 아닙니다. naver.com처럼 적어 주세요.", "That is not a site address. Type it like example.com."));
        }
        ok
    };
    loop {
        match d.wait() {
            // 적어 놓고 「추가」를 누르지 않은 것도 넣는다.
            IDOK => {
                if added(&mut l) {
                    return Some(l);
                }
            }
            IDCANCEL => return None,
            ADD => drop(added(&mut l)),
            REMOVE => {
                let mut at = vec![0i32; l.len()];
                let n = unsafe { SendMessageW(b, LB_GETSELITEMS, at.len(), at.as_mut_ptr() as isize) };
                if n > 0 {
                    l.remove(&at[..n as usize].iter().map(|i| *i as usize).collect::<Vec<_>>());
                    fill(b, &l, false);
                }
            }
            IMPORT => {
                let Some(file) = import.and_then(|p| std::fs::read(p).ok()) else { continue };
                let n = l.add(&String::from_utf8_lossy(&file));
                fill(b, &l, true);
                let s = match (crate::lang::english(), n) {
                    (false, 0) => "새로 가져올 사이트가 없습니다.".into(),
                    (true, 0) => "Nothing new to import.".into(),
                    (false, _) => format!("{n}곳을 넣었습니다. 「저장」을 눌러야 적용됩니다."),
                    (true, _) => format!("Added {n} site(s). Press Save to keep them."),
                };
                tell(d.h, &s);
            }
            _ => {}
        }
    }
}

pub struct About {
    pub daily: bool,
    pub check: bool,
    pub erase: bool,
}

/// 프로그램 정보. 라이선스를 그대로 보여 준다.
pub fn about(owner: HWND, daily: bool, checked: &str) -> About {
    let d = Dialog::new(owner, t("정보", "About"));
    let mark = d.child("STATIC", "", 0x3 | 0x40, -1, [PAD, PAD, 48, 48]);
    let head = d.child("STATIC", name(), 0x80, -1, [PAD + 62, PAD - 1, 300, 28]);
    d.child("STATIC", &format!("{} ({})", crate::name::VERSION, crate::name::DATE), 0x80, -1, [PAD + 62, PAD + 27, 300, 22]);
    unsafe {
        let k = dpi(d.h);
        SendMessageW(mark, STM_SETICON, icon(1, 48 * k as i32 / 96) as usize, 0);
        SendMessageW(head, WM_SETFONT, font(k, 14, true) as usize, 1);
    }
    let s = t("만든 사람: 조경래\r\n광고와 제휴 프로그램이 없고 사용 기록을 모으지 않습니다.", "By Cho Kyoung Rae\r\nNo ads, no bundled software, no usage data.");
    let y = d.text(s, PAD + 62) + 12;
    let text = format!(
        "{}\r\n----------------\r\n\r\nWinDivert 2.2.2 — basil00\r\nhttps://github.com/basil00/WinDivert\r\n{}\r\n",
        // 문단 안의 줄바꿈은 창 너비에 맞게 풀어 둔다.
        include_str!("../../LICENSE").replace("\r\n", "\n").trim().replace("\n\n", "\r").replace('\n', " ").replace('\r', "\r\n\r\n") + "\r\n",
        t(
            "LGPLv3 또는 GPLv2. 고치지 않고 따로 된 파일로 함께 넣었습니다. 전문은 같은 폴더의 WinDivert-LICENSE.txt에 있습니다.",
            "LGPLv3 or GPLv2, included unmodified as separate files. The full text is in WinDivert-LICENSE.txt in the same folder.",
        )
    );
    let style = WS_TABSTOP | WS_BORDER | WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32;
    d.child("EDIT", &text, style, EDIT, [PAD, y, WIDTH - PAD * 2, 190]);
    let y = y + 200;
    let c = d.child("BUTTON", t("하루에 한 번 새 버전 확인(깃허브에 접속합니다)", "Check for a new version once a day (connects to GitHub)"), WS_TABSTOP | BS_AUTOCHECKBOX as u32, DAILY, [PAD, y, WIDTH - PAD * 2, 24]);
    let y = y + 26;
    unsafe {
        // 어두운 모양을 입히면 글자가 검게 나온다.
        SetWindowTheme(c, wide(" ").as_ptr(), wide(" ").as_ptr());
        SendMessageW(c, BM_SETCHECK, daily as usize, 0);
    }
    let y = if checked.is_empty() { y } else { d.text(&format!("{} {checked}", t("마지막으로 확인한 날:", "Last checked:")), y) };
    let close = (t("닫기", "Close"), IDOK);
    d.button(t("프로그램 지우기", "Uninstall"), ERASE, [PAD + 126, y + 16, 134, 32]);
    d.show(y + 16, &[(t("새 버전 확인", "Check now"), IMPORT), close], null_mut());
    loop {
        match d.wait() {
            0 | DAILY => {}
            id => return About { daily: unsafe { SendMessageW(c, BM_GETCHECK, 0, 0) } == 1, check: id == IMPORT, erase: id == ERASE },
        }
    }
}

fn text_of(h: HWND) -> String {
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
}
