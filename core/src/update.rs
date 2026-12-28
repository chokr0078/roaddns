//! 새 판 알아보기. 판마다 `update.txt` 하나에 버전·날짜·파일 지문을 적고 서명한다.
//!
//!   RoadDNS 0.2.0 2027-01-03
//!   <SHA-256> <크기> RoadDNS.exe
//!   …
//!   sig <앞의 글 전체에 한 ECDSA P-256 서명>
//!
//! 이 프로그램은 관리자 권한으로 돈다. 올려 둔 곳이 뚫려도 가짜 파일로 바뀌지 않게, 서명이 맞는 것만 쓴다.

use crate::doh::{check, read_all, Handle};
use crate::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub size: usize,
    pub sha: [u8; 32],
}

fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn sha256(b: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, b.as_ptr(), b.len() as u32, out.as_mut_ptr(), 32) };
    out
}

fn signed(text: &[u8], sig: &[u8; 64], key: &[u8; 64]) -> bool {
    let mut blob = Vec::from(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(key);
    let hash = sha256(text);
    unsafe {
        let mut k = null_mut();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut k, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false;
        }
        let ok = BCryptVerifySignature(k, null(), hash.as_ptr(), 32, sig.as_ptr(), 64, 0) == 0;
        BCryptDestroyKey(k);
        ok
    }
}

/// 서명이 맞고 글이 온전할 때만 돌려준다. `key` 는 열쇠의 공개된 절반(16진수 128자).
pub fn read(text: &str, key: &str) -> Option<Release> {
    let at = text.rfind("sig ")?;
    let (body, sig) = text.split_at(at);
    if !signed(body.as_bytes(), &hex(sig[4..].trim())?, &hex(key.trim())?) {
        return None;
    }
    let mut lines = body.lines();
    let mut head = lines.next()?.split(' ');
    if head.next()? != "RoadDNS" {
        return None;
    }
    let (version, date) = (head.next()?.to_string(), head.next()?.to_string());
    parts(&version)?;
    let files = lines
        .map(|l| {
            let mut w = l.splitn(3, ' ');
            Some(File { sha: hex(w.next()?)?, size: w.next()?.parse().ok()?, name: w.next()?.to_string() })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Release { version, date, files })
}

fn parts(v: &str) -> Option<[u32; 3]> {
    let mut p = v.split('.').map(|x| x.parse().ok());
    let out = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(out)
}

/// `a` 가 `b` 보다 새 판인가. 읽을 수 없으면 아니라고 본다.
pub fn newer(a: &str, b: &str) -> bool {
    matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b)
}

/// HTTPS 로 파일 하나를 받는다. 실패하면 HTTP 상태나 윈도 오류 번호.
pub fn get(host: &str, path: &str, limit: usize) -> Result<Vec<u8>, u32> {
    unsafe {
        // 보내는 이름에는 버전도 넣지 않는다.
        let session = Handle(WinHttpOpen(wide("RoadDNS").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        check(!session.0.is_null() as i32)?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 15000);
        let tls = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, &tls as *const u32 as _, 4);
        let connect = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
        check(!connect.0.is_null() as i32)?;
        let request = Handle(WinHttpOpenRequest(connect.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        check(!request.0.is_null() as i32)?;
        let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as _, 4);
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        read_all(&request, limit)
    }
}
