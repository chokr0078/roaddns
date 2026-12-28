#![allow(dead_code)]
//! 시험용 패킷과 답을 만든다. 검사합은 본문과 다른 방법으로 셈해 서로 확인한다.
use std::net::IpAddr;

pub struct Rand(pub u64);
impl Rand {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

pub fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

pub fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// `pad` 는 양자 내성 열쇠처럼 큰 확장, `first` 는 이름을 앞에 둘지 뒤에 둘지.
pub fn client_hello(host: Option<&str>, pad: usize, first: bool) -> Vec<u8> {
    let ext = |k: u16, d: &[u8]| [&k.to_be_bytes()[..], &(d.len() as u16).to_be_bytes(), d].concat();
    let name = host.map_or(vec![], |h| {
        let n = h.len() as u16;
        ext(0, &[&(n + 3).to_be_bytes()[..], &[0], &n.to_be_bytes(), h.as_bytes()].concat())
    });
    let other = [ext(43, &[2, 3, 4]), ext(51, &vec![0x55; pad]), ext(16, b"\0\x0c\x02h2\x08http/1.1")].concat();
    let exts = if first { [name, other].concat() } else { [other, name].concat() };
    let mut body = vec![3, 3];
    body.extend([0xAB; 32]);
    body.push(32);
    body.extend([0xCD; 32]);
    body.extend([0, 4, 0x13, 1, 0x13, 2, 1, 0]);
    body.extend((exts.len() as u16).to_be_bytes());
    body.extend(exts);
    let mut h = vec![1, 0];
    h.extend((body.len() as u16).to_be_bytes());
    h.extend(body);
    let mut r = vec![0x16, 3, 1];
    r.extend((h.len() as u16).to_be_bytes());
    r.extend(h);
    r
}

fn slow_sum(b: &[u8]) -> u16 {
    let mut t: u64 = 0;
    for (i, x) in b.iter().enumerate() {
        t += (*x as u64) << if i % 2 == 0 { 8 } else { 0 };
    }
    // 1의 보수 덧셈은 65535 로 나눈 나머지와 같다.
    let m = (t % 65535) as u16;
    !if m == 0 && t != 0 { 0xFFFF } else { m }
}

fn pseudo(p: &[u8], v6: bool, l4: usize, proto: u8) -> Vec<u8> {
    let n = (p.len() - l4) as u32;
    let mut b = if v6 { p[8..40].to_vec() } else { p[12..20].to_vec() };
    b.extend(n.to_be_bytes());
    b.extend([0, 0, 0, proto]);
    b.extend(&p[l4..]);
    b
}

pub fn oracle_udp(p: &[u8]) -> [u8; 2] {
    let mut q = p.to_vec();
    q[26..28].fill(0);
    slow_sum(&pseudo(&q, false, 20, 17)).to_be_bytes()
}

fn ip(v6: bool, proto: u8, l4: &[u8], sum_at: usize) -> Vec<u8> {
    let mut p = if v6 {
        let mut p = vec![0x60, 0, 0, 0];
        p.extend((l4.len() as u16).to_be_bytes());
        p.extend([proto, 64]);
        p.extend("2001:db8::10".parse::<std::net::Ipv6Addr>().unwrap().octets());
        p.extend("2606:4700::1".parse::<std::net::Ipv6Addr>().unwrap().octets());
        p
    } else {
        let mut p = vec![0x45, 0];
        p.extend((20 + l4.len() as u16).to_be_bytes());
        p.extend([0x12, 0x34, 0x40, 0, 128, proto, 0, 0, 192, 168, 0, 10, 210, 220, 163, 82]);
        let c = slow_sum(&p).to_be_bytes();
        p[10..12].copy_from_slice(&c);
        p
    };
    let at = p.len();
    p.extend(l4);
    let c = slow_sum(&pseudo(&p, v6, at, proto)).to_be_bytes();
    p[at + sum_at..at + sum_at + 2].copy_from_slice(&c);
    p
}

pub fn tcp(v6: bool, body: &[u8], opts: usize, seq: u32, flags: u8) -> Vec<u8> {
    let mut t = vec![0xC0, 0x01, 1, 187];
    t.extend(seq.to_be_bytes());
    t.extend([0, 0, 0, 9, ((20 + opts) / 4 * 16) as u8, flags, 1, 0, 0, 0, 0, 0]);
    t.extend((0..opts).map(|i| if i < 2 { 1 } else { i as u8 }));
    t.extend(body);
    ip(v6, 6, &t, 16)
}

pub fn udp(v6: bool, from: u16, to: u16, body: &[u8]) -> Vec<u8> {
    let mut u = from.to_be_bytes().to_vec();
    u.extend(to.to_be_bytes());
    u.extend((8 + body.len() as u16).to_be_bytes());
    u.extend([0, 0]);
    u.extend(body);
    ip(v6, 17, &u, 6)
}

pub fn with_opt(q: &[u8], size: u16) -> Vec<u8> {
    let mut b = q.to_vec();
    b[11] = 1;
    b.extend([0, 0, 41]);
    b.extend(size.to_be_bytes());
    b.extend([0; 6]);
    b
}

/// 받는 번호 여덟 바이트, 보내는 번호 세 바이트인 QUIC 첫 패킷.
pub fn quic_first() -> Vec<u8> {
    let mut b = hex("c3 00000001 08 0101010101010101 03 070809");
    b.resize(1250, 0x77);
    b
}

/// 물음에 대한 답. `opt` 면 EDNS 기록을 붙인다.
pub fn dns_reply(ask: &[u8], code: u8, list: &[(&str, u16)], opt: bool) -> Vec<u8> {
    let end = 12 + ask[12..].iter().position(|x| *x == 0).unwrap() + 5;
    let mut b = ask[..end].to_vec();
    b[2] = 0x81;
    b[3] = 0x80 | code;
    b[6..12].fill(0);
    b[7] = list.len() as u8;
    for (s, kind) in list {
        b.extend([0xC0, 12]);
        b.extend(kind.to_be_bytes());
        b.extend([0, 1, 0, 0, 0, 60]);
        let d = match (s.parse::<IpAddr>(), kind) {
            (Ok(IpAddr::V4(a)), 1) => a.octets().to_vec(),
            (Ok(IpAddr::V6(a)), 28) => a.octets().to_vec(),
            _ => [&[s.len() as u8], s.as_bytes()].concat(),
        };
        b.extend((d.len() as u16).to_be_bytes());
        b.extend(d);
    }
    if opt {
        b[11] = 1;
        b.extend([0, 0, 41, 4, 208, 0, 0, 0, 0, 0, 0]);
    }
    b
}
