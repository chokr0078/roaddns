//! 진짜 DoH 서버에 묻는다. 인터넷이 있어야 하므로 따로 부른다: cargo test --test live -- --ignored
use dnsapp_core::dns;
use dnsapp_core::doh::{Doh, Resolver, PROVIDERS};
use std::sync::Arc;
use std::time::Instant;

#[test]
#[ignore]
fn every_provider_answers() {
    for (i, p) in PROVIDERS.iter().enumerate() {
        let d = Arc::new(Doh::new(i));
        let mut times = Vec::new();
        for (name, kind) in [("example.com", 1), ("www.naver.com", 1), ("www.google.com", 28), ("cloudflare.com", 65), ("no-such-name-zz.com", 1)] {
            let m = dns::ask(name, kind);
            let q = dns::question(&m).unwrap();
            let t = Instant::now();
            let r = d.query(&m).unwrap_or_else(|e| panic!("{} {name} 오류 {e}", p.id));
            times.push(t.elapsed().as_millis());
            let a = dns::answer(&r, &q).unwrap();
            assert_eq!(a.code, if name.starts_with("no-") { 3 } else { 0 });
            assert!(!a.addresses.is_empty() || kind == 65 || a.code == 3);
        }
        let t = Instant::now();
        let all: Vec<_> = (0..12)
            .map(|n| {
                let d = d.clone();
                std::thread::spawn(move || d.query(&dns::ask(&format!("w{n}.wikipedia.org"), 1)).unwrap().len())
            })
            .collect();
        all.into_iter().for_each(|h| assert!(h.join().unwrap() > 12));
        println!("{:<11} 하나씩 {times:?}ms, 열두 개 함께 {}ms", p.id, t.elapsed().as_millis());
    }
}

/// 깃허브에서 다른 주소로 넘겨주는 파일까지 받아지는지.
#[test]
#[ignore]
fn download() {
    let b = dnsapp_core::update::get("github.com", "/basil00/WinDivert/releases/download/v2.2.2/WinDivert-2.2.2-A.zip", 1 << 20).unwrap();
    assert_eq!(dnsapp_core::update::sha256(&b)[..4], [0x63, 0xCB, 0x41, 0x76]);
    assert_eq!(dnsapp_core::update::get("github.com", "/basil00/WinDivert/releases/download/none/none", 1 << 20), Err(404));
}
