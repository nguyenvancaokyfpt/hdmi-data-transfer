//! User interface languages. English text is the key; other languages live in their own table.
//!
//! Everything below the UI reports errors in English. The UI translates them when it shows them.
mod vi;

use gpui_kit::SharedString;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

static VIETNAMESE: AtomicBool = AtomicBool::new(false);
const LANG_VIETNAMESE: u16 = 0x2A;

/// Uses the language from the settings, otherwise the language of Windows.
pub fn apply() {
    let vi = match crate::settings::get().language.as_deref() {
        Some(l) => l == "vi",
        None => unsafe { GetUserDefaultUILanguage() & 0x3FF == LANG_VIETNAMESE },
    };
    VIETNAMESE.store(vi, Relaxed);
}

fn find(text: &str) -> Option<&'static str> { vi::TEXT.iter().find(|t| t.0 == text).map(|t| t.1) }

/// Translates a whole text, or the part before ": " when the rest is a technical detail.
pub fn tr(text: &str) -> SharedString {
    if !VIETNAMESE.load(Relaxed) { return text.to_string().into(); }
    if let Some(t) = find(text) { return t.into(); }
    match text.split_once(": ").and_then(|(head, detail)| Some((find(head)?, detail))) {
        Some((head, detail)) => format!("{head}: {detail}").into(),
        None => text.to_string().into(),
    }
}

/// Translates a template, then fills each `{}` in order. Used through `tr!`.
pub fn fill(template: &str, args: &[&dyn Display]) -> SharedString {
    let t = tr(template);
    let mut parts = t.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    for (i, p) in parts.enumerate() {
        if let Some(a) = args.get(i) { out += &a.to_string(); }
        out += p;
    }
    out.into()
}

macro_rules! tr {
    ($text:literal $(, $arg:expr)* $(,)?) => { $crate::i18n::fill($text, &[$(&$arg as &dyn std::fmt::Display),*]) };
}

/// One decimal, with the decimal separator of the current language.
pub fn decimal(v: f64) -> String {
    let s = format!("{v:.1}");
    if VIETNAMESE.load(Relaxed) { s.replace('.', ",") } else { s }
}

/// Local date and time of a moment in Unix seconds.
fn local(t: u64) -> SYSTEMTIME {
    let ticks = t.saturating_add(11_644_473_600).saturating_mul(10_000_000); // 100 ns units since 1601
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local);
    }
    local
}

/// Local time of day, with the date when it is not today.
pub fn moment(t: u64, now: u64) -> String { describe(&local(t), &local(now), VIETNAMESE.load(Relaxed)) }

fn describe(t: &SYSTEMTIME, now: &SYSTEMTIME, vietnamese: bool) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let time = format!("{:02}:{:02}", t.wHour, t.wMinute);
    if (t.wYear, t.wMonth, t.wDay) == (now.wYear, now.wMonth, now.wDay) { return time; }
    if vietnamese { return format!("{time} {:02}/{:02}", t.wDay, t.wMonth); }
    format!("{time}, {} {}", t.wDay, MONTHS.get((t.wMonth as usize).wrapping_sub(1)).unwrap_or(&""))
}

#[cfg(test)]
mod tests {
    use super::{describe, find, local, vi};
    use windows_sys::Win32::Foundation::SYSTEMTIME;

    #[test]
    fn moments() {
        let at = |day, hour| SYSTEMTIME { wYear: 2027, wMonth: 1, wDay: day, wHour: hour, wMinute: 5, ..Default::default() };
        assert_eq!(describe(&at(1, 20), &at(1, 9), true), "20:05");
        assert_eq!(describe(&at(5, 8), &at(1, 9), true), "08:05 05/01");
        assert_eq!(describe(&at(5, 8), &at(1, 9), false), "08:05, 5 Jan");
        assert_eq!(local(1798761600 + 43200).wYear, 2027); // 1 January 2027, 12:00 UTC
    }

    #[test]
    fn every_text_is_translated() {
        for source in [include_str!("main.rs"), include_str!("claude/view.rs"), include_str!("settings.rs")] {
            for start in ["tr(\"", "tr!(\"", "section(\"", " text(\"", "(text(\""] {
                for rest in source.split(start).skip(1) {
                    let text = rest.split('"').next().unwrap();
                    assert!(find(text).is_some(), "no Vietnamese text for: {text}");
                }
            }
        }
    }

    #[test]
    fn placeholders_match() {
        for (en, vi) in vi::TEXT { assert_eq!(en.matches("{}").count(), vi.matches("{}").count(), "{en}"); }
    }
}
