//! 프로그램 이름은 여기와 `build.rs`·`tools/`·`core/src/update.rs` 에만 있다.
pub const KO: &str = "열리길";
pub const EN: &str = "RoadDNS";
pub const EXE: &str = "RoadDNS.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 이 판을 낸 날. 버전을 올릴 때 함께 고친다.
pub const DATE: &str = "2026-12-28";
/// 새 판을 올려 두는 깃허브 저장소.
pub const REPO: &str = "chokr0078/roaddns";
