//! 드라이버 없이 시험할 수 있는 핵심 — 패킷 읽기·나누기, ClientHello, DNS, 목록, 설정, DoH, 처리 흐름, 새 판 확인.
pub mod dns;
pub mod doh;
pub mod engine;
pub mod hello;
pub mod packet;
pub mod quic;
pub mod rules;
pub mod settings;
pub mod update;

/// 끝에 0 을 붙인 UTF-16.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
