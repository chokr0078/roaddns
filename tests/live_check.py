"""진짜 드라이버로 접속 시험. 관리자 권한이 필요하고 1분쯤 걸린다. 결과는 준 파일에 적는다.
    python -X utf8 tests/live_check.py <결과 파일> [열리지 않는 사이트 이름]

시크릿DNS 는 먼저 트레이에서 끝내 둔다(강제로 끄면 2.2.0 드라이버가 멈출 수 있어 여기서 끄지 않는다). 끝나거나 중간에 잘못되어도 다시 켜 준다. PC 의 DNS 설정은 읽기만 한다.
"""
import ctypes, os, pathlib, shutil, socket, ssl, statistics, struct, subprocess, sys, tempfile, threading, time, urllib.request
R = pathlib.Path(__file__).resolve().parent.parent
DIST = R / 'dist/열리길'; EXE = DIST / 'RoadDNS.exe'
OUT = pathlib.Path(sys.argv[1]).resolve(); BLOCKED = ''
log = OUT.open('w', encoding='utf8'); good = bad = 0


def say(*a):
    print(*a); print(*a, file=log, flush=True)


def ok(what, value, note=''):
    global good, bad
    good, bad = good + bool(value), bad + (not value); say(' ' if value else ' ✗', what, note)


def cmd(*a): return subprocess.run(a, capture_output=True, text=True, errors='replace').stdout
def ps(s): return cmd('powershell', '-NoProfile', '-Command', s).strip()


SITES = ['www.google.com', 'www.wikipedia.org', 'github.com', 'www.daum.net', 'www.cloudflare.com', 'www.microsoft.com', 'www.yes24.com', 'www.kyobobook.co.kr']


def ask(server, name, kind=1, wait=2.0):
    s = socket.socket(socket.AF_INET6 if ':' in server else socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(wait)
    q = os.urandom(2) + b'\1\0\0\1\0\0\0\0\0\0' + b''.join(bytes([len(p)]) + p.encode() for p in name.split('.')) + b'\0' + struct.pack('>HH', kind, 1)
    t = time.perf_counter()
    try:
        s.sendto(q, (server, 53)); r = s.recvfrom(4096)[0]
        return (r[:2] == q[:2] and r[3] & 15 == 0 and struct.unpack('>H', r[6:8])[0] > 0), (time.perf_counter() - t) * 1000
    except OSError: return False, 0
    finally: s.close()


def tls(host, big=False, wait=5):
    t = time.perf_counter()
    try:
        with socket.create_connection((host, 443), wait) as c:
            x = ssl.create_default_context()
            if big: x.set_alpn_protocols(['h2'] + ['x' * 200 + str(i) for i in range(9)])      # 크롬처럼 큰 첫 패킷
            t = time.perf_counter()
            with x.wrap_socket(c, server_hostname=host) as s: s.version()
        return (time.perf_counter() - t) * 1000
    except OSError as e: return e


def times():
    v = [x for h in SITES for x in (tls(h) for _ in range(3)) if not isinstance(x, OSError)]
    return len(v), statistics.median(v) if v else 0


def speed():
    t = time.perf_counter(); q = urllib.request.Request('https://speed.cloudflare.com/__down?bytes=80000000', headers={'User-Agent': 'curl/8'})
    n = sum(len(b) for b in iter(lambda r=urllib.request.urlopen(q, timeout=20): r.read(1 << 20), b''))
    return n * 8 / 1e6 / (time.perf_counter() - t)


class Sniff:
    """열리길보다 뒤에서 엿보기만 해, 실제로 나가는 첫 패킷 조각을 모은다."""
    def __enter__(self):
        self.d = ctypes.CDLL(str(DIST / 'WinDivert.dll'), use_last_error=True); self.d.WinDivertOpen.restype = ctypes.c_void_p
        self.h = ctypes.c_void_p(self.d.WinDivertOpen(b'outbound and !loopback and tcp.DstPort == 443 and tcp.PayloadLength > 0', 0, ctypes.c_int16(-1000), ctypes.c_uint64(1 | 4)))
        self.got = []; self.t = threading.Thread(target=self.run, daemon=True); self.t.start(); return self
    def run(self):
        b, n, a = ctypes.create_string_buffer(70000), ctypes.c_uint(), ctypes.create_string_buffer(80)
        while self.d.WinDivertRecv(self.h, b, 70000, ctypes.byref(n), a): self.got.append(b.raw[:n.value])
    def __exit__(self, *_):
        time.sleep(.2); self.d.WinDivertShutdown(self.h, 3); self.t.join(2); self.d.WinDivertClose(self.h)


def body(p):
    l4 = 40 if p[0] >> 4 == 6 else (p[0] & 15) * 4
    return struct.unpack('>H', p[l4:l4 + 2])[0], struct.unpack('>I', p[l4 + 4:l4 + 8])[0], p[l4 + (p[l4 + 12] >> 4) * 4:]


def pieces(host, big=False):
    with Sniff() as s:
        time.sleep(.2); r = tls(host, big)
    flows = {}
    for p in s.got:
        port, seq, b = body(p); flows.setdefault(port, []).append((seq, b, len(p)))
    for f in flows.values():
        base = min(x[0] for x in f); whole = b''.join(x[1] for x in sorted(f)); n = 5 + int.from_bytes(whole[3:5], 'big')
        if whole[:1] == b'\x16' and host.encode() in whole[:n]:
            f = [x for x in f if x[0] - base < n]
            return r, [len(x[1]) for x in f], any(host.encode() in x[1] for x in f), max(x[2] for x in f)
    return r, [], True, 0


NOWHERE, NOWHERE6 = '192.0.2.53', '2001:db8::53'     # 아무도 답하지 않는 주소. 답이 오면 열리길이 답한 것이다.
settings = lambda: ps('Get-DnsClientServerAddress | Sort-Object InterfaceIndex,AddressFamily | ForEach-Object { "$($_.InterfaceIndex) $($_.AddressFamily) $($_.ServerAddresses)" }; Get-DnsClientDohServerAddress | Out-String')
running = lambda n: n.lower() in cmd('tasklist', '/fi', f'imagename eq {n}').lower()


def start(**kw):
    s = {'on': 1, 'split': 'normal', 'dns': 'cloudflare', 'only': 0, 'lang': 'ko', 'told': 1, **kw}
    (DATA / 'settings.txt').write_text('\r\n'.join(f'{k}={v}' for k, v in s.items()), 'utf8'); (DATA / 'exceptions.txt').write_text('naver.com\r\n', 'utf8')
    p = subprocess.Popen([str(EXE), '/tray'], env={**os.environ, 'DNSAPP_DATA': str(DATA)})
    t = time.time()
    while time.time() - t < 8 and s['dns'] != 'off' and not ask(NOWHERE, 'github.com', wait=.3)[0]: pass
    return p


def title():
    u = ctypes.windll.user32; u.FindWindowW.restype = u.GetDlgItem.restype = ctypes.c_void_p; u.GetDlgItem.argtypes = [ctypes.c_void_p, ctypes.c_int]
    u.SendMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_void_p]
    b = ctypes.create_unicode_buffer(300); u.SendMessageW(u.GetDlgItem(u.FindWindowW('DnsAppWindow', None), 100), 13, 300, ctypes.cast(b, ctypes.c_void_p)); return b.value


def quit_(p):
    u = ctypes.windll.user32; u.FindWindowW.restype = ctypes.c_void_p; u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
    u.PostMessageW(u.FindWindowW('DnsAppWindow', None), 0x111, 301, 0)
    try: return p.wait(6) == 0
    except subprocess.TimeoutExpired: p.kill(); return False


def main():
    say('시작 전 설정을 적어 둠'); before = settings()
    n0, m0 = times(); v0 = speed(); say(f'아무것도 켜지 않음: 접속 {n0}/24, TLS 가운데값 {m0:.1f}ms, 내려받기 {v0:.0f}Mbps')
    if BLOCKED: say('  막힌 사이트:', tls(BLOCKED))
    ok('답이 없는 주소에는 답이 없음', not ask(NOWHERE, 'github.com', wait=1)[0])

    t = time.perf_counter(); p = start(); say(f'열리길 켬: 암호화 DNS 가 답하기까지 {time.perf_counter() - t:.2f}초')
    say(' ', title()); path = cmd('sc', 'qc', 'WinDivert'); ok('우리 드라이버가 올라감', 'dns-app' in path)
    if '켜져' not in title(): return say('켜지지 않아 나머지는 하지 않음')
    r = [ask(NOWHERE, x) for x in ('www.wikipedia.org', 'www.google.com', 'github.com', 'www.daum.net')]
    ok('암호화 DNS 가 대신 답함', all(x[0] for x in r), f'{[round(x[1]) for x in r]}ms')
    ok('IPv6 주소도', ask(NOWHERE, 'www.google.com', 28)[0])
    if ask('2001:4860:4860::8888', 'github.com', wait=1)[0]: ok('IPv6 DNS 서버', ask(NOWHERE6, 'github.com')[0])
    else: say('  IPv6 인터넷이 없어 IPv6 접속은 확인하지 못함')
    ok('예외 사이트는 원래 DNS 로', not ask(NOWHERE, 'www.naver.com', wait=1)[0])
    ok('윈도 이름 찾기', socket.gethostbyname('www.wikipedia.org'))
    for host, big in (('www.wikipedia.org', False), ('www.wikipedia.org', True), ('github.com', True)):
        x, sizes, seen, top = pieces(host, big)
        ok(f'{host} 나뉘어 나감', not isinstance(x, OSError) and len(sizes) > 2 and not seen and top <= 1500, f'조각 {sizes}, {x if isinstance(x, OSError) else round(x)}ms')
    x, sizes, seen, _ = pieces('www.naver.com'); ok('예외는 나누지 않음', seen and not isinstance(x, OSError), f'조각 {sizes}')
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(1); s.connect((socket.gethostbyname('www.google.com'), 443)); t = time.perf_counter(); s.send(b'\xc3\0\0\0\1\x08' + b'\1' * 8 + b'\3\7\7\7' + bytes(1232))
    try: back = '' if s.recv(2000)[1:9] == b'\0\0\0\0\3\7\7\7' else '다른 답이 옴'
    except OSError as e: back = repr(e)
    ok('QUIC 은 곧바로 거절', not back, back or f'{(time.perf_counter() - t) * 1000:.1f}ms')
    n1, m1 = times(); v1 = speed(); ok('접속', n1 >= n0, f'{n1}/24, TLS 가운데값 {m1:.1f}ms, 내려받기 {v1:.0f}Mbps')
    if BLOCKED: x = tls(BLOCKED); ok(f'막힌 사이트 {BLOCKED}', not isinstance(x, OSError), str(x))
    say('  메모리(작업 집합 / 혼자 쓰는 것 MB):', ps(f'$p=Get-Process -Id {p.pid}; "{{0:n1}} / {{1:n1}}" -f ($p.WorkingSet64/1MB),($p.PrivateMemorySize64/1MB)'))
    ok('켜 둔 동안에도 DNS 설정은 그대로', settings() == before)

    p.kill(); p.wait(); t = time.perf_counter(); x = tls('www.wikipedia.org'); ok('강제로 끝낸 바로 뒤 접속', not isinstance(x, OSError), f'{(time.perf_counter() - t) * 1000:.0f}ms')
    cmd('ipconfig', '/flushdns'); ok('이름 찾기', socket.gethostbyname('github.com')); ok('손을 완전히 뗌', not ask(NOWHERE, 'github.com', wait=1)[0]); ok('DNS 설정 그대로', settings() == before)

    p = start(split='reverse'); x, sizes, seen, _ = pieces('github.com'); ok('강하게', not isinstance(x, OSError) and not seen and len(sizes) > 2, f'조각 {sizes}')
    if BLOCKED: say('  막힌 사이트(강하게):', tls(BLOCKED))
    ok('끝내기', quit_(p)); time.sleep(1); ok('드라이버도 내려감', 'RUNNING' not in cmd('sc', 'query', 'WinDivert')); ok('끝낸 뒤 접속', not isinstance(tls('github.com'), OSError)); ok('DNS 설정 그대로', settings() == before)


if __name__ == '__main__':
    if not ctypes.windll.shell32.IsUserAnAdmin(): sys.exit('관리자 권한으로 켜 주세요')
    BLOCKED = sys.argv[2] if len(sys.argv) > 2 else input('시크릿DNS 없이는 열리지 않던 사이트 이름(없으면 그냥 Enter): ').strip().removeprefix('https://').split('/')[0]
    DATA = pathlib.Path(tempfile.mkdtemp(prefix='dnsapp-live-')); secret = 'SecretDNSTaskMachine' in cmd('schtasks', '/query', '/tn', 'SecretDNSTaskMachine')
    try:
        if running('RoadDNS.exe'): sys.exit('열리길을 먼저 끝내 주세요')
        if running('SecretDNS.exe'): secret = False; sys.exit('시크릿DNS 를 트레이에서 먼저 끝내 주세요')
        cmd('sc', 'stop', 'WinDivert'); time.sleep(1); say('남은 WinDivert:', 'RUNNING' in cmd('sc', 'query', 'WinDivert'))
        main()
    except Exception as e:
        import traceback; bad += 1; say(traceback.format_exc())
    finally:
        if running('RoadDNS.exe'): cmd('taskkill', '/im', 'RoadDNS.exe', '/f')
        if secret: cmd('schtasks', '/run', '/tn', 'SecretDNSTaskMachine'); time.sleep(2); say('시크릿DNS 를 다시 띄움:', running('SecretDNS.exe'), '— 끄기 전에 꺼짐으로 두셨으면 창에서 켜 주세요')
        for f in DATA.iterdir(): f.unlink()
        DATA.rmdir(); say(f'{good}개 통과, {bad}개 실패'); log.close()
