//! 한국어와 영어 문구. 쓰는 곳에 두 말을 나란히 적는다.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// `ko`·`en`, 비어 있으면 윈도 언어를 따른다.
pub fn set(lang: &str) {
    let korean = match lang {
        "ko" => true,
        "en" => false,
        _ => unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x12 },
    };
    ENGLISH.store(!korean, Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}

pub fn t<'a>(ko: &'a str, en: &'a str) -> &'a str {
    if english() { en } else { ko }
}

pub fn name() -> &'static str {
    t(crate::name::KO, crate::name::EN)
}
