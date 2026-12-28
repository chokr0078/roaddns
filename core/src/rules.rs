//! 어느 사이트에 적용할지. 「naver.com」을 적으면 그 아래 주소도 모두 해당한다.

use crate::wide;
use std::collections::HashSet;
use std::net::IpAddr;
use windows_sys::Win32::Globalization::{IdnToAscii, IdnToUnicode};

#[derive(Clone, Default, Debug)]
pub struct Rules {
    /// 참이면 `sites` 에 적은 곳에만 적용한다.
    pub only: bool,
    pub sites: List,
    pub except: List,
}

impl Rules {
    pub fn applies(&self, host: &str) -> bool {
        (!self.only || self.sites.has(host)) && !self.except.has(host)
    }
}

/// 차례를 지키는 사이트 목록.
#[derive(Clone, Default, Debug)]
pub struct List {
    order: Vec<String>,
    set: HashSet<String>,
}

impl List {
    /// 한 줄에 하나씩 적은 글. `#` 뒤는 설명으로 보고, 붙여 넣은 주소(`https://…/…`)도 받는다.
    pub fn parse(text: &str) -> List {
        let mut l = List::default();
        l.add(text);
        l
    }

    /// 새로 들어간 개수를 돌려준다.
    pub fn add(&mut self, text: &str) -> usize {
        let before = self.order.len();
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}').split('#').next().unwrap_or("");
            for word in line.split([' ', '\t', ',', ';']) {
                if let Some(h) = host(word) {
                    if self.set.insert(h.clone()) {
                        self.order.push(h);
                    }
                }
            }
        }
        self.order.len() - before
    }

    /// 적은 차례의 번호로 뺀다.
    pub fn remove(&mut self, which: &[usize]) {
        for i in which {
            if let Some(s) = self.order.get(*i) {
                self.set.remove(s);
            }
        }
        self.order.retain(|s| self.set.contains(s));
    }

    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.order.iter()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn text(&self) -> String {
        self.order.iter().map(|s| format!("{s}\r\n")).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        let mut rest = name.trim_end_matches('.');
        loop {
            if self.set.contains(rest) {
                return true;
            }
            match rest.split_once('.') {
                Some((_, r)) => rest = r,
                None => return false,
            }
        }
    }
}

/// 적은 말에서 사이트 이름만 뽑는다. 한글 주소는 인터넷에서 쓰는 형태(xn--)로 바꾼다.
pub fn host(word: &str) -> Option<String> {
    let s = word.trim();
    let s = s.split_once("://").map_or(s, |x| x.1);
    let s = s.split(['/', '?', ':']).next()?;
    let s = s.trim_start_matches("*.").trim_matches('.');
    if s.is_empty() || s.len() > 253 {
        return None;
    }
    let s = if s.is_ascii() { s.to_ascii_lowercase() } else { puny(&s.to_lowercase())? };
    let good = s.split('.').all(|p| !p.is_empty() && p.len() < 64 && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
    // 점이 없는 낱말과 숫자 주소는 사이트 이름이 아니다.
    (good && s.contains('.') && s.parse::<IpAddr>().is_err()).then_some(s)
}

fn puny(s: &str) -> Option<String> {
    let w = wide(s);
    let mut b = [0u16; 256];
    let n = unsafe { IdnToAscii(0, w.as_ptr(), w.len() as i32, b.as_mut_ptr(), b.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]).to_ascii_lowercase())
}

/// 화면에 보일 이름. `xn--` 로 시작하는 마디를 읽을 수 있는 글자로 되돌린다.
pub fn pretty(host: &str) -> String {
    if !host.contains("xn--") {
        return host.into();
    }
    let w = wide(host);
    let mut b = [0u16; 256];
    let n = unsafe { IdnToUnicode(0, w.as_ptr(), w.len() as i32, b.as_mut_ptr(), b.len() as i32) };
    if n > 1 { String::from_utf16_lossy(&b[..n as usize - 1]) } else { host.into() }
}

/// 집·회사 안에서만 통하는 이름. 바깥 DNS 는 모르므로 원래 DNS 에 그대로 묻는다.
pub fn local_name(name: &str) -> bool {
    const ENDS: [&str; 9] = ["local", "lan", "home", "internal", "localdomain", "home.arpa", "intranet", "corp", "ts.net"];
    let ends = |e: &str| name.strip_suffix(e).is_some_and(|r| r.is_empty() || r.ends_with('.'));
    if !name.contains('.') || ENDS.iter().any(|e| ends(e)) {
        return true;
    }
    if let Some(r) = name.strip_suffix(".in-addr.arpa") {
        let mut p = r.rsplit('.').map(|x| x.parse::<u8>().unwrap_or(0));
        let (a, b) = (p.next().unwrap_or(0), p.next().unwrap_or(0));
        return local_v4([a, b, 0, 0]);
    }
    ["8.e.f.ip6.arpa", "c.f.ip6.arpa", "d.f.ip6.arpa"].iter().any(|e| ends(e))
}

fn local_v4(a: [u8; 4]) -> bool {
    matches!(a, [10, ..] | [127, ..] | [192, 168, ..] | [169, 254, ..] | [172, 16..=31, ..] | [100, 64..=127, ..])
}

/// 공유기나 회사 DNS 처럼 안쪽에 있는 주소.
pub fn local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => local_v4(a.octets()),
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            a.is_loopback() || s & 0xFE00 == 0xFC00 || s & 0xFF80 == 0xFE80
        }
    }
}

/// 테일스케일처럼 자기 PC 안에서 답하는 DNS. 손대지 않는다.
pub fn own_dns(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_loopback() || matches!(a.octets(), [100, 64..=127, ..]),
        IpAddr::V6(a) => a.is_loopback() || a.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}
