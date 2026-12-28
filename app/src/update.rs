//! 새 판을 받아 지금 파일과 바꾼다.
//!
//! 돌고 있는 파일은 덮어쓸 수 없지만 이름은 바꿀 수 있다. 옛 파일을 `.old` 로 돌려 두고 새 파일을 넣은 뒤,
//! 새 프로그램이 켜지면서 `.old` 를 지운다. 하나라도 실패하면 모두 되돌린다.

use crate::{name, startup};
use dnsapp_core::update::{self, Release};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

/// 새 판의 서명을 확인하는 열쇠. 서명하는 쪽 열쇠는 저장소 밖에 있다.
const KEY: &str = include_str!("release.pub");
const LIMIT: usize = 20 << 20;

pub type Files = Vec<(PathBuf, Vec<u8>)>;

pub enum Answer {
    /// 새 판이 없으면 `None`. 뒤의 값은 사람이 눌러서 알아본 것인지.
    Checked(Result<Option<Release>, u32>, bool),
    Fetched(Result<Files, u32>),
}

/// 뒤에서 일한 결과를 창에 넘기는 곳. 메시지로는 「왔다」만 알린다.
static ANSWERS: Mutex<Vec<Answer>> = Mutex::new(Vec::new());

pub fn answers() -> Vec<Answer> {
    std::mem::take(&mut ANSWERS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn behind(h: HWND, msg: u32, work: impl FnOnce() -> Answer + Send + 'static) {
    let h = h as usize;
    std::thread::spawn(move || {
        let a = work();
        ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).push(a);
        unsafe { PostMessageW(h as HWND, msg, 0, 0) };
    });
}

/// 시험할 때는 인터넷 대신 시험 폴더의 `release` 에서 읽는다.
fn get(from: &str, file: &str) -> Result<Vec<u8>, u32> {
    match startup::test_folder() {
        Some(t) => std::fs::read(t.join("release").join(file)).map_err(|_| 404),
        None => update::get("github.com", &format!("/{}/releases/{from}/{file}", name::REPO), LIMIT),
    }
}

pub fn check(h: HWND, msg: u32, asked: bool) {
    behind(h, msg, move || {
        let r = match get("latest/download", "update.txt") {
            // 아직 하나도 올리지 않았으면 새 판이 없는 것과 같다.
            Err(404) => Ok(None),
            Err(e) => Err(e),
            // 서명이 맞지 않으면 없는 것으로 치지 않고 알린다.
            Ok(b) => update::read(&String::from_utf8_lossy(&b), KEY).ok_or(0).map(|r| update::newer(&r.version, name::VERSION).then_some(r)),
        };
        Answer::Checked(r, asked)
    });
}

/// 지금 것과 다른 파일만 받아 지문을 확인한다. 아직 아무것도 바꾸지 않는다.
pub fn fetch(h: HWND, msg: u32, r: Release) {
    behind(h, msg, move || Answer::Fetched(download(&r)));
}

fn download(r: &Release) -> Result<Files, u32> {
    let mut out = Vec::new();
    for f in startup::FILES {
        let Some(want) = r.files.iter().find(|x| x.name == f) else { continue };
        let to = if f == name::EXE { std::env::current_exe().map_err(|_| 2u32)? } else { startup::own_folder().join(f) };
        if std::fs::read(&to).is_ok_and(|b| update::sha256(&b) == want.sha) {
            continue;
        }
        let b = get(&format!("download/v{}", r.version), f)?;
        if b.len() != want.size || update::sha256(&b) != want.sha {
            return Err(0);
        }
        out.push((to, b));
    }
    Ok(out)
}

fn with_end(p: &Path, end: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(end);
    s.into()
}

pub fn replace(files: &Files) -> std::io::Result<()> {
    let undo_new = || files.iter().for_each(|(to, _)| drop(std::fs::remove_file(with_end(to, ".new"))));
    // 다 쓴 뒤에 바꾸기 시작한다.
    for (to, b) in files {
        std::fs::write(with_end(to, ".new"), b).inspect_err(|_| undo_new())?;
    }
    let mut done: Vec<&PathBuf> = Vec::new();
    let r = files.iter().try_for_each(|(to, _)| {
        let (new, old) = (with_end(to, ".new"), with_end(to, ".old"));
        if to.exists() {
            std::fs::rename(to, &old)?;
        }
        done.push(to);
        std::fs::rename(new, to)
    });
    if r.is_err() {
        undo(done.iter().copied());
        undo_new();
    }
    r
}

/// 옛 파일을 제자리에 돌려놓는다. 새 판에서 처음 생긴 파일은 지운다.
pub fn undo<'a>(done: impl DoubleEndedIterator<Item = &'a PathBuf>) {
    for to in done.rev() {
        let old = with_end(to, ".old");
        let _ = if old.exists() { std::fs::rename(old, to) } else { std::fs::remove_file(to) };
    }
}

/// 바꾸고 남은 옛 파일을 지운다.
pub fn clean() {
    let exe = std::env::current_exe().unwrap_or_default();
    for f in startup::FILES {
        let p = if f == name::EXE { exe.clone() } else { startup::own_folder().join(f) };
        for end in [".old", ".new"] {
            let _ = std::fs::remove_file(with_end(&p, end));
        }
    }
}

/// 새 프로그램을 켠다. 새 프로그램은 이 프로그램이 끝나기를 기다린다.
pub fn restart(tray: bool) -> std::io::Result<()> {
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("/after").arg(std::process::id().to_string());
    if tray {
        c.arg("/tray");
    }
    c.spawn().map(drop)
}

pub fn wait_for(pid: u32) {
    unsafe {
        let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !p.is_null() {
            WaitForSingleObject(p, 15000);
            CloseHandle(p);
        }
    }
}
