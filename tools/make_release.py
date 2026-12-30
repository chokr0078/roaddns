"""깃허브에 올릴 파일을 `dist/올릴 것` 에 만들고 서명한다. 올리지는 않는다. 먼저 tools/build.py, tools/make_dist.py 를 한다. 다른 폴더에 만들었으면 그 폴더를 적는다.
    python -X utf8 tools/make_release.py

여기 있는 파일을 모두 태그 v<버전> 의 릴리스에 올리면 쓰는 사람의 프로그램이 새 판을 알아본다.
서명 열쇠는 저장소에 넣지 않는다. 있는 곳은 `git config sign.key <경로>` 로 이 컴퓨터에만 적어 둔다. 잃어버리면 이미 나간 프로그램은 저절로 업데이트되지 않는다.
"""
import hashlib, pathlib, re, subprocess, sys, zipfile
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature
R = pathlib.Path(__file__).resolve().parent.parent
KEY = pathlib.Path(subprocess.run(['git', 'config', 'sign.key'], cwd=R, capture_output=True, encoding='utf8').stdout.strip() or 'sign.pem')
NAMES = ['RoadDNS.exe', 'WinDivert.dll', 'WinDivert64.sys', 'LICENSE.txt', 'THIRD-PARTY.txt', 'WinDivert-LICENSE.txt', 'README.txt']


def sign(version, date, files):
    k = serialization.load_pem_private_key(KEY.read_bytes(), None); n = k.public_key().public_numbers()
    assert (n.x.to_bytes(32, 'big') + n.y.to_bytes(32, 'big')).hex() == (R / 'app/src/release.pub').read_text().strip(), '열쇠가 프로그램에 든 것과 다름'
    body = f'RoadDNS {version} {date}\n' + ''.join(f'{hashlib.sha256(b).hexdigest()} {len(b)} {f}\n' for f, b in files.items())
    r, s = decode_dss_signature(k.sign(body.encode(), ec.ECDSA(hashes.SHA256())))
    return (body + 'sig ' + (r.to_bytes(32, 'big') + s.to_bytes(32, 'big')).hex() + '\n').encode()


def make(to, version, date, files):
    to.mkdir(parents=True, exist_ok=True)
    for f, b in {**files, 'update.txt': sign(version, date, files)}.items(): (to / f).write_bytes(b)


if __name__ == '__main__':
    D = pathlib.Path(sys.argv[1]) if sys.argv[1:] else R / 'dist/열리길'; files = {f: (D / f).read_bytes() for f in NAMES}
    version = re.search(r'^version = "(.+)"', (R / 'Cargo.toml').read_text('utf8'), re.M)[1]
    date = re.search(r'DATE: &str = "(.+)"', (R / 'app/src/name.rs').read_text('utf8'))[1]
    assert files['RoadDNS.exe'] == (R / 'target/release/dnsapp.exe').read_bytes(), 'make_dist.py 를 먼저 하세요'
    to = R / 'dist/올릴 것'
    make(to, version, date, files)
    with zipfile.ZipFile(to / f'RoadDNS-{version}.zip', 'w', zipfile.ZIP_DEFLATED) as z:
        for f, b in files.items(): z.writestr(f'RoadDNS/{f}', b)
    print(version, date, *sorted(f'{p.name} {p.stat().st_size:,}' for p in to.iterdir()), sep='\n  ')
