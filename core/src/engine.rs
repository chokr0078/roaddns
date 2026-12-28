//! 골라낸 패킷을 어떻게 할지 정한다. 드라이버와 DNS 서버는 바깥에서 받으므로 가짜로 바꿔 시험할 수 있다.
//!
//! 여기까지 오는 것은 접속을 시작하는 패킷과 DNS 물음뿐이다. 나머지는 드라이버가 건드리지 않는다.

use crate::dns::{self, Question};
use crate::doh::Resolver;
use crate::hello::{self, Hello};
use crate::packet::{self, View, PIECE, TCP, UDP};
use crate::quic;
use crate::rules::{local_address, local_name, own_dns, Rules};
use std::collections::HashSet;
use std::net::IpAddr;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

/// WinDivert 의 `WINDIVERT_ADDRESS`(80바이트).
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct Addr {
    pub time: i64,
    pub bits: u32,
    pub reserved: u32,
    pub data: [u8; 64],
}

const OUTBOUND: u32 = 1 << 17;
const SUMS: u32 = 7 << 21;

impl Addr {
    pub fn new(outbound: bool) -> Addr {
        Addr { time: 0, bits: if outbound { OUTBOUND } else { 0 }, reserved: 0, data: [0; 64] }
    }
    pub fn outbound(&self) -> bool {
        self.bits & OUTBOUND != 0
    }
    /// 검사합을 모두 맞춰 적었다는 표시를 붙인다.
    fn summed(mut self) -> Addr {
        self.bits |= SUMS;
        self
    }
    /// 바깥에서 들어온 것처럼.
    fn inward(mut self) -> Addr {
        self.bits &= !OUTBOUND;
        self.summed()
    }
}

/// 패킷을 받고 보내는 곳.
pub trait Wire: Send + Sync {
    /// 다음 패킷. 닫혔으면 `None`.
    fn recv(&self, buffer: &mut [u8]) -> Option<(usize, Addr)>;
    fn send(&self, packet: &[u8], addr: &Addr);
    /// 받기를 끝낸다. 이미 받아 둔 것은 마저 나온다.
    fn close(&self);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Split {
    Off,
    Normal,
    /// 뒤 조각부터 보낸다.
    Reverse,
}

impl Split {
    pub fn name(self) -> &'static str {
        match self {
            Split::Off => "off",
            Split::Normal => "normal",
            Split::Reverse => "reverse",
        }
    }
    pub fn from_name(s: &str) -> Split {
        match s {
            "off" => Split::Off,
            "reverse" => Split::Reverse,
            _ => Split::Normal,
        }
    }
}

/// 드라이버에 줄 거르개. 여기에 맞지 않는 패킷은 프로그램까지 오지 않는다.
pub fn filter(split: bool, dns: bool) -> String {
    let mut any = Vec::new();
    if split {
        any.push("(tcp.DstPort == 443 and tcp.PayloadLength > 5 and tcp.Payload[0] == 0x16 and tcp.Payload[1] == 3 and tcp.Payload[5] == 1)");
        any.push("(udp.DstPort == 443 and udp.PayloadLength >= 1200 and udp.Payload[0] >= 0xC0)");
    }
    if dns {
        any.push("(udp.DstPort == 53 and udp.PayloadLength > 16)");
    }
    match any.is_empty() {
        true => "false".into(),
        false => format!("outbound and !loopback and !impostor and ({})", any.join(" or ")),
    }
}

/// 켜져 있는 동안의 숫자. 저장하지 않는다.
#[derive(Default)]
pub struct Counts {
    pub split: AtomicU64,
    pub dns: AtomicU64,
    pub quic: AtomicU64,
    /// 암호화 DNS 가 답하지 않아 평소 DNS 로 보낸 물음.
    pub plain: AtomicU64,
}

struct Job {
    packet: Vec<u8>,
    view: View,
    addr: Addr,
    q: Question,
    key: Key,
}

type Key = (IpAddr, u16, [u8; 2]);

struct Inner {
    wire: Arc<dyn Wire>,
    resolver: Option<Arc<dyn Resolver>>,
    split: Split,
    rules: Rules,
    counts: Counts,
    /// 암호화 DNS 가 답하고 있는지. 아니면 물음을 그대로 내보낸다.
    ready: AtomicBool,
    fails: AtomicU32,
    stop: Mutex<bool>,
    wake: Condvar,
    /// 지금 묻고 있는 것. 윈도가 답을 기다리다 같은 물음을 다시 보내면 버린다.
    asking: Mutex<HashSet<Key>>,
    /// 암호화 DNS 로 알아낸, 적용할 사이트의 주소. 패킷에서 이름을 볼 수 없을 때 이것으로 판단한다.
    known: Mutex<HashSet<IpAddr>>,
}

pub struct Engine {
    inner: Arc<Inner>,
    receiver: Option<JoinHandle<()>>,
}

const WORKERS: usize = 6;

impl Engine {
    pub fn start(wire: Arc<dyn Wire>, resolver: Option<Arc<dyn Resolver>>, split: Split, rules: Rules) -> Engine {
        let inner = Arc::new(Inner {
            wire,
            resolver,
            split,
            rules,
            counts: Counts::default(),
            ready: AtomicBool::new(false),
            fails: AtomicU32::new(0),
            stop: Mutex::new(false),
            wake: Condvar::new(),
            asking: Mutex::default(),
            known: Mutex::default(),
        });
        let (tx, rx) = sync_channel::<Job>(256);
        let rx = Arc::new(Mutex::new(rx));
        let spawn = |f: Box<dyn FnOnce() + Send>| Builder::new().stack_size(1 << 20).spawn(f).expect("스레드");
        if inner.resolver.is_some() {
            for _ in 0..WORKERS {
                let (i, rx) = (inner.clone(), rx.clone());
                spawn(Box::new(move || i.work(&rx)));
            }
            let i = inner.clone();
            spawn(Box::new(move || i.probe()));
        }
        let i = inner.clone();
        let receiver = Some(spawn(Box::new(move || i.receive(tx))));
        Engine { inner, receiver }
    }

    pub fn counts(&self) -> &Counts {
        &self.inner.counts
    }

    /// 암호화 DNS 를 쓰기로 했는데 아직(또는 지금) 답하지 않는지.
    pub fn dns_waiting(&self) -> bool {
        self.inner.resolver.is_some() && !self.inner.ready.load(Relaxed)
    }

    /// 받기 스레드가 살아 있는지. 드라이버가 갑자기 닫히면 거짓이 된다.
    pub fn alive(&self) -> bool {
        self.receiver.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        *lock(&self.inner.stop) = true;
        self.inner.wake.notify_all();
        self.inner.wire.close();
        // 받기만 끝나면 드라이버는 더 붙잡지 않는다. DNS 답을 기다리는 스레드는 남은 물음을 내보낸 뒤
        // 스스로 끝나므로 기다리지 않는다 — 서버가 느리면 창이 몇 초 멈춘다.
        if let Some(t) = self.receiver.take() {
            let _ = t.join();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn receive(&self, jobs: SyncSender<Job>) {
        let mut buffer = vec![0u8; 65536 + 64];
        while let Some((n, addr)) = self.wire.recv(&mut buffer) {
            let p = &buffer[..n];
            // 읽다가 잘못되더라도 접속은 되어야 한다. 손대지 않은 패킷을 그대로 보낸다.
            let done = catch_unwind(AssertUnwindSafe(|| self.handle(p, &addr, &jobs))).unwrap_or(false);
            if !done {
                self.wire.send(p, &addr);
            }
        }
    }

    /// 패킷을 처리했으면 참. 거짓이면 그대로 내보낸다.
    fn handle(&self, p: &[u8], addr: &Addr, jobs: &SyncSender<Job>) -> bool {
        let Some(v) = packet::parse(p) else { return false };
        match (v.proto, v.target_port(p)) {
            _ if !addr.outbound() => false,
            (TCP, 443) if self.split != Split::Off => self.on_hello(p, &v, addr),
            (UDP, 443) if self.split != Split::Off => self.on_quic(p, &v, addr),
            (UDP, 53) => self.on_dns(p, v, addr, jobs),
            _ => false,
        }
    }

    fn on_hello(&self, p: &[u8], v: &View, addr: &Addr) -> bool {
        let cuts = match hello::read(v.payload(p)) {
            Hello::Name(name, at) if self.rules.applies(&name) => {
                self.counts.split.fetch_add(1, Relaxed);
                vec![2, hello::cut(&name, &at)]
            }
            // 크롬처럼 큰 ClientHello 는 두 패킷으로 오고 이름이 뒤 패킷에 있을 때가 있다. 뒤 패킷은 여기 오지
            // 않으므로 앞 패킷만 나눠, 두 패킷을 모아 읽기 어렵게 한다.
            Hello::Partial if lock(&self.known).contains(&v.target(p)) => {
                self.counts.split.fetch_add(1, Relaxed);
                vec![2]
            }
            Hello::Other => return false,
            // 예외이거나 이름을 모르는 접속. 랜카드 몫으로 남겨진 큰 패킷만 보통 크기로 나눈다.
            _ if p.len() <= PIECE + 80 => return false,
            _ => vec![],
        };
        let mut parts = packet::split(p, v, &cuts);
        if self.split == Split::Reverse && !cuts.is_empty() {
            parts.reverse();
        }
        let a = addr.summed();
        for q in &parts {
            self.wire.send(q, &a);
        }
        true
    }

    /// HTTP/3 은 첫 패킷을 거절한다. 브라우저는 곧바로 일반 HTTPS 로 접속한다.
    fn on_quic(&self, p: &[u8], v: &View, addr: &Addr) -> bool {
        if self.rules.only && self.resolver.is_some() && !lock(&self.known).contains(&v.target(p)) {
            return false;
        }
        self.counts.quic.fetch_add(1, Relaxed);
        // 모양이 다르면 답 없이 버린다.
        if let Some(b) = quic::refuse(v.payload(p)) {
            self.wire.send(&packet::udp_reply(p, v, &b), &addr.inward());
        }
        true
    }

    fn on_dns(&self, p: &[u8], v: View, addr: &Addr, jobs: &SyncSender<Job>) -> bool {
        if self.resolver.is_none() || !self.ready.load(Relaxed) || own_dns(v.target(p)) {
            return false;
        }
        let body = v.payload(p);
        let Some(q) = dns::question(body) else { return false };
        if local_name(&q.name) || !self.rules.applies(&q.name) {
            return false;
        }
        let key = (v.source(p), v.source_port(p), [body[0], body[1]]);
        if !lock(&self.asking).insert(key) {
            return true;
        }
        let sent = jobs.try_send(Job { packet: p.to_vec(), view: v, addr: *addr, q, key }).is_ok();
        if !sent {
            lock(&self.asking).remove(&key);
        }
        sent
    }

    fn work(&self, jobs: &Mutex<Receiver<Job>>) {
        loop {
            let next = lock(jobs).recv();
            let Ok(job) = next else { return };
            let reply = catch_unwind(AssertUnwindSafe(|| self.resolve(&job))).unwrap_or(None);
            lock(&self.asking).remove(&job.key);
            match reply {
                Some(body) => {
                    self.counts.dns.fetch_add(1, Relaxed);
                    self.wire.send(&packet::udp_reply(&job.packet, &job.view, &body), &job.addr.inward());
                }
                None => self.wire.send(&job.packet, &job.addr),
            }
        }
    }

    /// `None` 이면 원래 DNS 에 묻는다.
    fn resolve(&self, job: &Job) -> Option<Vec<u8>> {
        // 멈춘 뒤에 남은 것과, 줄을 서 있는 사이 연결이 끊긴 것은 기다리지 않고 바로 원래 DNS 로.
        if *lock(&self.stop) || !self.ready.load(Relaxed) {
            return None;
        }
        let ask = job.view.payload(&job.packet);
        let got = self.resolver.as_ref()?.query(ask).ok().and_then(|b| {
            let a = dns::answer(&b, &job.q)?;
            // 2 는 서버 쪽 고장, 5 는 거절.
            (!matches!(a.code, 2 | 5)).then_some((b, a))
        });
        let Some((body, a)) = got else {
            self.counts.plain.fetch_add(1, Relaxed);
            if self.fails.fetch_add(1, Relaxed) >= 2 {
                self.ready.store(false, Relaxed);
                self.wake.notify_all();
            }
            return None;
        };
        self.fails.store(0, Relaxed);
        // 공유기나 회사 DNS 만 아는 이름일 수 있다.
        if a.code == 3 && local_address(job.view.target(&job.packet)) {
            return None;
        }
        let mut k = lock(&self.known);
        if k.len() > 4096 {
            k.clear();
        }
        k.extend(&a.addresses);
        drop(k);
        let mut out = dns::fit(&body, &job.q, dns::room(ask, &job.q))?;
        out[..2].copy_from_slice(&ask[..2]);
        Some(out)
    }

    /// 암호화 DNS 가 답할 때만 켜 두고, 끊기면 다시 될 때까지 되풀이해 확인한다.
    fn probe(&self) {
        let mut wait = 1;
        let mut stop = lock(&self.stop);
        while !*stop {
            if self.ready.load(Relaxed) {
                wait = 1;
                stop = self.wake.wait_timeout(stop, Duration::from_secs(60)).unwrap_or_else(|e| e.into_inner()).0;
                continue;
            }
            drop(stop);
            let ask = dns::ask("www.wikipedia.org", dns::A);
            let q = dns::question(&ask).unwrap();
            let good = catch_unwind(AssertUnwindSafe(|| {
                self.resolver.as_ref().unwrap().query(&ask).ok().and_then(|b| dns::answer(&b, &q)).is_some_and(|a| a.code == 0)
            }))
            .unwrap_or(false);
            stop = lock(&self.stop);
            if good {
                self.fails.store(0, Relaxed);
                self.ready.store(true, Relaxed);
            } else if !*stop {
                stop = self.wake.wait_timeout(stop, Duration::from_secs(wait)).unwrap_or_else(|e| e.into_inner()).0;
                wait = (wait * 2).min(15);
            }
        }
    }
}
