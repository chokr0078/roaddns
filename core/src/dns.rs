//! DNS 질문과 답을 읽고, UDP 한 번에 들어갈 크기로 줄인다.

use std::net::IpAddr;

pub const A: u16 = 1;
pub const AAAA: u16 = 28;
const OPT: u16 = 41;
const HEAD: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub name: String,
    pub kind: u16,
    /// 질문이 끝나는 곳.
    pub end: usize,
}

struct Record {
    start: usize,
    end: usize,
    data: usize,
    kind: u16,
    class: u16,
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// 질문 하나짜리 보통 물음이면 읽는다.
pub fn question(b: &[u8]) -> Option<Question> {
    if b.len() < HEAD || b[2] & 0xF8 != 0 {
        return None;
    }
    asked(b)
}

fn asked(b: &[u8]) -> Option<Question> {
    if be16(b, 4)? != 1 {
        return None;
    }
    let (mut at, mut name) = (HEAD, String::new());
    loop {
        let n = *b.get(at)? as usize;
        at += 1;
        if n == 0 {
            break;
        }
        if n > 63 || name.len() + n > 254 {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        for c in b.get(at..at + n)? {
            name.push(c.to_ascii_lowercase() as char);
        }
        at += n;
    }
    let kind = be16(b, at)?;
    be16(b, at + 2)?;
    Some(Question { name, kind, end: at + 4 })
}

fn skip_name(b: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match *b.get(at)? {
            0 => return Some(at + 1),
            n if n >= 0xC0 => return Some(at + 2),
            n if n < 64 => at += n as usize + 1,
            _ => return None,
        }
    }
}

/// 답·권한·덧붙임의 기록을 차례로 모두 읽는다. 셋째 값은 답의 개수.
fn records(b: &[u8], start: usize) -> Option<(Vec<Record>, usize)> {
    let answers = be16(b, 6)? as usize;
    let all = answers + be16(b, 8)? as usize + be16(b, 10)? as usize;
    let (mut at, mut out) = (start, Vec::new());
    for _ in 0..all {
        let head = skip_name(b, at)?;
        let data = head + 10;
        let end = data + be16(b, head + 8)? as usize;
        if end > b.len() {
            return None;
        }
        out.push(Record { start: at, end, data, kind: be16(b, head)?, class: be16(b, head + 2)? });
        at = end;
    }
    Some((out, answers))
}

/// 물은 프로그램이 한 번에 받을 수 있다고 알린 크기.
pub fn room(query: &[u8], q: &Question) -> usize {
    let told = records(query, q.end)
        .and_then(|(r, _)| r.iter().find(|r| r.kind == OPT).map(|r| r.class as usize))
        .unwrap_or(512);
    told.clamp(512, 1400)
}

pub struct Answer {
    pub code: u8,
    pub addresses: Vec<IpAddr>,
}

/// 물은 것에 대한 답이 맞는지 확인하고 주소를 모은다.
pub fn answer(b: &[u8], q: &Question) -> Option<Answer> {
    if b.len() < HEAD || b[2] & 0x80 == 0 {
        return None;
    }
    let back = asked(b)?;
    if back.name != q.name || back.kind != q.kind {
        return None;
    }
    let (list, n) = records(b, back.end)?;
    let addresses = list[..n]
        .iter()
        .filter_map(|r| match (r.kind, &b[r.data..r.end]) {
            (A, d) => <[u8; 4]>::try_from(d).ok().map(IpAddr::from),
            (AAAA, d) => <[u8; 16]>::try_from(d).ok().map(IpAddr::from),
            _ => None,
        })
        .collect();
    Some(Answer { code: b[3] & 15, addresses })
}

/// 답을 `room` 안으로 줄인다. 주소를 물은 것이면 들어가는 주소만 남기고, 다른 것이면 「잘렸다」고 알린다.
pub fn fit(b: &[u8], q: &Question, room: usize) -> Option<Vec<u8>> {
    if b.len() <= room {
        return Some(b.to_vec());
    }
    let start = asked(b)?.end;
    let (list, answers) = records(b, start)?;
    let opt = list[answers..].iter().find(|r| r.kind == OPT).map(|r| &b[r.start..r.end]).filter(|o| o.len() <= 64);
    let left = room - opt.map_or(0, |o| o.len());
    let (mut end, mut kept, mut found) = (start, 0, false);
    for r in &list[..answers] {
        if r.end > left {
            break;
        }
        end = r.end;
        kept += 1;
        found |= r.kind == q.kind;
    }
    let good = kept == answers || (found && matches!(q.kind, A | AAAA));
    if !good {
        (end, kept) = (start, 0);
    }
    // 이름 줄이기는 앞쪽만 가리키므로 뒤를 잘라도 어긋나지 않는다.
    let mut out = b[..end].to_vec();
    if !good {
        out[2] |= 2;
    }
    out[6..8].copy_from_slice(&(kept as u16).to_be_bytes());
    out[8..12].copy_from_slice(&[0, 0, 0, opt.is_some() as u8]);
    out.extend_from_slice(opt.unwrap_or(&[]));
    Some(out)
}

/// 이름 하나를 묻는 글. 연결 확인과 시험에 쓴다.
pub fn ask(name: &str, kind: u16) -> Vec<u8> {
    let mut b = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in name.split('.').filter(|p| !p.is_empty()) {
        b.push(part.len() as u8);
        b.extend_from_slice(part.as_bytes());
    }
    b.push(0);
    b.extend_from_slice(&kind.to_be_bytes());
    b.extend_from_slice(&[0, 1]);
    b
}
