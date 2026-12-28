//! TLS ClientHello 에서 접속할 이름(SNI)을 찾는다.

use std::ops::Range;

#[derive(Debug, PartialEq)]
pub enum Hello {
    /// 이름과, 내용 안에서 이름이 놓인 곳.
    Name(String, Range<usize>),
    /// 끝까지 읽었으나 이름이 없다(주소로 바로 접속한 경우 등).
    Nameless,
    /// 이름이 나오기 전에 패킷이 끝났다.
    Partial,
    /// ClientHello 가 아니다.
    Other,
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn num(&mut self, n: usize) -> Option<usize> {
        let v = self.b.get(self.at..self.at + n)?.iter().fold(0, |a, x| a << 8 | *x as usize);
        self.at += n;
        Some(v)
    }
    /// 길이가 앞에 적힌 묶음을 건너뛴다.
    fn skip(&mut self, n: usize) -> Option<()> {
        let len = self.num(n)?;
        self.at += len;
        (self.at <= self.b.len()).then_some(())
    }
}

pub fn read(b: &[u8]) -> Hello {
    if b.len() < 6 || b[0] != 0x16 || b[1] != 3 || b[5] != 1 {
        return Hello::Other;
    }
    let record = 5 + ((b[3] as usize) << 8 | b[4] as usize);
    let whole = b.len() >= record;
    let mut r = Reader { b: &b[..b.len().min(record)], at: 6 };
    match find(&mut r) {
        Some(Some(h)) => h,
        // 확장이 시작되기 바로 앞에서 잘리면 이름이 없는 것과 똑같아 보인다.
        Some(None) if whole => Hello::Nameless,
        Some(None) => Hello::Partial,
        // 기록 하나에 다 들어 있는데도 읽지 못했으면 모양이 다른 것이다.
        None if whole => Hello::Other,
        None => Hello::Partial,
    }
}

/// 바깥 `None` 은 글이 모자람, 안쪽 `None` 은 이름이 없음.
fn find(r: &mut Reader) -> Option<Option<Hello>> {
    r.num(3)?;
    r.num(2)?;
    r.at += 32;
    r.skip(1)?;
    r.skip(2)?;
    r.skip(1)?;
    let Some(all) = r.num(2) else {
        return if r.at == r.b.len() { Some(None) } else { None };
    };
    let end = r.at + all;
    while r.at < end {
        let kind = r.num(2)?;
        let len = r.num(2)?;
        let next = r.at + len;
        if kind == 0 && len >= 5 {
            r.num(2)?;
            if r.num(1)? == 0 {
                let n = r.num(2)?;
                let at = r.at..r.at + n;
                let name = r.b.get(at.clone())?;
                if at.end > next || n == 0 || !name.is_ascii() {
                    return Some(None);
                }
                return Some(Some(Hello::Name(String::from_utf8_lossy(name).to_ascii_lowercase(), at)));
            }
        }
        r.at = next;
    }
    Some(None)
}

/// 이름의 어디를 나눌지. 끝의 세 마디 가운데 가장 긴 것의 한가운데 —
/// 어느 조각에도 사이트를 알아볼 이름이 온전히 남지 않는다.
pub fn cut(name: &str, at: &Range<usize>) -> usize {
    let mut end = name.len();
    let mut best = (0, 0);
    for part in name.rsplit('.').take(3) {
        let start = end - part.len();
        if part.len() > best.1 {
            best = (start, part.len());
        }
        end = start.saturating_sub(1);
    }
    at.start + (best.0 + best.1 / 2).clamp(1, name.len().max(2) - 1)
}
