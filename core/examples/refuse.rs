//! 크롬이 QUIC 거절 답을 어떻게 받아들이는지 볼 때 쓰는 작은 서버: refuse <포트> [quiet]
//! `quiet` 이면 받기만 하고 답하지 않는다.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s = std::net::UdpSocket::bind(("127.0.0.1", a[1].parse().unwrap())).unwrap();
    let mut b = [0u8; 2000];
    let mut n = 0;
    while let Ok((len, from)) = s.recv_from(&mut b) {
        n += 1;
        println!("{n} {len}");
        if let Some(r) = dnsapp_core::quic::refuse(&b[..len]).filter(|_| a.len() < 3) {
            s.send_to(&r, from).unwrap();
        }
    }
}
