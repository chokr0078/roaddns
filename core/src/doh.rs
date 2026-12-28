//! 암호화 DNS(DoH). 윈도에 든 WinHTTP 를 쓴다.
//!
//! 서버를 이름이 아니라 주소로 부른다 — 이름으로 부르면 그 이름을 찾느라 다시 DNS 가 필요해 서로 기다리게 된다.
//! 인증서에 이 주소가 적혀 있어 가짜 서버는 그대로 걸러진다.

use crate::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

pub struct Provider {
    pub id: &'static str,
    pub ko: &'static str,
    pub en: &'static str,
    pub hosts: [&'static str; 2],
}

pub const PROVIDERS: [Provider; 4] = [
    Provider { id: "cloudflare", ko: "클라우드플레어", en: "Cloudflare", hosts: ["1.1.1.1", "1.0.0.1"] },
    Provider { id: "google", ko: "구글", en: "Google", hosts: ["8.8.8.8", "8.8.4.4"] },
    Provider { id: "quad9", ko: "쿼드9", en: "Quad9", hosts: ["9.9.9.9", "149.112.112.112"] },
    Provider { id: "adguard", ko: "애드가드", en: "AdGuard", hosts: ["94.140.14.14", "94.140.15.15"] },
];

/// 묻는 글을 보내고 답을 받는 곳. 시험에서는 가짜로 바꾼다.
pub trait Resolver: Send + Sync {
    fn query(&self, message: &[u8]) -> Result<Vec<u8>, u32>;
}

pub(crate) struct Handle(pub(crate) *mut c_void);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// 연결 하나. 여러 스레드가 함께 쓰고, HTTP/2 면 한 연결로 같이 나간다.
struct Link {
    connect: Handle,
    _session: Handle,
}

pub struct Doh {
    hosts: [&'static str; 2],
    state: Mutex<(usize, Option<Arc<Link>>)>,
}

impl Doh {
    pub fn new(provider: usize) -> Doh {
        Doh { hosts: PROVIDERS[provider].hosts, state: Mutex::new((0, None)) }
    }

    fn link(&self) -> Result<Arc<Link>, u32> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = &s.1 {
            return Ok(l.clone());
        }
        let l = Arc::new(open(self.hosts[s.0 % 2])?);
        s.1 = Some(l.clone());
        Ok(l)
    }

    /// 실패한 연결은 버리고 다음에는 다른 주소로 새로 연결한다.
    fn drop_link(&self, bad: &Arc<Link>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.1.as_ref().is_some_and(|l| Arc::ptr_eq(l, bad)) {
            s.0 += 1;
            s.1 = None;
        }
    }
}

impl Resolver for Doh {
    fn query(&self, message: &[u8]) -> Result<Vec<u8>, u32> {
        let link = self.link()?;
        let r = unsafe { post(&link, message) };
        if r.is_err() {
            self.drop_link(&link);
        }
        r
    }
}

pub(crate) fn check(ok: i32) -> Result<(), u32> {
    if ok != 0 { Ok(()) } else { Err(unsafe { GetLastError() }.max(1)) }
}

fn open(host: &str) -> Result<Link, u32> {
    unsafe {
        let session = Handle(WinHttpOpen(null(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0));
        check(!session.0.is_null() as i32)?;
        WinHttpSetTimeouts(session.0, 2000, 2000, 2000, 2500);
        let http2 = WINHTTP_PROTOCOL_FLAG_HTTP2;
        // 옛 윈도 10 은 HTTP/2 를 모른다. 그때는 1.1 로 간다.
        WinHttpSetOption(session.0, WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, &http2 as *const u32 as _, 4);
        let tls = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, &tls as *const u32 as _, 4);
        let connect = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
        check(!connect.0.is_null() as i32)?;
        Ok(Link { connect, _session: session })
    }
}

unsafe fn post(link: &Link, message: &[u8]) -> Result<Vec<u8>, u32> {
    let request = Handle(WinHttpOpenRequest(
        link.connect.0,
        wide("POST").as_ptr(),
        wide("/dns-query").as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ));
    check(!request.0.is_null() as i32)?;
    let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
    WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as _, 4);
    let heads = wide("Content-Type: application/dns-message\r\nAccept: application/dns-message");
    // 번호는 0 으로 보낸다. 돌아온 답에는 부른 쪽이 원래 번호를 적는다.
    let mut body = message.to_vec();
    body[..2].fill(0);
    let n = body.len() as u32;
    check(WinHttpSendRequest(request.0, heads.as_ptr(), u32::MAX, body.as_ptr() as _, n, n, 0))?;
    read_all(&request, 65535)
}

/// 보낸 요청의 답을 끝까지 읽는다.
pub(crate) unsafe fn read_all(request: &Handle, limit: usize) -> Result<Vec<u8>, u32> {
    check(WinHttpReceiveResponse(request.0, null_mut()))?;
    let (mut code, mut size) = (0u32, 4u32);
    let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    check(WinHttpQueryHeaders(request.0, what, null(), &mut code as *mut u32 as _, &mut size, null_mut()))?;
    if code != 200 {
        return Err(code);
    }
    let mut out = Vec::new();
    let mut part = [0u8; 8192];
    loop {
        let mut got = 0u32;
        check(WinHttpReadData(request.0, part.as_mut_ptr() as _, part.len() as u32, &mut got))?;
        if got == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&part[..got as usize]);
        if out.len() > limit {
            return Err(1);
        }
    }
}
