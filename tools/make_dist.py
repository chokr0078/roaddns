"""쓸 파일만 `dist/열리길` 에 모은다. 먼저 tools/build.py 를 한다. 다른 폴더에 만들려면 그 폴더를 적는다(쓰고 있는 것은 덮어쓸 수 없다)."""
import pathlib, subprocess, sys
R = pathlib.Path(__file__).resolve().parent.parent
D = pathlib.Path(sys.argv[1]) if sys.argv[1:] else R / 'dist/열리길'
if r := subprocess.run([sys.executable, '-X', 'utf8', R / 'tools/licenses.py', 'check']).returncode: sys.exit(r)
D.mkdir(parents=True, exist_ok=True)
for a, b in [('target/release/dnsapp.exe', 'RoadDNS.exe'), ('driver/WinDivert.dll', 'WinDivert.dll'), ('driver/WinDivert64.sys', 'WinDivert64.sys'),
             ('driver/WinDivert-LICENSE.txt', 'WinDivert-LICENSE.txt'), ('LICENSE', 'LICENSE.txt'), ('release/THIRD-PARTY.txt', 'THIRD-PARTY.txt'), ('README.md', 'README.txt')]:
    s = (R / a).read_bytes()
    if not (D / b).is_file() or (D / b).read_bytes() != s:      # 올라가 있는 드라이버는 덮어쓸 수 없다
        (D / b).write_bytes(s)
print(D, *sorted(p.relative_to(D).as_posix() for p in D.rglob('*') if p.is_file()), sep='\n  ')
