use super::{Act, HWND};
use std::{cell::Cell, fs, io, path::PathBuf};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Settings {
    en: bool,
    night: bool,
}

// Each window and its drawing caches live on the same UI thread. Git workers
// return data and diagnostics, which are localized only at display time.
thread_local! {
    static UI: Cell<Settings> = Cell::new(Settings::default());
}
impl Settings {
    fn parse(s: &str) -> Self {
        let mut out = Self::default();
        for line in s.lines() {
            match line.trim() {
                "language=en" => out.en = true,
                "language=zh" => out.en = false,
                "theme=dark" => out.night = true,
                "theme=light" => out.night = false,
                _ => (),
            }
        }
        out
    }
    fn encode(self) -> String {
        format!(
            "language={}\r\ntheme={}\r\n",
            if self.en { "en" } else { "zh" },
            if self.night { "dark" } else { "light" }
        )
    }
}
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("LineDiff"))
}
pub fn load() {
    if let Some(dir) = folder()
        && let Ok(data) = fs::read_to_string(dir.join("settings.ini"))
    {
        UI.set(Settings::parse(&data));
    }
}
pub fn save() -> io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let dir = folder().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("settings.ini"), UI.get().encode())
}
pub fn toggle(action: Act) {
    let mut s = UI.get();
    match action {
        Act::Language => s.en = !s.en,
        Act::Theme => s.night = !s.night,
        _ => return,
    }
    UI.set(s);
}
pub fn english() -> bool {
    UI.get().en
}
pub fn dark() -> bool {
    UI.get().night
}
pub fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if english() { en } else { zh }
}
pub fn theme_label() -> &'static str {
    if dark() {
        tr("切换到浅色主题", "Switch to light theme")
    } else {
        tr("切换到暗色主题", "Switch to dark theme")
    }
}
macro_rules! loc {
    ($zh:literal,$en:literal $(,$value:expr)* $(,)?) => {
        if crate::prefs::english() {format!($en $(,$value)*)} else {format!($zh $(,$value)*)}
    };
}

pub unsafe fn window_theme(h: HWND) {
    if !h.is_null() {
        let on = u32::from(dark());
        DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&on as *const u32).cast(),
            4,
        );
    }
}

// Shared RGB palette for both GDI operations and premultiplied AA surfaces.
// Animated focus accents use their computed color in either theme.
pub fn color(day: u32) -> u32 {
    if !dark() {
        return day;
    }
    match day {
        0xffffff => 0x1e1f22, // editor
        0xf7f8fa => 0x2b2d30, // toolbar and side panes
        0xe6e9ef => 0x393b40,
        0x0a0a0a => 0xcbd1dc,
        0x22242b | 0x111318 => 0xdde1e8,
        0x617087 => 0xa1abba,
        0x235fba => 0x82b5ff,
        0x127449 | 0x19784a => 0x78d59a,
        0xb33c42 | 0x994947 => 0xff9397,
        0xe0ecff => 0x30476b,
        0x925c16 => 0xedb776,
        // Line, word and scroll-map highlights
        0xe6eef9 => 0x25364d,
        0xe0f4df => 0x213b30,
        0xf1f1f1 => 0x412c32,
        0xc1d8f5 => 0x324f77,
        0xbde6be => 0x2e5842,
        0xd6d6d6 => 0x693b46,
        0x91b7e4 => 0x5689c6,
        0x80d785 => 0x5da479,
        0xb6b6b6 => 0xcd707b,
        0xa6ccfa => 0x355b93,
        0xffe89c => 0x715523,
        // Comments, strings, directives, numbers and keywords
        0x81899c => 0x9ba5b3,
        0x007e36 => 0x9fcb83,
        0xb47600 => 0xe5c17f,
        0x153dea => 0x80b9ee,
        0x0000fc => 0xffa778,
        // File badges
        0x7e50a7 => 0xd1a7ff,
        0xede5fd => 0x47375a,
        0x235fb6 => 0x9dc8ff,
        0xddeafa => 0x294568,
        0x9a4816 => 0xffb17a,
        0xffe6ce => 0x543728,
        0x12616f => 0x81d5e8,
        0xc9f0f2 => 0x264852,
        0x29644c => 0x8ce2b7,
        0xd9f2e6 => 0x2d4b40,
        0x55647b => 0xb8c3d6,
        0xe8ebf1 => 0x3d424b,
        // Controls, tabs, dividers, gutters and scrollbars
        0xa9afbb => 0x6e747f,
        0xd7dfec | 0xc7d1df => 0x494f5a,
        0xc5cfde | 0xaeb3c0 | 0xcfd3dc => 0x535862,
        0xe8ebf0 | 0xeceff4 | 0xeff1f5 | 0xedf0f5 | 0xe1e5eb => 0x393d44,
        0x62697d | 0x535968 | 0x818897 => 0xb5bcc8,
        0x6797db | 0x3574f0 => 0x548af7,
        0x139975 => 0x64c5a6,
        0xd8dbe2 | 0xdee2e9 | 0xc6cfdc => 0x484c55,
        0x94a0b3 | 0xa1a9b5 => 0x8c97a8,
        0xb8c3d1 => 0x545b68,
        0xdceafd => 0x314f74,
        0x93afd7 => 0x679def,
        0x8490a3 => 0xc2c8d3,
        0xa2aaba => 0x939cac,
        0xb7bac1 | 0xb4bac5 => 0x777e89,
        0xe2e2e2 | 0xdcdfe4 | 0xc7cfdb => 0x494f59,
        0xedf3fc => 0x303b4c,
        _ => day,
    }
}

// Only application diagnostics pass through this table. Never translate source
// text, paths, commit messages, branch names or arbitrary substrings.
pub fn notice(message: &str) -> &str {
    if !english() {
        return message;
    }
    match message {
        "原提交或对比基准已不可用" => {
            "The saved commit or base revision is no longer available."
        }
        "该文件已不在改动列表中，请从项目总览查看当前改动" => {
            "This file is no longer in the change list. Open the project to see current changes."
        }
        "找不到原项目目录，可能已移动或删除" => {
            "Project folder not found. It may have moved or been deleted."
        }
        "原目录已不再是该 Git 项目的根目录" => {
            "The original directory is no longer the root of this Git project."
        }
        "找不到对比文件，可能已移动或删除" => {
            "Comparison file missing. It may have moved or been deleted."
        }
        "文件名含换行符" => "File names with line breaks are unsupported.",
        "Git 中无法读取该文件或对象不是普通文件" => {
            "Git cannot read this file or the object is not a regular file."
        }
        "无效的文件长度" => "Invalid file size.",
        "仓库文件超过 6 MiB" => "Repository file exceeds 6 MiB.",
        "文件超过 6 MiB" => "File exceeds 6 MiB.",
        "暂不支持二进制文件和 UTF-16" => "Binary files and UTF-16 are unsupported.",
        "文件不是 UTF-8 编码" => "File is not encoded in UTF-8.",
        "文件行数或单行长度超过限制" => {
            "File has too many lines or a line exceeds the length limit."
        }
        "仅支持 6 MiB 以内的普通文件" => "Select a regular file up to 6 MiB.",
        "路径编码不受支持" => "Unsupported path encoding.",
        "Git 状态为空" => "Missing Git status.",
        "Git 路径为空" => "Missing Git path.",
        "路径编码错误" => "Invalid path encoding.",
        "请打开一个 Git 仓库，或同时拖入两个文件" => {
            "Open a Git repository or drop two files together."
        }
        "先打开一个 Git 仓库" => "Open a Git repository first.",
        "这个仓库还没有提交" => "This repository has no commits yet.",
        "无法解析提交信息" => "Could not parse commit details.",
        "无法读取提交编号" => "Could not read the commit hash.",
        "未选择仓库" => "No repository selected.",
        "没有更多提交" => "No more commits.",
        "此提交没有文件差异" => "No file changes in this commit.",
        "工作区没有改动" => "Working tree clean",
        "仅换行格式或末尾换行不同" => "Only line endings or the final newline differ.",
        "请先选择提交" => "Select a commit first.",
        "正在读取文件…" => "Loading file…",
        "已取消读取，点击标签可重新打开" => {
            "Loading canceled. Select the tab to try again."
        }
        _ => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip() {
        for en in [true, false] {
            for night in [true, false] {
                let s = Settings { en, night };
                assert_eq!(Settings::parse(&s.encode()), s);
            }
        }
        assert_eq!(
            Settings::parse("theme=broken\nlanguage=unknown"),
            Settings::default()
        );
    }
}
