//! フォルダの中身の一覧と、移動先として表示する「場所」。

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use renamer_core::{RenamerError, Result, natural_cmp};
use serde::{Deserialize, Serialize};

use crate::execute::TEMP_PREFIX;

/// 一覧の 1 行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub modified: Option<SystemTime>,
}

/// フォルダ直下の項目を、フォルダ → ファイルの順に自然順で返す。
pub fn list_dir(path: &Path, include_hidden: bool) -> Result<Vec<DirItem>> {
    let read = std::fs::read_dir(path).map_err(|e| RenamerError::io(path, e))?;
    let mut items: Vec<DirItem> = read
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            if name.starts_with(TEMP_PREFIX) || (!include_hidden && is_hidden(&path, &name)) {
                return None;
            }
            // リンク切れの場合はリンク自体の情報を使う
            let meta = std::fs::metadata(&path)
                .or_else(|_| std::fs::symlink_metadata(&path))
                .ok();
            Some(DirItem {
                name,
                is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                modified: meta.and_then(|m| m.modified().ok()),
                path,
            })
        })
        .collect();
    items.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    Ok(items)
}

fn is_hidden(path: &Path, name: &str) -> bool {
    name.starts_with('.') || has_hidden_attribute(path)
}

#[cfg(windows)]
fn has_hidden_attribute(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn has_hidden_attribute(_path: &Path) -> bool {
    false
}

/// 移動先として表示する場所。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
}

/// 表示する場所の一覧（追加したフォルダ → 標準のフォルダ → ドライブ）。存在しないものは除く。
/// 切断されたドライブの確認に時間がかかることがあるため、UI スレッドでは呼ばないこと。
pub fn list_places(added: &[Place]) -> Vec<Place> {
    let standard = [
        ("ホーム", dirs::home_dir()),
        ("デスクトップ", dirs::desktop_dir()),
        ("ドキュメント", dirs::document_dir()),
        ("ダウンロード", dirs::download_dir()),
        ("ピクチャ", dirs::picture_dir()),
    ]
    .into_iter()
    .filter_map(|(name, path)| {
        Some(Place {
            name: name.into(),
            path: path?,
        })
    });
    let mut places: Vec<Place> = Vec::new();
    for place in added.iter().cloned().chain(standard).chain(volumes()) {
        if place.path.is_dir() && !places.iter().any(|p| p.path == place.path) {
            let name = unique_name(&places, &place.name);
            places.push(Place { name, ..place });
        }
    }
    places
}

#[cfg(windows)]
fn volumes() -> Vec<Place> {
    ('C'..='Z')
        .map(|c| Place {
            name: format!("{c}:"),
            path: PathBuf::from(format!("{c}:\\")),
        })
        .collect()
}

#[cfg(not(windows))]
fn volumes() -> Vec<Place> {
    let mut places = vec![Place {
        name: "コンピュータ".into(),
        path: "/".into(),
    }];
    if cfg!(target_os = "macos") {
        for item in list_dir(Path::new("/Volumes"), false).unwrap_or_default() {
            places.push(Place {
                name: item.name,
                path: item.path,
            });
        }
    }
    places
}

/// 同じ名前の場所があれば `_2`, `_3` … を付ける。
fn unique_name(places: &[Place], base: &str) -> String {
    let used = |name: &str| places.iter().any(|p| p.name == name);
    if !used(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base}_{i}"))
        .find(|name| !used(name))
        .unwrap_or_default()
}

fn added_places_file() -> Option<PathBuf> {
    crate::app_data_dir().map(|d| d.join("folders.json"))
}

/// 「＋」で追加したフォルダ。
pub fn load_added_places() -> Vec<Place> {
    added_places_file()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_added_places(places: &[Place]) -> Result<()> {
    let path = added_places_file().ok_or_else(crate::no_data_dir)?;
    crate::write_json(&path, places)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TempDir;

    #[test]
    fn lists_directories_first_in_natural_order() {
        let dir = TempDir::new();
        for name in ["b10.txt", "b2.txt", ".hidden", "z/c.txt"] {
            dir.touch(name);
        }
        let names = |hidden| -> Vec<String> {
            list_dir(dir.path(), hidden)
                .unwrap()
                .into_iter()
                .map(|i| i.name)
                .collect()
        };
        assert_eq!(names(false), ["z", "b2.txt", "b10.txt"]);
        assert_eq!(names(true).len(), 4);
        assert!(list_dir(&dir.path().join("none"), false).is_err());
    }

    #[test]
    fn added_places_come_first_without_duplicates() {
        let dir = TempDir::new();
        dir.touch("a/x/1");
        dir.touch("b/x/1");
        let place = |rel: &str| Place {
            name: "x".into(),
            path: dir.path().join(rel),
        };
        let places = list_places(&[place("a/x"), place("b/x"), place("a/x"), place("none")]);
        assert_eq!(places[0].name, "x");
        assert_eq!(places[1].name, "x_2");
        assert!(places[2..].iter().all(|p| !p.path.starts_with(dir.path())));
    }
}
