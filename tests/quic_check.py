"""진짜 크롬이 QUIC 거절 답을 받고 곧바로 포기하는지 본다. 따로 만든 빈 프로필로 화면 없이 띄운다(관리자 권한 필요 없음).
    cargo build --release --example refuse 뒤  python -X utf8 tests/quic_check.py <비어 있는 폴더>
"""
import json, pathlib, subprocess, sys, time
R = pathlib.Path(__file__).resolve().parent.parent
OUT = pathlib.Path(sys.argv[1]).resolve(); OUT.mkdir(parents=True, exist_ok=True)
CHROME = r'C:\Program Files\Google\Chrome\Application\chrome.exe'


def go(port, *quiet):
    s = subprocess.Popen([str(R / 'target/release/examples/refuse.exe'), str(port), *quiet], stdout=subprocess.DEVNULL)
    log = OUT / f'{port}.json'
    c = subprocess.Popen([CHROME, '--headless=new', '--disable-gpu', '--no-first-run', f'--user-data-dir={OUT / str(port)}', f'--log-net-log={log}',
                          f'--origin-to-force-quic-on=127.0.0.1:{port}', '--timeout=12000', '--dump-dom', f'https://127.0.0.1:{port}/'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try: c.wait(25)
    except subprocess.TimeoutExpired: c.kill()
    s.kill(); time.sleep(.5)
    text = log.read_text('utf8').rstrip().rstrip(',')
    try: d = json.loads(text)
    except ValueError: d = json.loads(text + ']}')
    k = d['constants']; names = {v: n for n, v in k['logEventTypes'].items()}; errors = {v: n for n, v in k['netError'].items()}; q = {v: n for n, v in k.get('quicError', {}).items()}
    ev = [(int(e['time']), names[e['type']], e.get('params', {})) for e in d['events']]
    first = next((t for t, n, _ in ev if n == 'QUIC_SESSION_PACKET_SENT'), None)
    end = next(((t, p) for t, n, p in ev if n == 'QUIC_SESSION_CLOSED' and first and t >= first), None)
    return None if not end else (end[0] - first, q.get(end[1].get('quic_error'), end[1].get('quic_error')), end[1].get('details', '')[:90])


import concurrent.futures as cf
with cf.ThreadPoolExecutor() as x: a, b = x.map(lambda v: go(*v), [(44331,), (44332, 'quiet')])
print('거절하면   ', a); print('답이 없으면', b)
sys.exit(not (a and a[0] < 100))
