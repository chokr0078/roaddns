//! HTTP/3(QUIC) 접속을 곧바로 그만두게 하는 답.
//!
//! 첫 패킷을 그냥 버리면 브라우저가 답을 기다리느라 늦어진다. 「내가 아는 버전은 이것뿐」이라고
//! 아무도 쓰지 않는 버전을 알려 주면(RFC 9000 6절) 브라우저는 바로 포기하고 일반 HTTPS 로 접속한다.

/// QUIC 첫 패킷에 대한 버전 협상 답. 모양이 다르면 `None`.
pub fn refuse(p: &[u8]) -> Option<Vec<u8>> {
    // 0 은 버전 협상 답 자신이다. 답에 다시 답하지 않는다.
    if p.first()? & 0xC0 != 0xC0 || p.get(1..5)? == [0; 4] {
        return None;
    }
    let n = *p.get(5)? as usize;
    let to = p.get(6..6 + n)?;
    let m = *p.get(6 + n)? as usize;
    let from = p.get(7 + n..7 + n + m)?;
    if n > 20 || m > 20 {
        return None;
    }
    let mut out = vec![0xC0, 0, 0, 0, 0, m as u8];
    out.extend_from_slice(from);
    out.push(n as u8);
    out.extend_from_slice(to);
    // ?a?a?a?a 는 실제로 쓰지 않기로 정해 둔 번호.
    out.extend_from_slice(if p[1] == 0x5A { &[0x6A; 4] } else { &[0x5A; 4] });
    Some(out)
}
