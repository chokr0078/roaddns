//! 열리길(RoadDNS) — 접속 이름을 나눠 보내고 DNS 를 암호화하는 광고 없는 프로그램.
//!
//!   RoadDNS.exe         창 열기(이미 켜져 있으면 그 창을 앞으로)
//!   RoadDNS.exe /tray   창 없이 트레이로만(자동 시작이 쓴다)
//!   RoadDNS.exe /after <번호>   업데이트한 뒤, 그 프로세스가 끝나기를 기다렸다가 켜기
//!   RoadDNS.exe /uninstall      자동 시작·사본·설정 지우기(「설치된 앱」의 제거가 부른다)
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

mod divert;
mod draw;
mod lang;
mod name;
mod startup;
mod ui;
mod update;
mod window;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tray = args.iter().any(|a| a == "/tray");
    let after = args.iter().position(|a| a == "/after").and_then(|i| args.get(i + 1)?.parse().ok());
    if let Some(pid) = after {
        update::wait_for(pid);
    }
    if args.iter().any(|a| a == "/uninstall") {
        if startup::test_folder().is_none() && !startup::is_admin() {
            startup::run_as_admin("/uninstall");
        } else {
            window::uninstall();
        }
        return;
    }
    if window::show_running(tray) {
        return;
    }
    if startup::test_folder().is_none() && !startup::is_admin() {
        startup::run_as_admin(if tray { "/tray" } else { "" });
        return;
    }
    window::run(tray, after.is_some());
}
