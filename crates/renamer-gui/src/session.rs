//! 前回終了時の状態（編集中のルール・表示設定・開いていたフォルダ）を自動保存・復元する。

use std::path::PathBuf;

use renamer_core::{Rule, legacy::migrate_preset};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::ThemeMode;

pub const DEFAULT_LEFT_WIDTH: f32 = 400.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub rules: Vec<Rule>,
    /// 各ルールの設定欄を開いているか（`rules` と同じ並び）
    pub open: Vec<bool>,
    /// 読み出しているルールセットの名前（なければ空）
    pub loaded_set: String,
    pub theme: ThemeMode,
    pub compact: bool,
    pub hide_same: bool,
    pub show_hidden: bool,
    pub last_folder: Option<PathBuf>,
    /// 左カラムの幅
    pub left_width: f32,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            open: Vec::new(),
            loaded_set: String::new(),
            theme: ThemeMode::default(),
            compact: false,
            hide_same: false,
            show_hidden: false,
            last_folder: None,
            left_width: DEFAULT_LEFT_WIDTH,
        }
    }
}

impl Session {
    fn path() -> Option<PathBuf> {
        renamer_fs::app_data_dir().map(|d| d.join("session.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .and_then(Self::from_json)
            .unwrap_or_default()
    }

    fn from_json(value: Value) -> Option<Self> {
        if value.get("rules").is_some() {
            return serde_json::from_value(value).ok();
        }
        // v0.4 以前の形式
        let preset = value.get("preset")?;
        Some(Self {
            rules: migrate_preset(preset),
            theme: serde_json::from_value(value["theme"].clone()).unwrap_or_default(),
            show_hidden: preset["scan_options"]["include_hidden"]
                .as_bool()
                .unwrap_or(false),
            left_width: value["layout"]["left_width"]
                .as_f64()
                .map_or(DEFAULT_LEFT_WIDTH, |w| w as f32),
            ..Self::default()
        })
    }

    pub fn save(&self) -> renamer_core::Result<()> {
        match Self::path() {
            Some(path) => renamer_fs::write_json(&path, self),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_and_new_sessions() {
        let old = r#"{"preset":{"rules":[{"enabled":true,"rule":{"type":"case","mode":"Title"}}],
            "scan_options":{"include_hidden":true}},"theme":"Dark","layout":{"left_width":442.0}}"#;
        let s = Session::from_json(serde_json::from_str(old).unwrap()).unwrap();
        assert_eq!(s.rules[0].a, "title");
        assert_eq!(s.theme, ThemeMode::Dark);
        assert!(s.show_hidden);
        assert_eq!(s.left_width, 442.0);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(Session::from_json(json).unwrap(), s);
    }
}
