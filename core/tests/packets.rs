//! 패킷·ClientHello·DNS 시험. 바깥 도구(파이썬 ssl)가 만든 진짜 ClientHello 도 쓴다.
use dnsapp_core::hello::{self, Hello};
use dnsapp_core::packet::{self, parse, split, udp_reply, valid, PIECE};
use dnsapp_core::{dns, quic, rules, update};
use std::net::IpAddr;

mod common;
use common::*;

#[test]
fn hello_names() {
    for (host, pad) in [("www.example.com", 0), ("a.kr", 0), ("very-long-name.smartstore.naver.com", 1700)] {
        for first in [true, false] {
            let h = client_hello(Some(host), pad, first);
            let Hello::Name(n, at) = hello::read(&h) else { panic!("{host}") };
            assert_eq!((n.as_str(), &h[at.clone()]), (host, host.as_bytes()));
            let c = hello::cut(host, &at);
            assert!(at.start < c && c < at.end);
        }
    }
    assert_eq!(hello::read(&client_hello(None, 0, true)), Hello::Nameless);
    assert_eq!(hello::read(b"GET / HTTP/1.1\r\n"), Hello::Other);
}

/// 어디에서 잘려도 멈추지 않고, 이름이 다 보일 때만 이름을 돌려준다.
#[test]
fn hello_cut_short_or_broken() {
    let h = client_hello(Some("blocked.example.co.kr"), 300, false);
    let Hello::Name(_, at) = hello::read(&h) else { panic!() };
    for n in 0..h.len() {
        match hello::read(&h[..n]) {
            Hello::Name(..) => assert!(n >= at.end),
            Hello::Partial => assert!((6..at.end).contains(&n)),
            Hello::Other => assert!(n < 6),
            Hello::Nameless => panic!("{n}"),
        }
    }
    let mut r = Rand(7);
    for _ in 0..200_000 {
        let mut b = h.clone();
        for _ in 0..1 + r.next() % 6 {
            let i = r.next() as usize % b.len();
            b[i] = r.next() as u8;
        }
        b.truncate(r.next() as usize % (b.len() + 1));
        if let Hello::Name(n, at) = hello::read(&b) {
            assert!(at.end <= b.len());
            let c = hello::cut(&n, &at);
            assert!(at.start <= c && c <= at.end);
        }
    }
}

#[test]
fn cut_hides_the_name() {
    let c = |s: &str| hello::cut(s, &(0..s.len()));
    assert_eq!(c("www.example.com"), 7);
    assert_eq!(c("very.long.sub.domain.example.co.kr"), "very.long.sub.domain.exa".len());
    assert_eq!(c("ab"), 1);
    assert_eq!(c("a"), 1);
}

#[test]
fn checksums_known() {
    // RFC 1071 과 위키백과에 나오는 IPv4 머리의 예.
    let mut p = hex("4500007300004000401100 00c0a80001c0a800c7");
    p.extend(vec![0u8; 0x73 - 20]);
    p[20..28].copy_from_slice(&hex("0035003500 5f0000"));
    let v = parse(&p).unwrap();
    let r = udp_reply(&p, &v, &[1, 2, 3]);
    assert!(valid(&r));
    // 윈속 밖에서 셈한 값: 192.168.0.199 → 192.168.0.1, UDP 53 → 53, 길이 11, 내용 010203
    assert_eq!(&r[26..28], &oracle_udp(&r));
}

#[test]
fn split_joins_back() {
    let h = client_hello(Some("www.example.com"), 1700, false);
    for v6 in [false, true] {
        for opts in [0, 12] {
            let p = tcp(v6, &h, opts, 0xFFFF_FFF0, 0x18);
            assert!(valid(&p));
            let v = parse(&p).unwrap();
            let Hello::Name(name, at) = hello::read(v.payload(&p)) else { panic!() };
            let parts = split(&p, &v, &[2, hello::cut(&name, &at)]);
            let (mut all, mut seq) = (Vec::new(), 0xFFFF_FFF0u32);
            for (i, q) in parts.iter().enumerate() {
                assert!(valid(q), "검사합 {i}");
                let w = parse(q).unwrap();
                assert!(w.payload(q).len() <= PIECE && q.len() <= 1280);
                assert_eq!(u32::from_be_bytes(q[w.l4 + 4..w.l4 + 8].try_into().unwrap()), seq);
                assert_eq!(q[w.l4 + 13], if i + 1 == parts.len() { 0x18 } else { 0x10 });
                assert_eq!(q[w.l4 + 20..w.data], p[v.l4 + 20..v.data], "TCP 옵션");
                assert!(!has(w.payload(q), b"example"), "조각에 이름이 남음");
                seq = seq.wrapping_add(w.payload(q).len() as u32);
                all.extend_from_slice(w.payload(q));
            }
            assert_eq!(all, h);
            assert_eq!(parts[0].len(), v.data + 2);
        }
    }
}

#[test]
fn answers_go_back_to_the_asker() {
    let ask = dns::ask("example.com", dns::A);
    for v6 in [false, true] {
        let p = udp(v6, 50123, 53, &ask);
        let v = parse(&p).unwrap();
        let r = udp_reply(&p, &v, b"hello");
        let w = parse(&r).unwrap();
        assert!(valid(&r));
        assert_eq!((w.source(&r), w.target(&r)), (v.target(&p), v.source(&p)));
        assert_eq!((w.source_port(&r), w.target_port(&r)), (53, 50123));
        assert_eq!(w.payload(&r), b"hello");
    }
}

#[test]
fn quic_is_refused() {
    let ask = quic_first();
    let r = quic::refuse(&ask).unwrap();
    assert_eq!(r[..5], [0xC0, 0, 0, 0, 0]);
    // 번호 둘은 서로 바뀌어 돌아간다.
    assert_eq!((&r[5..9], &r[9..18]), (&[3u8, 7, 8, 9][..], &[8u8, 1, 1, 1, 1, 1, 1, 1, 1][..]));
    assert_eq!(r[18..], [0x5A; 4]);
    assert!(quic::refuse(&r).is_none(), "답에 답하지 않는다");
    for n in 0..18 {
        assert!(quic::refuse(&ask[..n]).is_none());
    }
    assert!(quic::refuse(&[0xFF; 1200]).is_none());
}

#[test]
fn strange_packets_are_left_alone() {
    let p = tcp(false, b"x", 0, 1, 0x18);
    let mut frag = p.clone();
    frag[6] = 0x20;
    assert!(parse(&frag).is_none());
    assert!(parse(&[]).is_none());
    let mut r = Rand(3);
    let samples = [p, tcp(true, &[9; 40], 12, 1, 0x18), udp(true, 1, 53, &dns::ask("a.b", 1)), udp(false, 1, 53, &dns::ask("a.b", 1))];
    for i in 0..400_000usize {
        let mut b = samples[i % 4].clone();
        for _ in 0..1 + r.next() % 5 {
            let i = r.next() as usize % b.len().min(64);
            b[i] = r.next() as u8;
        }
        b.truncate(r.next() as usize % (b.len() + 1));
        if let Some(v) = parse(&b) {
            let _ = (v.source(&b), v.target(&b), v.payload(&b));
            if v.proto == packet::TCP {
                split(&b, &v, &[2, 5]);
            } else {
                udp_reply(&b, &v, b"1");
                quic::refuse(v.payload(&b));
                dns::question(v.payload(&b)).map(|q| dns::room(v.payload(&b), &q));
            }
        }
    }
}

#[test]
fn dns_reading() {
    let ask = dns::ask("WWW.Example.com", dns::AAAA);
    let q = dns::question(&ask).unwrap();
    assert_eq!((q.name.as_str(), q.kind, q.end), ("www.example.com", 28, ask.len()));
    assert_eq!(dns::room(&ask, &q), 512);
    assert_eq!(dns::room(&with_opt(&ask, 4096), &q), 1400);
    assert_eq!(dns::room(&with_opt(&ask, 1232), &q), 1232);
    let r = dns_reply(&ask, 0, &[("2001:db8::1", 28)], false);
    assert_eq!(dns::answer(&r, &q).unwrap().addresses, ["2001:db8::1".parse::<IpAddr>().unwrap()]);
    // 다른 것을 물은 답, 물음 그대로인 글은 받지 않는다.
    assert!(dns::answer(&dns_reply(&dns::ask("other.com", 28), 0, &[], false), &q).is_none());
    assert!(dns::answer(&ask, &q).is_none());
    assert!(dns::question(&r).is_none());
}

#[test]
fn dns_fits() {
    let ask = with_opt(&dns::ask("many.example.com", dns::A), 1232);
    let q = dns::question(&ask).unwrap();
    let ips: Vec<String> = (0..60).map(|i| format!("192.0.2.{i}")).collect();
    let list: Vec<(&str, u16)> = ips.iter().map(|s| (s.as_str(), 1)).collect();
    let big = dns_reply(&ask, 0, &list, true);
    assert!(big.len() > 900);
    let small = dns::fit(&big, &q, 512).unwrap();
    assert!(small.len() <= 512 && small.len() > 480);
    let a = dns::answer(&small, &q).unwrap();
    assert!(a.addresses.len() > 25 && small[2] & 2 == 0);
    assert_eq!(small[11], 1, "EDNS 기록은 남는다");
    // 주소가 아닌 물음은 잘렸다고 알려 TCP 로 다시 묻게 한다.
    let txt = dns::ask("many.example.com", 16);
    let q = dns::question(&txt).unwrap();
    let cut = dns::fit(&dns_reply(&txt, 0, &list.iter().map(|x| (x.0, 16)).collect::<Vec<_>>(), false), &q, 512).unwrap();
    assert!(cut[2] & 2 != 0 && cut.len() == txt.len());
    let mut r = Rand(11);
    for _ in 0..200_000 {
        let mut b = big.clone();
        for _ in 0..1 + r.next() % 8 {
            let i = r.next() as usize % b.len().min(120);
            b[i] = r.next() as u8;
        }
        b.truncate(r.next() as usize % (b.len() + 1));
        dns::answer(&b, &q);
        if let Some(f) = dns::fit(&b, &q, 512) {
            assert!(f.len() <= 512);
        }
    }
}

#[test]
fn site_lists() {
    let l = rules::List::parse("\u{feff}naver.com\r\n# 설명\r\nhttps://www.hometax.go.kr/path?x=1  *.munpia.com\r\nnaver.com\r\n한글.한국\r\nlocalhost\r\n1.2.3.4\r\nbad..name\r\n");
    assert_eq!(l.text(), "naver.com\r\nwww.hometax.go.kr\r\nmunpia.com\r\nxn--bj0bj06e.xn--3e0b707e\r\n");
    assert!(l.has("naver.com") && l.has("a.b.naver.com") && l.has("www.munpia.com."));
    assert!(!l.has("notnaver.com") && !l.has("hometax.go.kr") && !l.has("com"));
    let mut r = rules::Rules { only: false, sites: rules::List::parse("a.com"), except: rules::List::parse("x.a.com") };
    assert!(r.applies("b.com") && r.applies("a.com") && !r.applies("y.x.a.com"));
    r.only = true;
    assert!(!r.applies("b.com") && r.applies("w.a.com") && !r.applies("x.a.com"));
    for n in ["printer", "nas.local", "1.0.168.192.in-addr.arpa", "x.8.e.f.ip6.arpa", "pc.tail1.ts.net", "home.arpa"] {
        assert!(rules::local_name(n), "{n}");
    }
    for n in ["example.com", "8.8.8.8.in-addr.arpa", "mylocal.com", "home.kr"] {
        assert!(!rules::local_name(n), "{n}");
    }
}

/// 저장했다 다시 읽으면 같고, 깨진 파일은 기본값으로 연다.
#[test]
fn settings_round_trip() {
    use dnsapp_core::{engine::Split, settings::Settings};
    let dir = std::env::temp_dir().join(format!("dnsapp-test-{}", std::process::id()));
    let mut s = Settings::load(&dir);
    assert!(s.fresh && s.update);
    assert!(!s.on && s.dns == Some(0) && s.split == Split::Normal && !s.rules.only);
    s.on = true;
    s.dns = Some(2);
    s.split = Split::Reverse;
    s.rules.only = true;
    s.rules.except.add("naver.com");
    s.lang = "en".into();
    s.save().unwrap();
    let t = Settings::load(&dir);
    assert!(!t.fresh && t.update);
    assert!(t.on && t.dns == Some(2) && t.split == Split::Reverse && t.rules.only && t.rules.except.len() == 1 && t.lang == "en");
    s.dns = None;
    s.save().unwrap();
    assert_eq!(Settings::load(&dir).dns, None);
    std::fs::write(dir.join("settings.txt"), b"\xff\xfe\x00on=9\nsplit=?\n===").unwrap();
    let t = Settings::load(&dir);
    assert!(!t.on && t.split == Split::Normal);
    for f in ["settings.txt", "sites.txt", "exceptions.txt"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn list_remove_and_pretty() {
    let mut l = rules::List::parse("a.com\nb.com\n한글.한국\nc.com");
    assert_eq!(rules::pretty(l.iter().nth(2).unwrap()), "한글.한국");
    assert_eq!(rules::host("한글.한국").as_ref(), l.iter().nth(2));
    l.remove(&[0, 2, 9]);
    assert_eq!(l.text(), "b.com\r\nc.com\r\n");
    assert!(!l.has("a.com") && l.has("x.c.com"));
    assert_eq!(l.add("a.com b.com"), 1);
}

#[test]
fn update_needs_a_good_signature() {
    let (text, key) = (include_str!("common/update.txt"), include_str!("common/update.pub"));
    let r = update::read(text, key).unwrap();
    assert_eq!((&*r.version, &*r.date, r.files.len()), ("0.2.0", "2027-01-03", 2));
    assert_eq!((r.files[1].size, &*r.files[1].name, r.files[1].sha), (47616, "WinDivert.dll", [0xCD; 32]));
    // 한 글자라도 바뀌면 받지 않는다.
    for i in 0..text.trim_end().len() {
        let mut b = text.as_bytes().to_vec();
        b[i] = if b[i] == b'1' { b'2' } else { b'1' };
        assert!(update::read(std::str::from_utf8(&b).unwrap(), key).is_none(), "{i}");
    }
    let other = include_str!("../../app/src/release.pub");
    assert!(update::read(text, other).is_none() && update::read("", key).is_none() && update::read("sig ", key).is_none());
    // 진짜 열쇠도 읽을 수 있는 형태인지.
    assert_eq!(other.trim().len(), 128);

    assert!(update::newer("0.2.0", "0.1.9") && update::newer("0.10.0", "0.9.0") && update::newer("1.0.0", "0.9.9"));
    assert!(!update::newer("0.1.0", "0.1.0") && !update::newer("0.1.0", "0.2.0") && !update::newer("x", "0.1.0") && !update::newer("1.0", "0.1.0"));
    assert_eq!(update::sha256(b"abc")[..4], [0xBA, 0x78, 0x16, 0xBF]);
}
