//! 설정과 목록. 읽을 수 있는 글 파일 셋이고, 새 파일에 다 쓴 뒤 바꾼다.

use crate::engine::Split;
use crate::rules::{List, Rules};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    folder: PathBuf,
    pub on: bool,
    pub split: Split,
    /// DoH 서버. `None` 이면 암호화 DNS 를 쓰지 않는다.
    pub dns: Option<usize>,
    pub rules: Rules,
    /// 비어 있으면 윈도 언어를 따른다.
    pub lang: String,
    /// 창을 닫으면 트레이에 남는다고 한 번 알렸는지.
    pub told: bool,
    /// 예외 목록을 한 번도 저장한 적이 없는지.
    pub fresh: bool,
    /// 하루에 한 번 새 판이 있는지 알아볼지.
    pub update: bool,
    /// 마지막으로 알아본 날(2026-12-28).
    pub checked: String,
    /// 트레이로 이미 알린 새 판.
    pub noticed: String,
}

const FILE: &str = "settings.txt";
const SITES: &str = "sites.txt";
const EXCEPT: &str = "exceptions.txt";

/// 설정 파일을 지운다. 다른 것이 들어 있으면 폴더는 남긴다.
pub fn remove(folder: &Path) {
    for f in [FILE, SITES, EXCEPT] {
        let _ = std::fs::remove_file(folder.join(f));
        let _ = std::fs::remove_file(folder.join(format!("{f}.new")));
    }
    let _ = std::fs::remove_dir(folder);
}

impl Settings {
    pub fn load(folder: &Path) -> Settings {
        let read = |n: &str| std::fs::read(folder.join(n)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let mut s = Settings {
            folder: folder.to_path_buf(),
            on: false,
            split: Split::Normal,
            dns: Some(0),
            rules: Rules { only: false, sites: List::parse(&read(SITES)), except: List::parse(&read(EXCEPT)) },
            lang: String::new(),
            told: false,
            fresh: !folder.join(EXCEPT).is_file(),
            update: true,
            checked: String::new(),
            noticed: String::new(),
        };
        for line in read(FILE).lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "on" => s.on = v == "1",
                "split" => s.split = Split::from_name(v),
                "dns" => s.dns = crate::doh::PROVIDERS.iter().position(|p| p.id == v),
                "only" => s.rules.only = v == "1",
                "lang" if v == "ko" || v == "en" => s.lang = v.into(),
                "told" => s.told = v == "1",
                "update" => s.update = v != "0",
                "checked" => s.checked = v.into(),
                "noticed" => s.noticed = v.into(),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let text = format!(
            "on={}\r\nsplit={}\r\ndns={}\r\nonly={}\r\nlang={}\r\ntold={}\r\nupdate={}\r\nchecked={}\r\nnoticed={}\r\n",
            self.on as u8,
            self.split.name(),
            self.dns.map_or("off", |i| crate::doh::PROVIDERS[i].id),
            self.rules.only as u8,
            self.lang,
            self.told as u8,
            self.update as u8,
            self.checked,
            self.noticed
        );
        self.write(FILE, &text)?;
        self.write(SITES, &self.rules.sites.text())?;
        self.write(EXCEPT, &self.rules.except.text())
    }

    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let to = self.folder.join(name);
        if std::fs::read(&to).is_ok_and(|b| b == text.as_bytes()) {
            return Ok(());
        }
        let tmp = self.folder.join(format!("{name}.new"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &to)
    }
}
