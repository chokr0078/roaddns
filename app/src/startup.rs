//! 관리자 권한으로 다시 켜기, 윈도를 켤 때 자동 시작.
//!
//! 자동 시작은 관리자 권한 예약 작업이다. 아무나 바꿀 수 있는 폴더의 실행 파일을 그렇게 걸어 두면
//! 다른 프로그램이 바꿔치기해 관리자 권한을 얻을 수 있으므로, Program Files 에 복사한 것만 건다.
//! 사본을 두는 동안은 윈도의 「설치된 앱」에 올려, 압축을 푼 폴더를 이미 지웠어도 거기서 지울 수 있게 한다.

use crate::name;
use dnsapp_core::update::newer;
use dnsapp_core::wide;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, IsUserAnAdmin, SHGetKnownFolderPath, ShellExecuteW};

/// 시험할 때는 이 폴더만 쓰고 드라이버·예약 작업·권한을 건드리지 않는다. 관리자 권한으로 켠 것은 시험으로 치지 않는다.
pub fn test_folder() -> Option<PathBuf> {
    std::env::var_os("DNSAPP_TEST").filter(|_| !is_admin()).map(PathBuf::from)
}

pub fn data_folder() -> PathBuf {
    // `DNSAPP_DATA` 는 진짜 드라이버로 시험할 때 작가의 설정을 건드리지 않으려고 쓴다.
    test_folder().or_else(|| std::env::var_os("DNSAPP_DATA").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(name::EN))
}

pub fn own_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn install_folder() -> PathBuf {
    let base = test_folder().map(|t| t.join("Program Files"));
    base.unwrap_or_else(program_files).join(name::EN)
}

/// 환경 변수는 권한 없는 프로그램도 바꿀 수 있어 윈도에 직접 묻는다.
fn program_files() -> PathBuf {
    unsafe {
        let mut p = null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut p) == 0;
        let out = if ok { std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, (0..).take_while(|i| *p.add(*i) != 0).count())) } else { r"C:\Program Files".into() };
        CoTaskMemFree(p as _);
        out.into()
    }
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// 윈도의 허락 창을 띄우고 관리자 권한으로 다시 켠다.
pub fn run_as_admin(args: &str) {
    let exe = std::env::current_exe().unwrap_or_default();
    unsafe { ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(exe).as_ptr(), wide(args).as_ptr(), null_mut(), 1) };
}

fn system32() -> PathBuf {
    let mut b = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), 260) } as usize;
    std::ffi::OsString::from_wide(&b[..n.min(260)]).into()
}

fn task_file() -> PathBuf {
    test_folder().unwrap_or_else(|| system32().join("Tasks")).join(name::EN)
}

pub fn enabled() -> bool {
    task_file().is_file()
}

pub const FILES: [&str; 7] = [name::EXE, crate::divert::DLL, crate::divert::SYS, "LICENSE.txt", "THIRD-PARTY.txt", "WinDivert-LICENSE.txt", "README.txt"];

/// 같은 파일은 다시 쓰지 않는다. 올라가 있는 드라이버 파일은 덮어쓸 수 없기 때문이다.
fn copy_program(to: &Path) -> std::io::Result<()> {
    let from = own_folder();
    std::fs::create_dir_all(to)?;
    for f in FILES {
        let source = if f == name::EXE { std::env::current_exe()? } else { from.join(f) };
        let Ok(new) = std::fs::read(source) else { continue };
        if std::fs::read(to.join(f)).ok().as_deref() != Some(&new) {
            std::fs::write(to.join(f), new)?;
        }
    }
    Ok(())
}

fn same(a: &Path, b: &Path) -> bool {
    // 짧은 이름(PROGRA~1)으로 켰어도 같은 폴더로 본다.
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    real(a).to_string_lossy().eq_ignore_ascii_case(&real(b).to_string_lossy())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn task_xml(exe: &Path, user: &str) -> String {
    let (exe, user) = (escape(&exe.to_string_lossy()), escape(user));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>/tray</Arguments></Exec></Actions>
</Task>
"#
    )
}

const NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> bool {
    Command::new(system32().join("schtasks.exe")).args(args).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success())
}

const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// 윈도의 「설치된 앱」에 올린다.
fn register() {
    let to = install_folder();
    let exe = to.join(name::EXE).to_string_lossy().into_owned();
    let size: u64 = FILES.iter().filter_map(|f| std::fs::metadata(to.join(f)).ok()).map(|m| m.len()).sum();
    let texts = [
        ("DisplayName", crate::lang::name().to_string()),
        ("DisplayVersion", name::VERSION.into()),
        ("Publisher", "Cho Kyoung Rae".into()),
        ("DisplayIcon", exe.clone()),
        ("InstallLocation", to.to_string_lossy().into_owned()),
        ("UninstallString", format!("\"{exe}\" /uninstall")),
    ];
    if let Some(t) = test_folder() {
        let _ = std::fs::write(t.join("apps.txt"), texts.map(|(k, v)| format!("{k}={v}\n")).concat());
        return;
    }
    let key = wide(format!(r"{APPS}\{}", name::EN));
    for (k, v) in texts {
        let v = wide(v);
        unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide(k).as_ptr(), REG_SZ, v.as_ptr() as _, v.len() as u32 * 2) };
    }
    for (k, v) in [("EstimatedSize", (size / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)] {
        unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide(k).as_ptr(), REG_DWORD, &v as *const u32 as _, 4) };
    }
}

fn unregister() {
    match test_folder() {
        Some(t) => drop(std::fs::remove_file(t.join("apps.txt"))),
        None => drop(unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, wide(format!(r"{APPS}\{}", name::EN)).as_ptr()) }),
    }
}

/// Program Files 의 사본을 지운다. 우리가 넣은 파일만 지우고, 다른 것이 있으면 폴더는 남긴다.
fn remove_copy() -> bool {
    let to = install_folder();
    // 방금 내린 드라이버 파일은 잠깐 잠겨 있을 수 있다.
    for _ in 0..20 {
        for f in FILES {
            for end in ["", ".old", ".new"] {
                let _ = std::fs::remove_file(to.join(format!("{f}{end}")));
            }
        }
        let _ = std::fs::remove_dir(&to);
        if !FILES.iter().any(|f| to.join(f).exists()) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    false
}

/// 자동 시작·사본·「설치된 앱」 항목·설정을 모두 지운다. 압축을 푼 폴더는 사용자가 만든 것이라 두고 알려 준다.
/// 지우고 있는 이 파일이 사본이면 `finish` 가 나중에 지운다.
pub fn uninstall() -> Result<(), String> {
    if enabled() {
        remove_task()?;
    }
    if !running_copy() {
        if !remove_copy() {
            return Err(install_folder().to_string_lossy().into_owned());
        }
        unregister();
    }
    dnsapp_core::settings::remove(&data_folder());
    Ok(())
}

/// 돌고 있는 것이 Program Files 의 사본인가.
pub fn running_copy() -> bool {
    same(&install_folder(), &own_folder())
}

/// 실행 파일은 돌고 있는 동안 스스로 지울 수 없어, 이 프로그램이 끝난 뒤 명령 프롬프트가 지운다.
pub fn finish() {
    let to = install_folder();
    for f in FILES.iter().filter(|f| **f != name::EXE) {
        for end in ["", ".old", ".new"] {
            let _ = std::fs::remove_file(to.join(format!("{f}{end}")));
        }
    }
    unregister();
    let (folder, exe) = (to.to_string_lossy().into_owned(), to.join(name::EXE).to_string_lossy().into_owned());
    let line = format!(r#"/d /c "for /l %i in (1,1,30) do (del /f /q "{exe}" "{folder}\*.old" >nul 2>&1 & if exist "{exe}" (ping -n 2 127.0.0.1 >nul) else (rd "{folder}" & exit))""#);
    let _ = Command::new(system32().join("cmd.exe")).raw_arg(line).current_dir(system32()).creation_flags(NO_WINDOW).spawn();
}

pub fn enable() -> Result<(), String> {
    let to = install_folder();
    copy_program(&to).map_err(|e| e.to_string())?;
    register();
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let xml: Vec<u8> = format!("\u{feff}{}", task_xml(&to.join(name::EXE), &user)).encode_utf16().flat_map(u16::to_le_bytes).collect();
    // 다른 프로그램이 끼어들어 고치지 못하게 관리자만 쓸 수 있는 폴더에 잠깐 둔다.
    let file = to.join("task.xml");
    std::fs::write(&file, xml).map_err(|e| e.to_string())?;
    if test_folder().is_some() {
        return std::fs::rename(&file, task_file()).map_err(|e| e.to_string());
    }
    let ok = schtasks(&["/create", "/tn", name::EN, "/xml", &file.to_string_lossy(), "/f"]);
    let _ = std::fs::remove_file(&file);
    if ok { Ok(()) } else { Err("schtasks".into()) }
}

/// 예약 작업을 지운다. 지금 그 폴더에서 돌고 있지 않으면 복사해 둔 파일도 지운다. 돌고 있으면 「설치된 앱」에 남겨 거기서 지울 수 있게 한다.
pub fn disable() -> Result<(), String> {
    remove_task()?;
    if !running_copy() && remove_copy() {
        unregister();
    }
    Ok(())
}

fn remove_task() -> Result<(), String> {
    if test_folder().is_some() {
        std::fs::remove_file(task_file()).map_err(|e| e.to_string())?;
    } else if !schtasks(&["/delete", "/tn", name::EN, "/f"]) {
        return Err("schtasks".into());
    }
    Ok(())
}

/// 실행 파일에 적힌 버전.
fn version_of(exe: &Path) -> Option<String> {
    let p = wide(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(p.as_ptr(), null_mut());
        let mut b = vec![0u64; n as usize / 8 + 1];
        let (mut at, mut len) = (null_mut(), 0);
        if n == 0 || GetFileVersionInfoW(p.as_ptr(), 0, n, b.as_mut_ptr() as _) == 0 || VerQueryValueW(b.as_ptr() as _, wide("\\").as_ptr(), &mut at, &mut len) == 0 || at.is_null() {
            return None;
        }
        let v = &*(at as *const VS_FIXEDFILEINFO);
        Some(format!("{}.{}.{}", v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xFFFF, v.dwFileVersionLS >> 16))
    }
}

/// 새 판을 다른 폴더에서 켰으면 자동 시작용 사본도 새것으로 바꾼다. 사본이 먼저 업데이트되어 더 새것이면 둔다.
pub fn refresh() {
    let old = || version_of(&install_folder().join(name::EXE)).is_none_or(|v| !newer(&v, name::VERSION));
    if enabled() && !running_copy() && old() {
        let _ = copy_program(&install_folder());
        register();
    } else if running_copy() {
        // 사본이 스스로 업데이트했으면 목록의 버전도 맞춘다.
        register();
    }
}

/// 같은 일을 하는 다른 프로그램이 켜져 있으면 그 이름.
pub fn rival() -> Option<String> {
    if test_folder().is_some() {
        return None;
    }
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if s == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(s, &mut e);
        let mut found = None;
        while more != 0 && found.is_none() {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let n = String::from_utf16_lossy(&e.szExeFile[..n]);
            if ["secretdns.exe", "goodbyedpi.exe", "dpibreak.exe"].contains(&n.to_lowercase().as_str()) {
                found = Some(n);
            }
            more = Process32NextW(s, &mut e);
        }
        CloseHandle(s);
        found
    }
}
