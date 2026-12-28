# 열리길 (RoadDNS)

어느 사이트에 접속하는지 중간에서 알아보기 어렵게 하는 윈도용 프로그램입니다. 광고와 제휴 프로그램이 없고 사용 기록을 모으지 않습니다.

- **접속 이름 나눠 보내기** — HTTPS 로 접속할 때 맨 처음 보내는 패킷에는 사이트 이름이 그대로 적혀 있습니다. 이름의 한가운데를 나눠 따로 보냅니다.
- **암호화 DNS(DoH)** — 사이트 주소를 묻는 내용을 암호화합니다. 클라우드플레어·구글·쿼드9·애드가드 가운데 고릅니다.
- **적용할 곳** — 모든 사이트에 쓰거나 지정한 사이트에만 쓰고, 예외 사이트를 둘 수 있습니다.
- 접속을 시작할 때의 패킷만 골라 처리하므로 내려받기나 영상은 이 프로그램을 거치지 않습니다.
- 윈도의 DNS 설정을 바꾸지 않습니다. 프로그램이 갑자기 꺼져도 곧바로 평소처럼 접속됩니다.

## 쓰는 법

압축을 푼 폴더에서 `RoadDNS.exe` 를 실행하고 가운데 단추를 누르면 켜집니다. 네트워크 드라이버를 쓰므로 윈도가 관리자 권한을 묻습니다. 폴더 안의 파일은 함께 두어야 합니다.

창을 닫으면 트레이에 남습니다. 완전히 끝내려면 트레이 아이콘을 오른쪽 클릭해 「끝내기」를 누르세요.

| 설정 | 설명 |
|---|---|
| 접속 이름 나눠 보내기 | 먼저 「보통」으로 쓰고, 열리지 않는 사이트가 있으면 「강하게」로 바꿔 보세요. 「강하게」는 뒤 조각부터 보냅니다. |
| 암호화 DNS | 서버가 답하지 않으면 그동안 평소 DNS 를 쓰고, 다시 답하면 저절로 돌아옵니다. |
| 예외 사이트 | 은행·관공서처럼 접속이 잘 안 되는 사이트가 있으면 넣으세요. 주소를 적고 「추가」를 누르고, 뺄 때는 골라서 「고른 사이트 빼기」를 누릅니다. 시크릿DNS 를 쓰던 PC 에서는 처음 켤 때 그 예외 목록을 가져오고, 나중에도 단추로 다시 가져올 수 있습니다(그 파일은 읽기만 합니다). |
| 윈도를 켤 때 자동 시작 | 켜면 `C:\Program Files\RoadDNS` 에 복사한 것이 관리자 권한으로 시작됩니다. 아무 프로그램이나 바꿀 수 있는 폴더의 파일에 관리자 권한을 주지 않으려는 것입니다. |

### 업데이트

하루에 한 번 깃허브에 새 버전이 있는지 확인하고, 있으면 트레이로 한 번 알리고 창 위쪽에 「업데이트」 단추를 보입니다. **누르기 전에는 아무것도 받거나 바꾸지 않습니다.** 누르면 바뀐 파일만 받아 서명과 지문을 확인한 뒤 바꾸고 다시 켜집니다. 하나라도 실패하면 쓰던 버전 그대로 둡니다. 확인할 때 깃허브에 보내는 것은 프로그램 이름뿐입니다(접속이므로 IP 주소는 깃허브에 보입니다).

왼쪽 아래 「정보」에서 버전과 날짜, 라이선스를 볼 수 있고, 하루 한 번 확인을 끄거나 바로 확인할 수 있습니다.

설정과 목록은 `%LOCALAPPDATA%\RoadDNS` 에 글 파일로 있습니다.

**지우기** — 왼쪽 아래 「정보」에서 「프로그램 지우기」를 누르면 자동 시작, `C:\Program Files\RoadDNS` 의 사본, 설정과 목록을 모두 지웁니다. 그다음 압축을 푼 폴더를 지우세요. 자동 시작을 켠 채로 압축을 푼 폴더만 지우면 사본은 계속 켜집니다. 그때는 윈도 「설정 → 앱 → 설치된 앱」에서 열리길을 제거하면 됩니다.

## 알아 둘 것

- 윈도 10·11 64비트용입니다. (실제 확인은 윈도 11 에서만 했습니다.)
- VPN 이 아닙니다. 접속한 서버의 IP 주소는 그대로 보이고, 내 IP 주소도 바뀌지 않습니다.
- `http://` 로 시작하는 암호화되지 않은 사이트에는 접속 이름 나눠 보내기가 적용되지 않습니다.
- 켜져 있는 동안 HTTP/3(QUIC)는 일반 HTTPS 로 바뀝니다. 「모든 사이트」이거나 암호화 DNS 를 껐을 때는 예외 사이트도 그렇습니다.
- 집 안 기기 이름(`.local` 등)과 테일스케일 이름은 원래 DNS 에 그대로 묻습니다. 회사 DNS 만 아는 이름은 암호화 DNS 에 먼저 묻고, 없다는 답이 오면 원래 DNS 에 다시 묻습니다. 회사 안 이름을 밖에 알리고 싶지 않으면 그 주소를 예외에 넣으세요.
- 윈도를 켤 때 자동 시작은 관리자 계정에서 쓰는 기능입니다.
- UDP 로 보낸 DNS 만 암호화합니다. TCP 로 보낸 드문 물음은 그대로 나갑니다.
- 시크릿DNS·GoodbyeDPI 와 함께 켜지 마세요.
- 윈도 11 의 새 드라이버 정책(2026-04)이나 백신이 드라이버를 막으면 「켜지 못했습니다」와 이유가 나옵니다.
- 백신이 `WinDivert` 드라이버를 경고할 수 있습니다. 패킷을 다루는 드라이버라 악성 프로그램에도 쓰인 적이 있기 때문입니다. 함께 든 파일은 [공식 배포본](https://github.com/basil00/WinDivert/releases/tag/v2.2.2)(2.2.2-A)과 같습니다.

## 백신이 경고할 때

백신에 따라 이 프로그램을 악성이라고 경고하거나 막을 수 있습니다. **잘못된 경고(오탐)입니다.** 바이러스나 정보를 빼내는 기능은 없습니다.

- 개인이 만든 새 프로그램이라 받은 사람이 적고, 만든 곳을 증명하는 유료 전자 서명이 없습니다. 백신은 이런 파일을 기계 학습으로 의심하곤 합니다. 경고 이름에 붙는 `!ml`이나 `ml.score`가 짐작했다는 표시입니다.
- 소스 코드를 모두 공개하니 무엇을 하는 프로그램인지 누구나 확인할 수 있습니다.
- 이 저장소의 Releases 와 연장통에서 받은 파일에만 해당하는 말입니다. 다른 곳에서 받았다면 지우고 다시 받으세요. 백신은 끄지 마세요.

**Antivirus warnings** — Some antivirus software may call this program malicious or block it. **This is a false alarm.** It contains no virus and nothing that steals your information. It is a new program by one person, so few people have downloaded it, and it has no paid digital signature to prove who made it. Antivirus software often suspects such files through machine learning. Names with `!ml` or `ml.score` mean the result is a guess. All of the source code is public, so anyone can check what the program does. This applies only to files from this repository's Releases page or the Yeonjangtong site. Please keep your antivirus on.

## 직접 만들기

Rust 1.93 이상(MSVC)과 윈도 SDK 가 있으면 됩니다.

```
python -X utf8 tools/build.py
python -X utf8 tools/make_dist.py
```

## 라이선스와 참고한 것

열리길은 MIT 라이선스입니다. 실행 파일에 들어간 공개 부품의 라이선스는 `THIRD-PARTY.txt` 에 있습니다. 함께 든 [WinDivert](https://github.com/basil00/WinDivert)(basil00)는 따로 된 파일 그대로 쓰며 LGPLv3 또는 GPLv2 입니다(`WinDivert-LICENSE.txt`). 접속 이름을 나눠 보내는 방법은 [GoodbyeDPI](https://github.com/ValdikSS/GoodbyeDPI)(ValdikSS)와 [DPIBreak](https://github.com/dilluti0n/dpibreak)(dilluti0n)로 널리 알려졌습니다. 두 프로그램의 코드는 쓰지 않았습니다.

---

**RoadDNS** is a small Windows 10/11 (x64) tool that makes it harder for the network in between to see which sites you visit. It splits the site name (SNI) in the first HTTPS packet and sends DNS lookups over HTTPS (Cloudflare, Google, Quad9 or AdGuard). Use it for all sites or only the ones you list, with exceptions. Only connection-opening packets pass through the program, so downloads run at full speed. Your Windows DNS settings are never changed: if the program stops for any reason, connections simply go back to normal. No ads, no bundled software, no usage data. It checks GitHub for a new version once a day (you can turn this off) and updates only when you press Update; every update is signature-checked. It is not a VPN. Switch between Korean and English at the bottom right. MIT licensed; bundles [WinDivert](https://github.com/basil00/WinDivert) 2.2.2 (LGPLv3/GPLv2) unmodified.
