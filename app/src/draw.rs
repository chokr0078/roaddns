//! 화면 그리기. 한 장에 다 그린 뒤 옮겨 깜박이지 않게 하고, 둥근 모양은 가장자리를 섞어 매끈하게 한다.

use dnsapp_core::wide;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

pub const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    r | g << 8 | b << 16
}
/// `a` 에 `b` 를 `n`% 섞는다.
pub fn mix(a: COLORREF, b: COLORREF, n: u32) -> COLORREF {
    let m = |s: u32| ((a >> s & 255) * (100 - n) + (b >> s & 255) * n) / 100;
    rgb(m(0), m(8), m(16))
}
pub const BACK: COLORREF = rgb(22, 24, 31);
pub const CARD: COLORREF = rgb(32, 35, 45);
pub const HOVER: COLORREF = rgb(40, 44, 57);
pub const FIELD: COLORREF = rgb(30, 33, 42);
pub const PRESSED: COLORREF = rgb(48, 53, 69);
pub const TILE: COLORREF = rgb(46, 55, 78);
pub const TEXT: COLORREF = rgb(236, 239, 246);
pub const DIM: COLORREF = rgb(150, 157, 175);
pub const LINE: COLORREF = rgb(49, 53, 67);
pub const OFF: COLORREF = rgb(74, 80, 98);
/// 파스텔 파랑. 위에서 아래로 조금 짙어진다.
pub const ACCENT: COLORREF = rgb(158, 195, 250);
pub const LIGHT: COLORREF = rgb(186, 213, 253);
pub const DEEP: COLORREF = rgb(126, 167, 238);
/// 파스텔 위에 올리는 글자.
pub const INK: COLORREF = rgb(24, 33, 58);
pub const WARN: COLORREF = rgb(246, 190, 130);

/// 윈도 10·11 에 모두 들어 있는 그림 글꼴.
const ICONS: &str = "Segoe MDL2 Assets";

thread_local! {
    static BRUSHES: RefCell<HashMap<u32, usize>> = RefCell::default();
    static FONTS: RefCell<HashMap<(u32, i32, bool, &'static str), usize>> = RefCell::default();
}

pub fn brush(c: COLORREF) -> HBRUSH {
    BRUSHES.with_borrow_mut(|m| *m.entry(c).or_insert_with(|| unsafe { CreateSolidBrush(c) as usize })) as HBRUSH
}

pub fn font(dpi: u32, size: i32, bold: bool) -> HFONT {
    named(dpi, size, bold, "맑은 고딕")
}

fn named(dpi: u32, size: i32, bold: bool, name: &'static str) -> HFONT {
    FONTS.with_borrow_mut(|m| {
        *m.entry((dpi, size, bold, name)).or_insert_with(|| unsafe {
            let h = -(size * dpi as i32 / 72);
            CreateFontW(h, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, wide(name).as_ptr()) as usize
        })
    }) as HFONT
}

pub struct Canvas {
    target: HDC,
    at: (i32, i32),
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    px: *mut u32,
    pub w: i32,
    pub h: i32,
    pub dpi: u32,
}

impl Canvas {
    pub fn new(target: HDC, r: &RECT, dpi: u32, back: COLORREF) -> Canvas {
        unsafe {
            let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
            let mut b: BITMAPINFO = std::mem::zeroed();
            b.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut px = null_mut();
            let dc = CreateCompatibleDC(target);
            let bitmap = CreateDIBSection(target, &b, DIB_RGB_COLORS, &mut px, null_mut(), 0);
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            let c = Canvas { target, at: (r.left, r.top), dc, bitmap, old, px: px as _, w, h, dpi };
            FillRect(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, brush(back));
            c
        }
    }

    pub fn s(&self, v: i32) -> i32 {
        v * self.dpi as i32 / 96
    }

    /// `f` 는 모양의 가장자리까지의 거리(안쪽이 음수, 화소 단위).
    /// 색은 위와 아래 둘이고 그 사이는 고르게 섞는다.
    fn shape(&mut self, r: [f32; 4], (top, bottom): (COLORREF, COLORREF), f: impl Fn(f32, f32) -> f32) {
        if self.px.is_null() {
            return;
        }
        unsafe { GdiFlush() };
        let part = |c: COLORREF| [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f32);
        let (c0, c1) = (part(top), part(bottom));
        let (x0, y0) = ((r[0] as i32 - 1).max(0), (r[1] as i32 - 1).max(0));
        let (x1, y1) = ((r[2] as i32 + 2).min(self.w), (r[3] as i32 + 2).min(self.h));
        for y in y0..y1 {
            let t = ((y as f32 - r[1]) / (r[3] - r[1])).clamp(0.0, 1.0);
            let c: [f32; 3] = std::array::from_fn(|i| c0[i] + (c1[i] - c0[i]) * t);
            for x in x0..x1 {
                let a = (0.5 - f(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if a > 0.0 {
                    let p = unsafe { &mut *self.px.add((y * self.w + x) as usize) };
                    let mut out = 0;
                    for (i, v) in c.iter().enumerate() {
                        let old = (*p >> (i * 8) & 255) as f32;
                        out |= ((old + (*v - old) * a + 0.5) as u32) << (i * 8);
                    }
                    *p = out;
                }
            }
        }
    }

    /// 자리는 모두 96dpi 기준.
    pub fn round(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: COLORREF) {
        self.fade(x, y, w, h, radius, (color, color));
    }

    /// 위아래 색이 다른 둥근 네모.
    pub fn fade(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: (COLORREF, COLORREF)) {
        let k = self.dpi as f32 / 96.0;
        let [x, y, w, h, q] = [x, y, w, h, radius].map(|v| v as f32 * k);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        self.shape([x, y, x + w, y + h], color, move |px, py| {
            let (dx, dy) = ((px - cx).abs() - w / 2.0 + q, (py - cy).abs() - h / 2.0 + q);
            dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - q
        });
    }

    /// 가운데에서 바깥으로 옅어지는 빛.
    pub fn glow(&mut self, cx: i32, cy: i32, radius: i32, color: COLORREF, strength: f32) {
        if self.px.is_null() {
            return;
        }
        unsafe { GdiFlush() };
        let k = self.dpi as f32 / 96.0;
        let [cx, cy, r] = [cx, cy, radius].map(|v| v as f32 * k);
        let c = [color >> 16 & 255, color >> 8 & 255, color & 255];
        for y in ((cy - r) as i32).max(0)..((cy + r) as i32 + 1).min(self.h) {
            for x in ((cx - r) as i32).max(0)..((cx + r) as i32 + 1).min(self.w) {
                let d = 1.0 - (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) / r;
                if d > 0.0 {
                    let a = d * d * strength;
                    // 옅은 색이 띠로 보이지 않게 조금 흩뜨린다.
                    let grain = ((x * 7 + y * 13 + (x ^ y) * 5) & 15) as f32 / 16.0;
                    let p = unsafe { &mut *self.px.add((y * self.w + x) as usize) };
                    let mut out = 0;
                    for (i, v) in c.iter().enumerate() {
                        let old = (*p >> (i * 8) & 255) as f32;
                        out |= ((old + (*v as f32 - old) * a + grain) as u32).min(255) << (i * 8);
                    }
                    *p = out;
                }
            }
        }
    }

    /// 그림 글꼴의 글자 하나를 가운데에 그린다.
    pub fn icon(&self, code: u32, r: [i32; 4], size: i32, color: COLORREF) {
        let s = char::from_u32(code).unwrap_or(' ').to_string();
        self.write(&s, r, named(self.dpi, size, false, ICONS), color, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }

    /// 글이 차지하는 너비(96dpi 기준).
    pub fn width(&self, s: &str, size: i32, bold: bool) -> i32 {
        unsafe {
            let old = SelectObject(self.dc, font(self.dpi, size, bold) as _);
            let mut r: RECT = std::mem::zeroed();
            DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(self.dc, old);
            r.right * 96 / self.dpi as i32 + 1
        }
    }

    /// 전원 표시. 위가 트인 고리와 세로 막대.
    pub fn power(&mut self, cx: i32, cy: i32, radius: i32, thick: i32, color: COLORREF) {
        let k = self.dpi as f32 / 96.0;
        let [cx, cy, r, t] = [cx, cy, radius, thick].map(|v| v as f32 * k);
        let gap = 0.62f32;
        let tip = (r * gap.sin(), -r * gap.cos());
        self.shape([cx - r - t, cy - r - t, cx + r + t, cy + r + t], (color, color), move |px, py| {
            let (x, y) = ((px - cx).abs(), py - cy);
            let ring = if x.atan2(-y) < gap { (x - tip.0).hypot(y - tip.1) } else { (x.hypot(y) - r).abs() };
            let bar = x.hypot(y - y.clamp(-r * 1.08, -r * 0.18));
            ring.min(bar) - t / 2.0
        });
    }

    pub fn text(&self, s: &str, r: [i32; 4], size: i32, bold: bool, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
        self.write(s, r, font(self.dpi, size, bold), color, flags);
    }

    fn write(&self, s: &str, r: [i32; 4], font: HFONT, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
        unsafe {
            let mut r = RECT { left: self.s(r[0]), top: self.s(r[1]), right: self.s(r[0] + r[2]), bottom: self.s(r[1] + r[3]) };
            let old = SelectObject(self.dc, font as _);
            SetTextColor(self.dc, color);
            DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            BitBlt(self.target, self.at.0, self.at.1, self.w, self.h, self.dc, 0, 0, SRCCOPY);
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap as _);
            DeleteDC(self.dc);
        }
    }
}
