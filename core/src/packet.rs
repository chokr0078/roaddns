//! IP·TCP·UDP 패킷 읽기, 나누기, 답장 만들기, 검사합.

use std::net::IpAddr;

pub const TCP: u8 = 6;
pub const UDP: u8 = 17;

/// 다시 보내는 조각 하나에 담는 가장 큰 내용. IPv6 가 보장하는 최소 크기(1280) 안에 든다.
pub const PIECE: usize = 1200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub v6: bool,
    pub proto: u8,
    /// TCP·UDP 머리가 시작하는 곳.
    pub l4: usize,
    /// 내용이 시작하는 곳과 끝나는 곳.
    pub data: usize,
    pub end: usize,
}

fn be16(p: &[u8], at: usize) -> usize {
    (p[at] as usize) << 8 | p[at + 1] as usize
}

fn put16(p: &mut [u8], at: usize, v: usize) {
    p[at..at + 2].copy_from_slice(&(v as u16).to_be_bytes());
}

/// 나눠지지 않은 TCP·UDP 패킷만 읽는다. 조금이라도 이상하면 `None`.
pub fn parse(p: &[u8]) -> Option<View> {
    let (v6, proto, l4, end) = match p.first()? >> 4 {
        4 => {
            let ihl = (p[0] & 15) as usize * 4;
            if ihl < 20 || p.len() < ihl || be16(p, 6) & 0x3FFF != 0 {
                return None;
            }
            // 랜카드가 나중에 나눌 큰 패킷은 길이가 0 으로 적혀 오기도 한다.
            let total = match be16(p, 2) {
                0 => p.len(),
                n => n,
            };
            (false, p[9], ihl, total)
        }
        6 => {
            if p.len() < 40 {
                return None;
            }
            let end = match be16(p, 4) {
                0 => p.len(),
                n => n + 40,
            };
            let (mut next, mut at) = (p[6], 40);
            while matches!(next, 0 | 43 | 60) {
                let h = p.get(at..at + 2)?;
                next = h[0];
                at += (h[1] as usize + 1) * 8;
            }
            (true, next, at, end)
        }
        _ => return None,
    };
    if end > p.len() {
        return None;
    }
    let data = match proto {
        TCP if end >= l4 + 20 => {
            let n = (p[l4 + 12] >> 4) as usize * 4;
            if n < 20 {
                return None;
            }
            l4 + n
        }
        UDP if end >= l4 + 8 => l4 + 8,
        _ => return None,
    };
    (data <= end).then_some(View { v6, proto, l4, data, end })
}

impl View {
    pub fn source(&self, p: &[u8]) -> IpAddr {
        if self.v6 { ip6(&p[8..24]) } else { ip4(&p[12..16]) }
    }
    pub fn target(&self, p: &[u8]) -> IpAddr {
        if self.v6 { ip6(&p[24..40]) } else { ip4(&p[16..20]) }
    }
    pub fn source_port(&self, p: &[u8]) -> u16 {
        be16(p, self.l4) as u16
    }
    pub fn target_port(&self, p: &[u8]) -> u16 {
        be16(p, self.l4 + 2) as u16
    }
    pub fn payload<'a>(&self, p: &'a [u8]) -> &'a [u8] {
        &p[self.data..self.end]
    }
}

fn ip4(b: &[u8]) -> IpAddr {
    IpAddr::from(<[u8; 4]>::try_from(b).unwrap())
}

fn ip6(b: &[u8]) -> IpAddr {
    IpAddr::from(<[u8; 16]>::try_from(b).unwrap())
}

fn sum(mut acc: u32, b: &[u8]) -> u32 {
    let mut it = b.chunks_exact(2);
    for c in &mut it {
        acc += (c[0] as u32) << 8 | c[1] as u32;
        acc = (acc & 0xFFFF) + (acc >> 16);
    }
    if let [last] = it.remainder() {
        acc += (*last as u32) << 8;
    }
    (acc & 0xFFFF) + (acc >> 16)
}

fn fold(mut acc: u32) -> u16 {
    while acc >> 16 != 0 {
        acc = (acc & 0xFFFF) + (acc >> 16);
    }
    !(acc as u16)
}

/// 가짜 머리(주소·프로토콜·길이)를 더한 TCP·UDP 검사합.
fn l4_sum(p: &[u8], v6: bool, l4: usize, proto: u8) -> u16 {
    let n = (p.len() - l4) as u32;
    let addrs = if v6 { &p[8..40] } else { &p[12..20] };
    let mut acc = sum(0, addrs);
    acc = sum(acc, &n.to_be_bytes());
    acc = sum(acc, &[0, proto]);
    fold(sum(acc, &p[l4..]))
}

/// 길이와 검사합을 모두 다시 적는다. `p` 는 패킷 하나와 길이가 같아야 한다.
fn finish(p: &mut [u8], v6: bool, l4: usize, proto: u8) {
    let n = p.len();
    if v6 {
        put16(p, 4, n - 40);
    } else {
        put16(p, 2, n);
        put16(p, 10, 0);
        let c = fold(sum(0, &p[..(p[0] & 15) as usize * 4]));
        put16(p, 10, c as usize);
    }
    let at = l4 + if proto == TCP { 16 } else { 6 };
    if proto == UDP {
        put16(p, l4 + 4, n - l4);
    }
    put16(p, at, 0);
    let c = l4_sum(p, v6, l4, proto);
    put16(p, at, if proto == UDP && c == 0 { 0xFFFF } else { c as usize });
}

/// 검사합이 모두 맞는지. 시험에 쓴다.
pub fn valid(p: &[u8]) -> bool {
    let v6 = p[0] >> 4 == 6;
    let (l4, proto) = if v6 { (40, p[6]) } else { ((p[0] & 15) as usize * 4, p[9]) };
    let head = v6 || fold(sum(0, &p[..l4])) == 0;
    let body = l4_sum(p, v6, l4, proto);
    let size = if v6 { be16(p, 4) + 40 } else { be16(p, 2) };
    head && body == 0 && size == p.len()
}

/// TCP 패킷의 내용을 `cuts`(내용 안의 위치, 작은 것부터)에서 나눈다. 큰 조각은 [`PIECE`] 로 한 번 더 나눈다.
pub fn split(p: &[u8], v: &View, cuts: &[usize]) -> Vec<Vec<u8>> {
    let body = v.payload(p);
    let mut ends: Vec<usize> = Vec::new();
    let mut at = 0;
    for &c in cuts.iter().chain(Some(&body.len())) {
        let c = c.min(body.len());
        while c > at {
            at = c.min(at + PIECE);
            ends.push(at);
        }
    }
    let seq = u32::from_be_bytes(p[v.l4 + 4..v.l4 + 8].try_into().unwrap());
    let id = be16(p, 4);
    let flags = p[v.l4 + 13];
    let mut out = Vec::with_capacity(ends.len());
    let mut from = 0;
    for (i, &to) in ends.iter().enumerate() {
        let mut q = Vec::with_capacity(v.data + to - from);
        q.extend_from_slice(&p[..v.data]);
        q.extend_from_slice(&body[from..to]);
        q[v.l4 + 4..v.l4 + 8].copy_from_slice(&seq.wrapping_add(from as u32).to_be_bytes());
        // FIN·PSH 는 마지막 조각에만, CWR 은 첫 조각에만.
        let mut f = flags;
        if i + 1 < ends.len() {
            f &= !0x09;
        }
        if i > 0 {
            f &= !0x80;
        }
        q[v.l4 + 13] = f;
        if !v.v6 {
            put16(&mut q, 4, (id + i) & 0xFFFF);
        }
        finish(&mut q, v.v6, v.l4, TCP);
        out.push(q);
        from = to;
    }
    out
}

/// 받은 UDP 질문에 대한 답장. 원래 물어본 서버가 보낸 것처럼 만든다.
pub fn udp_reply(p: &[u8], v: &View, body: &[u8]) -> Vec<u8> {
    let mut q = ip_reply(p, v, 8 + body.len());
    let l4 = q.len();
    q.extend_from_slice(&p[v.l4 + 2..v.l4 + 4]);
    q.extend_from_slice(&p[v.l4..v.l4 + 2]);
    q.extend_from_slice(&[0; 4]);
    q.extend_from_slice(body);
    finish(&mut q, v.v6, l4, UDP);
    q
}

/// 보낸 곳과 받는 곳을 바꾼 IP 머리.
fn ip_reply(p: &[u8], v: &View, extra: usize) -> Vec<u8> {
    let mut q = Vec::with_capacity(40 + extra);
    if v.v6 {
        q.extend_from_slice(&[0x60, 0, 0, 0, 0, 0, UDP, 64]);
        q.extend_from_slice(&p[24..40]);
        q.extend_from_slice(&p[8..24]);
    } else {
        q.extend_from_slice(&[0x45, 0, 0, 0, 0, 0, 0, 0, 64, UDP, 0, 0]);
        q.extend_from_slice(&p[16..20]);
        q.extend_from_slice(&p[12..16]);
    }
    q
}
