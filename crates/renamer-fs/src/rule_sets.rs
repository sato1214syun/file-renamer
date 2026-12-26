//! ルールセットの保存と、設定 JSON の書き出し・取り込み（Scriptable 版と共通の形式）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use renamer_core::{MAX_RULES, RenamerError, Result, Rule, legacy::migrate_preset};
use serde_json::{Value, json};

/// 名前 → ルール一覧。
pub type RuleSets = BTreeMap<String, Vec<Rule>>;

const FORMAT: &str = "flex-renamer-web-presets";
const MAX_IMPORT_BYTES: u64 = 1_048_576;
pub const MAX_SET_NAME: usize = 80;

/// 保存済みのルールセットを読み込む。初回は v0.4 以前の `presets/*.json` から変換する
/// （元のファイルは残す）。
pub fn load_rule_sets() -> RuleSets {
    crate::app_data_dir()
        .map(|dir| load_from(&dir))
        .unwrap_or_default()
}

fn load_from(dir: &Path) -> RuleSets {
    let path = sets_file(dir);
    match fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => parse_sets(&value),
            Err(err) => {
                // 次の保存で失われないよう、壊れたファイルは別名で残す
                tracing::error!("ルールセットを読み込めません: {err}");
                let _ = fs::rename(&path, path.with_extension("json.broken"));
                RuleSets::new()
            }
        },
        Err(_) => load_old_presets(&dir.join("presets")),
    }
}

fn sets_file(dir: &Path) -> PathBuf {
    dir.join("rule-sets.json")
}

pub fn save_rule_sets(sets: &RuleSets) -> Result<()> {
    let dir = crate::app_data_dir().ok_or_else(crate::no_data_dir)?;
    crate::write_json(&sets_file(&dir), sets)
}

fn load_old_presets(dir: &Path) -> RuleSets {
    let Ok(read) = fs::read_dir(dir) else {
        return RuleSets::new();
    };
    read.filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let name = p.file_stem()?.to_string_lossy().into_owned();
            let value: Value = serde_json::from_slice(&fs::read(&p).ok()?).ok()?;
            Some((name, migrate_preset(&value)))
        })
        .collect()
}

/// 1 件だけのルールも、配列と同じように扱う。不明な種類のルールは飛ばす。
fn parse_rules(value: &Value) -> Vec<Rule> {
    match value {
        Value::Array(list) => list.iter().filter_map(Rule::from_json).collect(),
        other => Rule::from_json(other).into_iter().collect(),
    }
}

fn parse_sets(value: &Value) -> RuleSets {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, rules)| (name.clone(), parse_rules(rules)))
        .collect()
}

/// 取り込んだ設定。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedSettings {
    pub sets: RuleSets,
    /// 書き出し時に編集中だったルール
    pub current: Vec<Rule>,
}

pub fn export_settings(path: &Path, sets: &RuleSets, current: &[Rule]) -> Result<()> {
    let value = json!({
        "format": FORMAT,
        "version": 2,
        "presets": sets,
        "currentRules": current,
    });
    crate::write_json(path, &value)
}

pub fn import_settings(path: &Path) -> Result<ImportedSettings> {
    let size = fs::metadata(path)
        .map_err(|e| RenamerError::io(path, e))?
        .len();
    if size > MAX_IMPORT_BYTES {
        return Err(RenamerError::Other("JSONは1MB以下にしてください".into()));
    }
    let text = fs::read_to_string(path).map_err(|e| RenamerError::io(path, e))?;
    parse_settings(&text)
}

fn parse_settings(text: &str) -> Result<ImportedSettings> {
    let unsupported = || RenamerError::Other("対応していないJSONです".into());
    let value: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| unsupported())?;
    if value["format"] != FORMAT
        || !matches!(value["version"].as_u64(), Some(1 | 2))
        || !value["presets"].is_object()
    {
        return Err(unsupported());
    }
    let mut sets = parse_sets(&value["presets"]);
    sets.retain(|name, rules| {
        !name.is_empty()
            && name.chars().count() <= MAX_SET_NAME
            && (1..=MAX_RULES).contains(&rules.len())
    });
    let current = value
        .get("currentRules")
        .or_else(|| value.get("currentRule"))
        .map(parse_rules)
        .unwrap_or_default();
    Ok(ImportedSettings { sets, current })
}

#[cfg(test)]
mod tests {
    use renamer_core::RuleKind;

    use super::*;
    use crate::test_util::TempDir;

    #[test]
    fn export_and_import() {
        let dir = TempDir::new();
        let path = dir.path().join("settings.json");
        let rules: Vec<Rule> = RuleKind::ALL.iter().map(|k| Rule::new(*k)).collect();
        // ファイル名に使えない文字も名前に使える
        let sets = RuleSets::from([("a/b: 日本語".to_string(), rules.clone())]);
        export_settings(&path, &sets, &rules[..2]).unwrap();
        let imported = import_settings(&path).unwrap();
        assert_eq!(imported.sets, sets);
        assert_eq!(imported.current, rules[..2]);
    }

    #[test]
    fn imports_scriptable_json() {
        let imported = parse_settings(
            r#"{"format":"flex-renamer-web-presets","version":1,
              "presets":{"one":{"type":"trim","side":"end"},"none":[{"type":"?"}],"":[{"type":"trim"}]},
              "currentRule":{"type":"paren","fullwidth":false}}"#,
        )
        .unwrap();
        assert_eq!(imported.sets.keys().collect::<Vec<_>>(), ["one"]);
        assert_eq!(imported.current[0].kind, RuleKind::Paren);
        assert!(!imported.current[0].fullwidth);
        for bad in [
            "",
            "{}",
            r#"{"format":"flex-renamer-web-presets","version":3,"presets":{}}"#,
        ] {
            assert!(parse_settings(bad).is_err());
        }
    }

    #[test]
    fn migrates_old_presets_and_keeps_broken_file() {
        let dir = TempDir::new();
        fs::create_dir(dir.path().join("presets")).unwrap();
        fs::write(
            dir.path().join("presets/old.json"),
            r#"{"rules":[{"enabled":true,"rule":{"type":"prefix","value":"x"}}]}"#,
        )
        .unwrap();
        let sets = load_from(dir.path());
        assert_eq!(sets["old"][0].a, "x");

        fs::write(sets_file(dir.path()), "{broken").unwrap();
        assert!(load_from(dir.path()).is_empty());
        assert!(dir.path().join("rule-sets.json.broken").exists());
    }
}
