//! 가짜 드라이버와 가짜 DNS 서버로 처리 흐름 전체를 시험한다.
use dnsapp_core::doh::Resolver;
use dnsapp_core::engine::{filter, Addr, Engine, Split, Wire};
use dnsapp_core::packet::{parse, valid};
use dnsapp_core::rules::{List, Rules};
use dnsapp_core::dns;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod common;
use common::*;

struct Fake {
    tx: Mutex<Option<Sender<(Vec<u8>, Addr)>>>,
    rx: Mutex<Receiver<(Vec<u8>, Addr)>>,
    out: Mutex<Vec<(Vec<u8>, bool)>>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        let (tx, rx) = channel();
        Arc::new(Fake { tx: Mutex::new(Some(tx)), rx: Mutex::new(rx), out: Mutex::default() })
    }
    fn give(&self, p: &[u8]) {
        self.tx.lock().unwrap().as_ref().unwrap().send((p.to_vec(), Addr::new(true))).unwrap();
    }
    /// `n` 개가 나올 때까지 기다린 뒤, 더 나오는 것이 없는지 잠깐 보고 돌려준다.
    fn take(&self, n: usize) -> Vec<(Vec<u8>, bool)> {
        let t = Instant::now();
        while self.out.lock().unwrap().len() < n && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(40));
        let v = std::mem::take(&mut *self.out.lock().unwrap());
        assert_eq!(v.len(), n);
        v
    }
}

impl Wire for Fake {
    fn recv(&self, b: &mut [u8]) -> Option<(usize, Addr)> {
        let (p, a) = self.rx.lock().unwrap().recv().ok()?;
        b[..p.len()].copy_from_slice(&p);
        Some((p.len(), a))
    }
    fn send(&self, p: &[u8], a: &Addr) {
        self.out.lock().unwrap().push((p.to_vec(), a.outbound()));
    }
    fn close(&self) {
        self.tx.lock().unwrap().take();
    }
}

/// 물으면 192.0.2.7 이라 답한다. `slow`(밀리초)와 `broken` 으로 느려지거나 끊긴 것을 흉내 낸다.
#[derive(Default)]
struct Server {
    broken: AtomicBool,
    slow: AtomicU32,
    asked: AtomicU32,
}

impl Resolver for Server {
    fn query(&self, m: &[u8]) -> Result<Vec<u8>, u32> {
        self.asked.fetch_add(1, SeqCst);
        std::thread::sleep(Duration::from_millis(self.slow.load(SeqCst) as u64));
        if self.broken.load(SeqCst) {
            return Err(12002);
        }
        let q = dns::question(m).unwrap();
        let mut r = match q.name.as_str() {
            "none.example" => dns_reply(m, 3, &[], false),
            "panic.example" => panic!("시험"),
            _ => dns_reply(m, 0, &[("192.0.2.7", 1)], false),
        };
        r[..2].fill(0);
        Ok(r)
    }
}

fn start(split: Split, rules: Rules, server: Option<Arc<Server>>) -> (Arc<Fake>, Engine) {
    let f = Fake::new();
    let e = Engine::start(f.clone(), server.map(|s| s as Arc<dyn Resolver>), split, rules);
    let t = Instant::now();
    while e.dns_waiting() && t.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(2));
    }
    (f, e)
}

fn ask(name: &str, id: u8, port: u16) -> Vec<u8> {
    let mut m = dns::ask(name, dns::A);
    m[1] = id;
    udp(false, port, 53, &m)
}

#[test]
fn hello_is_split_unless_excepted() {
    let rules = Rules { except: List::parse("naver.com"), ..Default::default() };
    for (mode, order) in [(Split::Normal, [0, 1, 2]), (Split::Reverse, [2, 1, 0])] {
        let (f, e) = start(mode, rules.clone(), None);
        let h = client_hello(Some("www.example.com"), 0, true);
        f.give(&tcp(false, &h, 0, 100, 0x18));
        let out = f.take(3);
        let mut all = vec![0; h.len()];
        let mut starts = Vec::new();
        for (q, outward) in &out {
            assert!(*outward && valid(q));
            let v = parse(q).unwrap();
            let at = u32::from_be_bytes(q[24..28].try_into().unwrap()) as usize - 100;
            starts.push(at);
            all[at..at + v.payload(q).len()].copy_from_slice(v.payload(q));
        }
        assert_eq!(all, h);
        let mut sorted = starts.clone();
        sorted.sort();
        assert_eq!(starts, order.map(|i| sorted[i]));

        let p = tcp(true, &client_hello(Some("mail.naver.com"), 0, true), 0, 1, 0x18);
        f.give(&p);
        assert_eq!(f.take(1)[0].0, p, "예외는 그대로");
        let p = tcp(false, &client_hello(None, 0, true), 0, 1, 0x18);
        f.give(&p);
        assert_eq!(f.take(1)[0].0, p, "이름 없는 접속은 그대로");
        assert_eq!(e.counts().split.load(SeqCst), 1);
    }
}

#[test]
fn only_listed_sites() {
    let rules = Rules { only: true, sites: List::parse("example.com"), ..Default::default() };
    let (f, _e) = start(Split::Normal, rules, Some(Arc::default()));
    let other = tcp(false, &client_hello(Some("other.net"), 0, true), 0, 1, 0x18);
    f.give(&other);
    assert_eq!(f.take(1)[0].0, other);
    f.give(&tcp(false, &client_hello(Some("a.example.com"), 0, true), 0, 1, 0x18));
    f.take(3);
    // 목록에 없는 이름은 원래 DNS 로.
    let p = ask("other.net", 1, 5000);
    f.give(&p);
    assert_eq!(f.take(1)[0], (p, true));
    // 주소를 모르는 QUIC 은 그대로, 목록에 있는 사이트의 주소면 돌려보낸다.
    let mut quic = udp(false, 6000, 443, &quic_first());
    quic[16..20].copy_from_slice(&[192, 0, 2, 7]);
    f.give(&quic);
    assert_eq!(f.take(1)[0], (quic.clone(), true));
    f.give(&ask("www.example.com", 2, 5001));
    assert!(!f.take(1)[0].1);
    f.give(&quic);
    let (r, outward) = f.take(1).remove(0);
    assert!(!outward && valid(&r));
    // 이름이 뒤 패킷에 있는 큰 ClientHello — 아는 주소면 나누고, 모르는 주소면 그대로 보낸다.
    let h = client_hello(Some("www.example.com"), 1700, false);
    let mut p = tcp(false, &h[..1400], 0, 1, 0x10);
    f.give(&p);
    assert!(f.take(2).iter().all(|q| q.0.len() <= 1280));
    p[16..20].copy_from_slice(&[192, 0, 2, 7]);
    f.give(&p);
    assert_eq!(f.take(3)[0].0.len(), 42);
}

#[test]
fn dns_answers_and_falls_back() {
    let s = Arc::new(Server::default());
    let (f, e) = start(Split::Normal, Rules { except: List::parse("naver.com"), ..Default::default() }, Some(s.clone()));
    f.give(&ask("www.example.com", 77, 5000));
    let (r, outward) = f.take(1).remove(0);
    let v = parse(&r).unwrap();
    assert!(!outward && valid(&r));
    assert_eq!((v.source_port(&r), v.target_port(&r), v.payload(&r)[1]), (53, 5000, 77));
    assert_eq!(&r[r.len() - 4..], &[192, 0, 2, 7]);

    for p in [ask("naver.com", 1, 5000), ask("printer", 1, 5000), ask("panic.example", 1, 5000)] {
        f.give(&p);
        assert_eq!(f.take(1)[0], (p, true));
    }
    // 바깥 DNS 에 물었으면 「없다」를 그대로, 공유기에 물었으면 공유기에도 묻는다.
    f.give(&ask("none.example", 1, 5000));
    assert!(!f.take(1)[0].1);
    let mut p = ask("none.example", 1, 5000);
    p[16..20].copy_from_slice(&[192, 168, 0, 1]);
    f.give(&p);
    assert_eq!(f.take(1)[0], (p, true));

    // 기다리는 사이 되풀이된 물음은 한 번만 답한다.
    s.slow.store(150, SeqCst);
    let p = ask("slow.example", 9, 5000);
    (0..3).for_each(|_| f.give(&p));
    std::thread::sleep(Duration::from_millis(200));
    f.take(1);
    s.slow.store(0, SeqCst);

    // 끊기면 물음을 원래 DNS 로 보내고, 세 번째부터는 기다리지 않는다. 다시 되면 저절로 돌아온다.
    s.broken.store(true, SeqCst);
    for i in 0..3 {
        let p = ask("x.example", 20 + i, 5000);
        f.give(&p);
        assert_eq!(f.take(1)[0], (p, true));
    }
    assert!(e.dns_waiting());
    s.broken.store(false, SeqCst);
    let t = Instant::now();
    while e.dns_waiting() {
        assert!(t.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(10));
    }
    f.give(&ask("x.example", 40, 5000));
    assert!(!f.take(1)[0].1);
}

/// 끌 때 기다리던 물음도 잃지 않고, 곧바로 끝난다.
#[test]
fn stopping_loses_nothing() {
    let s = Arc::new(Server::default());
    let (f, e) = start(Split::Normal, Rules::default(), Some(s.clone()));
    s.slow.store(500, SeqCst);
    for i in 0..40 {
        f.give(&ask("y.example", i, 5000));
    }
    std::thread::sleep(Duration::from_millis(30));
    let t = Instant::now();
    drop(e);
    assert!(t.elapsed() < Duration::from_millis(100));
    f.take(40);
}

#[test]
fn quic_goes_back_and_off_means_off() {
    let (f, _e) = start(Split::Normal, Rules::default(), None);
    for v6 in [false, true] {
        f.give(&udp(v6, 6000, 443, &quic_first()));
        let (r, outward) = f.take(1).remove(0);
        assert!(!outward && valid(&r));
    }
    f.give(&udp(false, 6000, 443, &[0xFF; 1200]));
    f.take(0);
    let p = ask("example.com", 1, 5000);
    f.give(&p);
    assert_eq!(f.take(1)[0], (p, true));
    let (f, _e) = start(Split::Off, Rules::default(), Some(Arc::default()));
    for p in [udp(false, 6000, 443, &quic_first()), tcp(false, &client_hello(Some("a.com"), 0, true), 0, 1, 0x18)] {
        f.give(&p);
        assert_eq!(f.take(1)[0], (p, true));
    }
    assert_eq!(filter(false, false), "false");
}

#[test]
fn address_matches_the_driver() {
    assert_eq!(std::mem::size_of::<Addr>(), 80);
    assert_eq!(Addr::new(true).bits, 0x20000);
}
