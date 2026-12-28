"""드라이버를 올리지 않고 WinDivert.dll 의 도우미 함수로 거르개를 확인한다(관리자 권한 필요 없음).
    python -X utf8 tests/filter_check.py
"""
import ctypes, pathlib, re, struct, sys
R = pathlib.Path(__file__).resolve().parent.parent
D = ctypes.CDLL(str(R / 'driver/WinDivert.dll'), use_last_error=True)
src = (R / 'core/src/engine.rs').read_text('utf8')
parts = re.findall(r'any\.push\("(.+?)"\)', src)
F = f'outbound and !loopback and !impostor and ({" or ".join(parts)})'.encode()
assert len(parts) == 3
err, pos, obj = ctypes.c_char_p(), ctypes.c_uint(), ctypes.create_string_buffer(8192)
ok = D.WinDivertHelperCompileFilter(F, 0, obj, 8192, ctypes.byref(err), ctypes.byref(pos))
print('거르개 읽기', bool(ok), err.value, pos.value)
if not ok: sys.exit(1)


def pack(proto, port, body, v6=False):
    l4 = struct.pack('>HHIIBBHHH', 5000, port, 1, 1, 0x50, 0x18, 100, 0, 0) if proto == 6 else struct.pack('>HHHH', 5000, port, 8 + len(body), 0)
    l4 += body
    if v6: return struct.pack('>IHBB', 0x60000000, len(l4), proto, 64) + b'\x20\x01' + bytes(13) + b'\x01' + b'\x20\x01' + bytes(13) + b'\x02' + l4
    return struct.pack('>BBHHHBBH4s4s', 0x45, 0, 20 + len(l4), 1, 0, 64, proto, 0, b'\xc0\xa8\0\x02', b'\x01\x01\x01\x01') + l4


def hit(p, bits=1 << 17):
    a = ctypes.create_string_buffer(struct.pack('<qII', 0, bits | (1 << 20 if p[0] >> 4 == 6 else 0), 0) + bytes(64), 80)
    return bool(D.WinDivertHelperEvalFilter(F, p, len(p), a))


hello = b'\x16\x03\x01\x02\0\x01' + bytes(500)
dns = bytes(12) + b'\x01a\x02kr\0\0\x01\0\x01'
OUT, LOOP, OURS = 1 << 17, 1 << 18, 1 << 19
cases = [('ClientHello', pack(6, 443, hello), OUT, 1), ('ClientHello v6', pack(6, 443, hello, True), OUT, 1), ('접속 뒤의 자료', pack(6, 443, b'\x17\x03\x03' + bytes(900)), OUT, 0),
         ('빈 ACK', pack(6, 443, b''), OUT, 0), ('ServerHello 모양', pack(6, 443, b'\x16\x03\x03\0\x50\x02' + bytes(80)), OUT, 0), ('다른 포트', pack(6, 8443, hello), OUT, 0),
         ('들어오는 것', pack(6, 443, hello), 0, 0), ('PC 안', pack(6, 443, hello), OUT | LOOP, 0), ('다시 넣은 것', pack(6, 443, hello), OUT | OURS, 0),
         ('QUIC 첫 패킷', pack(17, 443, b'\xc3' + bytes(1249)), OUT, 1), ('QUIC v6', pack(17, 443, b'\xc3' + bytes(1249), True), OUT, 1),
         ('QUIC 자료', pack(17, 443, b'\x43' + bytes(1249)), OUT, 0), ('작은 QUIC', pack(17, 443, b'\xe3' + bytes(60)), OUT, 0),
         ('DNS', pack(17, 53, dns), OUT, 1), ('DNS v6', pack(17, 53, dns, True), OUT, 1), ('TCP DNS', pack(6, 53, dns), OUT, 0)]
bad = [n for n, p, b, want in cases if hit(p, b) != bool(want)]
print(f'{len(cases) - len(bad)}개 통과, {len(bad)}개 실패', *bad); sys.exit(bool(bad))
