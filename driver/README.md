WinDivert 2.2.2-A 의 x64 파일 그대로. 2026-12-28 받음.

- 받은 곳: <https://github.com/basil00/WinDivert/releases/download/v2.2.2/WinDivert-2.2.2-A.zip> (405,137바이트, SHA-256 `63cb41763bb4b20f600b6de04e991a9c2be73279e317d4d82f237b150c5f3f15`)
- `WinDivert.dll` SHA-256 `c1e060ee19444a259b2162f8af0f3fe8c4428a1c6f694dce20de194ac8d7d9a2`
- `WinDivert64.sys` SHA-256 `8da085332782708d8767bcace5327a6ec7283c17cfb85e40b03cd2323a90ddc2` — 서명은 成都密思听科技有限公司 와 마이크로소프트(Windows Hardware Compatibility Publisher) 둘. 같은 지문이 제작자 저장소 이슈 408 에도 2.2.2-A 로 적혀 있다.

알려진 문제: 이슈 414(윈도 11 26300 에서 오류 1275 로 막힌다는 신고), 이슈 408(드라이버가 올라가는 순간 다른 프로그램이 함께 열면 블루스크린 — `app/src/divert.rs` 의 `settle` 이 피한다).
