"""진짜 창을 화면 밖에 띄워 눌러 본다. 드라이버·예약 작업·관리자 권한은 건드리지 않는다.
    python -X utf8 tests/window_check.py <비어 있는 폴더>
"""
import ctypes, os, pathlib, shutil, subprocess, sys, time
from ctypes import wintypes as w
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'tools')); import make_release
OUT = pathlib.Path(sys.argv[1]).resolve(); OUT.mkdir(parents=True, exist_ok=True)
assert not any(OUT.iterdir()), '빈 폴더를 주세요'
DATA = OUT / 'data'; DATA.mkdir()
EXE = OUT / 'app/RoadDNS.exe'; EXE.parent.mkdir(); shutil.copy(ROOT / 'target/release/dnsapp.exe', EXE)      # 업데이트가 바꿔도 되는 사본
SECRET = 'naver.com\r\nhometax.go.kr\r\nsmartstore.naver.com\r\n'; (DATA / 'WhiteList.txt').write_bytes(SECRET.encode())
ENV = {**os.environ, 'DNSAPP_TEST': str(DATA)}
u, g, k = ctypes.windll.user32, ctypes.windll.gdi32, ctypes.windll.kernel32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
for f in (u.FindWindowW, u.GetDlgItem, u.GetWindowDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap, g.SelectObject):
    f.restype = ctypes.c_void_p
u.GetDlgItem.argtypes = [w.HWND, ctypes.c_int]
u.SendMessageW.argtypes = [w.HWND, w.UINT, ctypes.c_size_t, ctypes.c_void_p]; u.SendMessageW.restype = ctypes.c_ssize_t
u.PostMessageW.argtypes = [w.HWND, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t]
u.SetWindowPos.argtypes = [w.HWND, w.HWND] + [ctypes.c_int] * 4 + [w.UINT]
for f, a in ((u.GetWindowRect, [w.HWND, ctypes.c_void_p]), (u.PrintWindow, [w.HWND, w.HDC, w.UINT]), (u.GetWindowDC, [w.HWND]), (u.ReleaseDC, [w.HWND, w.HDC]),
             (g.CreateCompatibleDC, [w.HDC]), (g.CreateCompatibleBitmap, [w.HDC, ctypes.c_int, ctypes.c_int]), (g.SelectObject, [w.HDC, w.HGDIOBJ]),
             (g.DeleteObject, [w.HGDIOBJ]), (g.DeleteDC, [w.HDC]), (g.GetDIBits, [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]),
             (u.IsWindowVisible, [w.HWND]), (u.ShowWindow, [w.HWND, ctypes.c_int]), (u.GetWindowThreadProcessId, [w.HWND, ctypes.c_void_p]), (u.GetGuiResources, [w.HANDLE, w.DWORD])):
    f.argtypes = a
good = bad = 0


def ok(what, value, note=''):
    global good, bad
    if value: good += 1
    else: bad += 1; print('  ✗', what, note)


def until(f, sec=5):
    t = time.time()
    while time.time() - t < sec:
        v = f()
        if v: return v
        time.sleep(.02)
    return f()


main = lambda: u.FindWindowW('DnsAppWindowTest', None)
dialog = lambda: u.FindWindowW('DnsAppDialog', None)


def text(h):
    n = u.SendMessageW(h, 14, 0, None); b = ctypes.create_unicode_buffer(n + 1)
    u.SendMessageW(h, 13, n + 1, ctypes.cast(b, ctypes.c_void_p)); return b.value


label = lambda i: text(u.GetDlgItem(main(), i))
pick = lambda i: (u.PostMessageW(main(), 0x111, i, 0), time.sleep(.15))
click = lambda h, i: (until(lambda: u.GetDlgItem(h, i)), u.PostMessageW(u.GetDlgItem(h, i), 0xF5, 0, 0), time.sleep(.15))


def shot(h, name):
    u.SetWindowPos(h, None, -6000, 100, 0, 0, 0x15); time.sleep(.2)
    r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r)); W, H = r.right - r.left, r.bottom - r.top
    dc = u.GetWindowDC(h); m = g.CreateCompatibleDC(dc); b = g.CreateCompatibleBitmap(dc, W, H); g.SelectObject(m, b)
    u.PrintWindow(h, m, 2)
    head = (ctypes.c_uint32 * 10)(40, W, 0x100000000 - H, 1 | 32 << 16)
    px = ctypes.create_string_buffer(W * H * 4); g.GetDIBits(m, b, 0, H, px, head, 0)
    Image.frombuffer('RGB', (W, H), px, 'raw', 'BGRX', 0, 1).save(OUT / name)
    g.DeleteDC(m); g.DeleteObject(b); u.ReleaseDC(h, dc)


def put(h, i, s):
    b = ctypes.create_unicode_buffer(s); u.SendMessageW(u.GetDlgItem(h, i), 12, 0, ctypes.cast(b, ctypes.c_void_p))


def rows(d):
    b = u.GetDlgItem(d, 404); out = []
    for i in range(u.SendMessageW(b, 0x18B, 0, None)):
        t = ctypes.create_unicode_buffer(300); u.SendMessageW(b, 0x189, i, ctypes.cast(t, ctypes.c_void_p)); out.append(t.value)
    return out


other = lambda d: until(lambda: next((h for h in [dialog()] if h and h != d), None))
key = lambda h, i, v: (u.PostMessageW(u.GetDlgItem(h, i), 0x100, v, 0), time.sleep(.15))
conf = lambda: dict(l.split('=', 1) for l in (DATA / 'settings.txt').read_text('utf8').split())
run = lambda *a: subprocess.Popen([str(EXE), *a], env=ENV)

p = run('/tray')
ok('창이 생김', until(main)); time.sleep(.3)
ok('트레이로만 시작', not u.IsWindowVisible(main()))
u.SetWindowPos(main(), None, -6000, 100, 0, 0, 0x15)
q = run()
ok('둘째는 곧 끝남', q.wait(5) == 0)
ok('둘째가 창을 부름', until(lambda: u.IsWindowVisible(main())))
ok('처음에 시크릿DNS 예외를 가져옴', '3곳' in label(105) and (DATA / 'exceptions.txt').read_text('utf8').split() == SECRET.split(), label(105))
ok('꺼진 채로 시작', '꺼져' in label(100), label(100)); shot(main(), '1_꺼짐.png')

click(main(), 100)
ok('켜짐', until(lambda: '켜져' in label(100))); ok('켠 것을 기억', conf()['on'] == '1')
time.sleep(1.5); shot(main(), '2_켜짐.png')
pick(201); ok('강하게', conf()['split'] == 'reverse' and '강하게' in label(101))
pick(213); ok('쿼드9', conf()['dns'] == 'quad9' and '쿼드9' in label(102))
pick(210); ok('DNS 끔', conf()['dns'] == 'off')
pick(202); ok('둘 다 끄면 알려 줌', '켜지 못했' in label(100), label(100)); shot(main(), '3_오류.png')
pick(200); pick(211); ok('다시 켜짐', '켜져' in label(100))
ok('목록은 숨어 있음', not u.GetDlgItem(main(), 104))
pick(221); ok('지정한 사이트가 나옴', conf()['only'] == '1' and '0곳' in label(104)); shot(main(), '4_지정한 사이트.png')

click(main(), 104); d = until(dialog); ok('목록 창', d)
ok('지정한 사이트에는 가져오기 없음', not u.GetDlgItem(d, 401))
put(d, 400, 'https://example.com/a'); click(d, 402); ok('추가', rows(d) == ['example.com'] and not text(u.GetDlgItem(d, 400)), rows(d))
put(d, 400, 'b.com, example.com'); key(d, 400, 13); ok('엔터로 추가', rows(d) == ['example.com', 'b.com'], rows(d))
put(d, 400, '엉터리'); click(d, 402); n = other(d); ok('주소가 아니면 알림', n); click(n, 1); ok('적은 것은 남음', text(u.GetDlgItem(d, 400)) == '엉터리')
u.SendMessageW(u.GetDlgItem(d, 404), 0x185, 1, 1); click(d, 403); ok('빼기', rows(d) == ['example.com'], rows(d))
put(d, 400, '한글.한국'); click(d, 1)
ok('저장', until(lambda: '2곳' in label(104)), label(104))
ok('파일', (DATA / 'sites.txt').read_text('utf8').split() == ['example.com', 'xn--bj0bj06e.xn--3e0b707e'])
pick(220); ok('모든 사이트로', not u.GetDlgItem(main(), 104) and conf()['only'] == '0')

click(main(), 105); d = until(dialog); ok('가져온 것이 보임', rows(d) == SECRET.split())
for i in (0, 2): u.SendMessageW(u.GetDlgItem(d, 404), 0x185, 1, i)
shot(d, '5_예외.png'); key(d, 404, 0x2E); ok('Delete 로 여럿 빼기', rows(d) == ['hometax.go.kr'], rows(d))
click(d, 2); ok('취소하면 그대로', '3곳' in label(105), label(105))
click(main(), 105); d = until(dialog); u.SendMessageW(u.GetDlgItem(d, 404), 0x185, 1, 0); click(d, 403); put(d, 400, 'my.kr'); click(d, 402)
click(d, 401); n = other(d); ok('다시 가져오기', n and rows(d) == ['hometax.go.kr', 'smartstore.naver.com', 'my.kr', 'naver.com'], rows(d)); shot(n, '6_가져옴.png'); click(n, 1); click(d, 1)
ok('저장됨', until(lambda: '4곳' in label(105)), label(105)); ok('시크릿DNS 파일은 그대로', (DATA / 'WhiteList.txt').read_bytes() == SECRET.encode())

click(main(), 109); d = until(dialog); ok('정보 창', d); shot(d, '10_정보.png')
info = text(u.GetDlgItem(d, 400)); ok('라이선스', 'MIT License' in info and 'WinDivert 2.2.2' in info and 'Cho Kyoung Rae' in info)
ok('하루 한 번 확인이 켜져 있음', u.SendMessageW(u.GetDlgItem(d, 405), 0xF0, 0, None) == 1)
click(d, 405); click(d, 1); ok('확인 끔', until(lambda: conf()['update'] == '0'))
click(main(), 109); d = until(dialog); click(d, 405); click(d, 401); n = other(d); ok('최신 버전이라고 알림', n and conf()['update'] == '1' and conf()['checked']); shot(n, '11_최신.png'); click(n, 1)

click(main(), 106); task = DATA / 'RoadDNS'
ok('자동 시작 켬', until(task.is_file) and '켬' in label(106), label(106))
x = task.read_text('utf-16'); ok('작업 내용', '/tray' in x and 'HighestAvailable' in x and 'Program Files' in x and os.environ['USERNAME'] in x)
import xml.dom.minidom; xml.dom.minidom.parseString(x.replace('encoding="UTF-16"', '').encode('utf8'))
copy = DATA / 'Program Files/RoadDNS/RoadDNS.exe'; ok('사본', copy.read_bytes() == EXE.read_bytes())
apps = DATA / 'apps.txt'; ok('설치된 앱에 올라감', f'UninstallString="{copy}" /uninstall' in apps.read_text('utf8') and 'DisplayVersion=0.' in apps.read_text('utf8'), apps.read_text('utf8'))
shot(main(), '7_자동 시작.png')
click(main(), 106); ok('자동 시작 끔', until(lambda: not task.exists()) and until(lambda: not apps.exists()) and not copy.parent.exists())

click(main(), 107); ok('영어', until(lambda: 'On' in label(100)) and conf()['lang'] == 'en'); shot(main(), '8_영어.png')
click(main(), 105); d = until(dialog); shot(d, '9_영어 예외.png'); click(d, 2)
click(main(), 107); ok('한국어', until(lambda: '켜져' in label(100)))

h = k.OpenProcess(0x1000, 0, p.pid); gdi = lambda: u.GetGuiResources(h, 0)
for _ in range(5): click(main(), 107)
n = gdi()
for _ in range(20): u.PostMessageW(main(), 0x111, 107, 0); shot(main(), 'x.png')
ok('그림 손잡이가 새지 않음', gdi() <= n + 4, f'{n} → {gdi()}'); (OUT / 'x.png').unlink()
if 'On' in label(100): click(main(), 107)

u.PostMessageW(main(), 0x10, 0, 0); ok('닫으면 숨음', until(lambda: not u.IsWindowVisible(main())) and p.poll() is None)
time.sleep(1)
m = subprocess.run(['powershell', '-NoProfile', f'$p=Get-Process -Id {p.pid}; "{{0:n1}} {{1:n1}} {{2}}" -f ($p.WorkingSet64/1MB),($p.PrivateMemorySize64/1MB),$p.CPU'], capture_output=True, text=True).stdout.split()
print('메모리', m[0], 'MB · 혼자 쓰는 것', m[1], 'MB · CPU', m[2], '초'); ok('메모리 22.6MB 아래', float(m[0]) < 22.6)
pick(301); ok('끝내기', until(lambda: p.poll() is not None) or p.poll() == 0); ok('정상 종료', p.poll() == 0)
p = run('/tray'); ok('다음에도 켜진 채로', until(main) and until(lambda: '켜져' in label(100)))

# 업데이트. 새 판은 끝에 한 바이트를 더한 같은 프로그램이다.
def offer(version, change=lambda f: f):
    f = {'RoadDNS.exe': EXE.read_bytes() + b'!', 'README.txt': b'new'}
    make_release.make(DATA / 'release', version, '2027-01-03', f)
    for n, b in change(dict(f)).items(): (DATA / 'release' / n).write_bytes(b)


def ask_now():
    click(main(), 109); d = until(dialog); click(d, 401); time.sleep(.3)


first = EXE.read_bytes(); u.SetWindowPos(main(), None, -6000, 100, 0, 0, 0x15); u.ShowWindow(main(), 4)
offer('0.0.9'); ask_now(); n = dialog(); ok('옛 판은 권하지 않음', n and not u.GetDlgItem(main(), 108)); click(n, 1)
offer('9.0.0'); t = DATA / 'release/update.txt'; whole = t.read_bytes(); t.write_bytes(whole.replace(b'9.0.0', b'9.0.1'))
ask_now(); n = dialog(); ok('서명이 틀리면 거절', n and not u.GetDlgItem(main(), 108)); shot(n, '12_서명 틀림.png'); click(n, 1)
t.write_bytes(whole); ask_now(); ok('새 판이 보임', until(lambda: u.GetDlgItem(main(), 108)) and '9.0.0' in label(108), label(108)); shot(main(), '13_새 버전.png')
offer('9.0.0', lambda f: {'RoadDNS.exe': f['RoadDNS.exe'][:-1] + b'?'}); click(main(), 108); n = until(dialog)
ok('파일이 다르면 바꾸지 않음', n and EXE.read_bytes() == first and p.poll() is None and '켜져' in label(100)); shot(n, '14_파일 틀림.png'); click(n, 1)
offer('9.0.0'); (EXE.parent / 'README.txt').mkdir(); (EXE.parent / 'README.txt.old').mkdir(); (EXE.parent / 'README.txt.old/x').write_text('')
click(main(), 108); n = until(dialog); ok('도중에 실패하면 되돌림', n and EXE.read_bytes() == first and not list(EXE.parent.glob('*.new')), [x.name for x in EXE.parent.iterdir()]); click(n, 1)
(EXE.parent / 'README.txt.old/x').unlink(); (EXE.parent / 'README.txt.old').rmdir(); (EXE.parent / 'README.txt').rmdir()
old = p; click(main(), 108); ok('옛 프로그램이 끝남', until(lambda: old.poll() is not None, 10))
ok('새 프로그램이 켜짐', until(main, 10) and until(lambda: '켜져' in label(100)) and u.IsWindowVisible(main()))
ok('파일이 바뀜', EXE.read_bytes() == first + b'!' and (EXE.parent / 'README.txt').read_bytes() == b'new' and {x.name for x in EXE.parent.iterdir()} == {'RoadDNS.exe', 'README.txt'}, [x.name for x in EXE.parent.iterdir()])
ok('다시 켜도 새 판을 알려 줌', until(lambda: u.GetDlgItem(main(), 108)))
pid = w.DWORD(); u.GetWindowThreadProcessId(main(), ctypes.byref(pid)); subprocess.run(['taskkill', '/pid', str(pid.value), '/f'], capture_output=True)
ok('강제로 끝나면 창도 없음', until(lambda: not main()))

# 지우기. 먼저 압축을 푼 폴더에서, 다음은 그 폴더가 없어진 뒤 「설치된 앱」이 부르는 사본에서.
mine = lambda: [f.name for f in DATA.iterdir() if f.name in ('settings.txt', 'sites.txt', 'exceptions.txt', 'apps.txt', 'RoadDNS', 'Program Files') and not (f.is_dir() and not any(f.iterdir()))]
shutil.rmtree(DATA / 'release')
p = run(); until(main); u.SetWindowPos(main(), None, -6000, 100, 0, 0, 0x15); click(main(), 106); ok('자동 시작을 켜 둠', until(apps.is_file) and copy.is_file())
(copy.parent / 'mine.txt').write_text('')
click(main(), 109); d = until(dialog); shot(d, '15_정보와 지우기.png'); click(d, 406); until(lambda: not dialog()); n = until(dialog); ok('지울지 물음', n); shot(n, '16_지울까요.png')
click(n, 2); ok('취소하면 그대로', until(lambda: not dialog()) and p.poll() is None and copy.is_file() and task.is_file())
click(main(), 109); d = until(dialog); click(d, 406); until(lambda: not dialog()); n = until(dialog); click(n, 1)
ok('켜져 있던 것이 끝남', until(lambda: p.poll() is not None, 10)); n = until(dialog, 10); shot(n, '17_지웠습니다.png')
ok('사본·작업·설정이 지워짐', not copy.exists() and set(mine()) <= {'Program Files'}, mine()); ok('우리가 넣지 않은 파일은 남음', [f.name for f in copy.parent.iterdir()] == ['mine.txt'])
ok('압축을 푼 폴더는 그대로', EXE.is_file()); click(n, 1); (copy.parent / 'mine.txt').unlink(); copy.parent.rmdir()

p = run('/tray'); until(main); click(main(), 106); until(apps.is_file); pick(301); until(lambda: p.poll() is not None); shutil.rmtree(EXE.parent)
p = subprocess.Popen([str(copy), '/tray'], env=ENV); ok('폴더를 지워도 사본은 켜짐', until(main))
q = subprocess.Popen(apps.read_text('utf8').split('UninstallString=')[1].splitlines()[0], env=ENV); n = until(dialog); ok('사본이 지울지 물음', n); click(n, 1)
ok('사본이 끝남', until(lambda: p.poll() is not None, 10)); n = until(dialog, 10); click(n, 1); q.wait(5)
ok('사본 폴더까지 모두 지워짐', until(lambda: not copy.parent.exists(), 15) and not mine(), mine())
print(f'{good}개 통과, {bad}개 실패'); sys.exit(bad > 0)
