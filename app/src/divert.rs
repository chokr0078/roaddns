//! WinDivert 드라이버와 주고받는다. DLL 은 켤 때 실행 파일 옆에서 불러온다.
//!
//! 드라이버는 손잡이가 열려 있는 동안만 패킷을 넘겨준다. 프로그램이 갑자기 죽으면 윈도가 손잡이를 닫고,
//! 그 순간부터 모든 패킷이 평소대로 지나간다. 되돌려 놓을 설정이 없다.

use crate::lang::t;
use dnsapp_core::engine::{Addr, Wire};
use dnsapp_core::wide;
use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{GetLastError, HMODULE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::System::Services::*;

type Handle = *mut c_void;
type Open = unsafe extern "C" fn(*const i8, i32, i16, u64) -> Handle;
type Recv = unsafe extern "C" fn(Handle, *mut u8, u32, *mut u32, *mut Addr) -> i32;
type Send_ = unsafe extern "C" fn(Handle, *const u8, u32, *mut u32, *const Addr) -> i32;
type Shut = unsafe extern "C" fn(Handle, i32) -> i32;
type Close = unsafe extern "C" fn(Handle) -> i32;

pub const DLL: &str = "WinDivert.dll";
pub const SYS: &str = "WinDivert64.sys";

struct Divert {
    handle: Handle,
    recv: Recv,
    send: Send_,
    shut: Shut,
    close: Close,
}
unsafe impl Send for Divert {}
unsafe impl Sync for Divert {}

unsafe fn find<T: Copy>(m: HMODULE, name: &std::ffi::CStr) -> Result<T, String> {
    let f = GetProcAddress(m, name.as_ptr() as _).ok_or_else(|| missing(DLL))?;
    Ok(std::mem::transmute_copy(&f))
}

fn missing(file: &str) -> String {
    format!("{file} {}", t("파일이 실행 파일 옆에 없거나 맞지 않습니다.", "is missing next to the program, or does not match."))
}

pub fn open(folder: &Path, filter: &str) -> Result<Arc<dyn Wire>, String> {
    for f in [DLL, SYS] {
        if !folder.join(f).is_file() {
            return Err(missing(f));
        }
    }
    unsafe {
        // 한 번 불러온 DLL 은 끝날 때까지 둔다. 이 DLL 이 쓰는 다른 DLL 은 윈도 폴더에서만 찾는다 — 내려받기 폴더에 섞인 가짜를 부르지 않게.
        let m = LoadLibraryExW(wide(folder.join(DLL)).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if m.is_null() {
            return Err(missing(DLL));
        }
        let open: Open = find(m, c"WinDivertOpen")?;
        let (recv, send, shut, close) = (find(m, c"WinDivertRecv")?, find(m, c"WinDivertSend")?, find(m, c"WinDivertShutdown")?, find(m, c"WinDivertClose")?);
        settle();
        let filter = CString::new(filter).unwrap();
        let handle = open(filter.as_ptr(), 0, 0, 0);
        if handle == INVALID_HANDLE_VALUE {
            return Err(explain(GetLastError()));
        }
        Ok(Arc::new(Divert { handle, recv, send, shut, close }))
    }
}

fn explain(code: u32) -> String {
    let s = match code {
        2 => return missing(SYS),
        5 => t("관리자 권한이 필요합니다.", "Administrator rights are required."),
        577 | 1275 => t("윈도의 드라이버 정책이나 백신이 WinDivert를 막았습니다.", "Windows driver policy or an antivirus blocked WinDivert."),
        1058 | 1060 | 1072 => t("드라이버를 정리하는 중입니다. PC를 다시 켠 뒤 해 보세요.", "The driver is being removed. Restart the PC and try again."),
        654 => t("다른 프로그램이 옛 판의 WinDivert를 쓰고 있습니다.", "Another program is using an older WinDivert."),
        1753 => t("윈도 방화벽 서비스(BFE)가 꺼져 있습니다.", "The Base Filtering Engine service is off."),
        _ => t("드라이버를 열지 못했습니다.", "Could not open the driver."),
    };
    format!("{s} ({code})")
}

impl Wire for Divert {
    fn recv(&self, b: &mut [u8]) -> Option<(usize, Addr)> {
        let mut errors = 0;
        loop {
            let (mut n, mut a) = (0u32, Addr::new(false));
            if unsafe { (self.recv)(self.handle, b.as_mut_ptr(), b.len() as u32, &mut n, &mut a) } != 0 {
                return Some((n as usize, a));
            }
            // 232 는 받기를 끝낸 것, 122 는 너무 큰 패킷 하나.
            errors += 1;
            if unsafe { GetLastError() } != 122 || errors > 100 {
                return None;
            }
        }
    }
    fn send(&self, p: &[u8], a: &Addr) {
        unsafe { (self.send)(self.handle, p.as_ptr(), p.len() as u32, null_mut(), a) };
    }
    fn close(&self) {
        unsafe { (self.shut)(self.handle, 1) };
    }
}

impl Drop for Divert {
    fn drop(&mut self) {
        unsafe { (self.close)(self.handle) };
    }
}

/// 다른 프로그램이 드라이버를 올리거나 내리는 중이면 끝날 때까지 기다린다. WinDivert 2.2 는 올라가는 도중에
/// 다른 프로그램이 함께 열면 윈도가 멈출 수 있다(basil00/WinDivert 이슈 408).
unsafe fn settle() {
    let m = OpenSCManagerW(null_mut(), null_mut(), SC_MANAGER_CONNECT);
    if m.is_null() {
        return;
    }
    for _ in 0..50 {
        let s = OpenServiceW(m, wide("WinDivert").as_ptr(), SERVICE_QUERY_STATUS);
        if s.is_null() {
            break;
        }
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        QueryServiceStatus(s, &mut st);
        CloseServiceHandle(s);
        if !matches!(st.dwCurrentState, SERVICE_START_PENDING | SERVICE_STOP_PENDING) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    CloseServiceHandle(m);
}

/// 우리 폴더의 드라이버가 올라가 있으면 내린다. 다른 프로그램이 올린 것은 건드리지 않는다.
pub fn unload(folder: &Path) {
    unsafe {
        let m = OpenSCManagerW(null_mut(), null_mut(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return;
        }
        let s = OpenServiceW(m, wide("WinDivert").as_ptr(), SERVICE_QUERY_CONFIG | SERVICE_STOP);
        if !s.is_null() {
            let mut b = [0u64; 1024];
            let mut n = 0;
            if QueryServiceConfigW(s, b.as_mut_ptr() as _, 8192, &mut n) != 0 {
                let c = &*(b.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                let len = (0..).take_while(|i| *c.lpBinaryPathName.add(*i) != 0).count();
                let path = String::from_utf16_lossy(std::slice::from_raw_parts(c.lpBinaryPathName, len));
                let ours = folder.join(SYS).to_string_lossy().to_lowercase();
                if path.to_lowercase().trim_start_matches(r"\??\") == ours {
                    let mut st: SERVICE_STATUS = std::mem::zeroed();
                    ControlService(s, SERVICE_CONTROL_STOP, &mut st);
                }
            }
            CloseServiceHandle(s);
        }
        CloseServiceHandle(m);
    }
}

/// 시험할 때 쓰는 가짜. 아무것도 받지 않는다.
#[derive(Default)]
pub struct Nothing(std::sync::Mutex<bool>, std::sync::Condvar);

impl Wire for Nothing {
    fn recv(&self, _: &mut [u8]) -> Option<(usize, Addr)> {
        let mut done = self.0.lock().unwrap();
        while !*done {
            done = self.1.wait(done).unwrap();
        }
        None
    }
    fn send(&self, _: &[u8], _: &Addr) {}
    fn close(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
}
