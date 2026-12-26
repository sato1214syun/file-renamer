use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::model::{CandidateStatus, FileEntry, RenameCandidate};
use crate::rule::{ApplyContext, CompiledRule, Rule};
use crate::token::parent_names;
use crate::util::path_key;
use crate::validate::validate_name;

/// ルール自体のエラー（正規表現の誤りなど）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// ルール一覧での位置（0 始まり、無効化されたルールも数える）
    pub index: usize,
    pub message: String,
}

/// プレビューと実行の両方に使う、確定前のリネーム計画。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenamePlan {
    pub items: Vec<RenameCandidate>,
    pub rule_error: Option<RuleError>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanSummary {
    pub total: usize,
    pub ready: usize,
    pub unchanged: usize,
    pub errors: usize,
}

impl RenamePlan {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn executable_items(&self) -> impl Iterator<Item = &RenameCandidate> + '_ {
        self.items.iter().filter(|c| c.will_rename())
    }

    pub fn summary(&self) -> PlanSummary {
        let mut s = PlanSummary {
            total: self.items.len(),
            ..Default::default()
        };
        for c in &self.items {
            match &c.status {
                CandidateStatus::Ready => s.ready += 1,
                CandidateStatus::Unchanged => s.unchanged += 1,
                _ => s.errors += 1,
            }
        }
        s
    }

    /// 最初のエラーの説明（なければ None）。
    pub fn first_error(&self) -> Option<String> {
        if let Some(e) = &self.rule_error {
            return Some(format!("ルール {}: {}", e.index + 1, e.message));
        }
        self.items.iter().find_map(|c| {
            c.status
                .error_message()
                .map(|msg| format!("{msg}: {}", c.new_name))
        })
    }

    /// 実行してよい状態か（ルールエラーなし・エラー 0 件・変更 1 件以上）。
    pub fn can_execute(&self) -> bool {
        let s = self.summary();
        self.rule_error.is_none() && s.errors == 0 && s.ready > 0
    }
}

/// エントリにルールを順番に適用し、検証・衝突検出まで行ったプランを返す。
///
/// `exists` はディスク上にパスが存在するかを返す関数（テストではモックに差し替え可能）。
pub fn build_plan<F>(entries: &[FileEntry], rules: &[Rule], exists: F) -> RenamePlan
where
    F: Fn(&Path) -> bool,
{
    let mut compiled: Vec<CompiledRule<'_>> = Vec::new();
    let mut rule_error = None;
    for (index, rule) in rules.iter().enumerate().filter(|(_, r)| r.enabled) {
        match rule.compile() {
            Ok(c) => compiled.push(c),
            Err(message) => {
                rule_error = Some(RuleError { index, message });
                break;
            }
        }
    }

    let mut items = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let source = entry.path.clone();
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let (new_name, status) = if !exists(&source) {
            (name, CandidateStatus::Invalid("見つかりません".into()))
        } else if rule_error.is_some() {
            (name, CandidateStatus::RuleError)
        } else {
            let parents = parent_names(&source);
            let ctx = ApplyContext {
                index,
                is_dir: entry.is_dir,
                parents: &parents,
            };
            let new_name = compiled
                .iter()
                .fold(name.clone(), |name, rule| rule.apply(&name, &ctx));
            let status = if new_name == name {
                CandidateStatus::Unchanged
            } else if let Err(msg) = validate_name(&new_name) {
                CandidateStatus::Invalid(msg)
            } else {
                CandidateStatus::Ready
            };
            (new_name, status)
        };

        let destination = if status == CandidateStatus::Ready {
            source.with_file_name(&new_name)
        } else {
            source.clone()
        };
        items.push(RenameCandidate {
            source,
            destination,
            new_name,
            is_dir: entry.is_dir,
            status,
        });
    }

    detect_conflicts(&mut items, &exists);
    RenamePlan { items, rule_error }
}

fn detect_conflicts<F: Fn(&Path) -> bool>(items: &mut [RenameCandidate], exists: &F) {
    // 1. 一覧に含まれない既存ファイルとの衝突。
    //    （大文字小文字のみの変更や名前の入れ替えは、変更元が一覧内にあるため除外される）
    let source_keys: HashSet<String> = items.iter().map(|c| path_key(&c.source)).collect();
    for c in items.iter_mut().filter(|c| c.will_rename()) {
        if !source_keys.contains(&path_key(&c.destination)) && exists(&c.destination) {
            c.status = CandidateStatus::Conflict("同名のファイルが既に存在します".into());
        }
    }

    // 2. 実行後の最終パスの重複。衝突扱いにした項目は元の場所に留まるため、収束するまで繰り返す。
    loop {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for c in items.iter() {
            *counts.entry(path_key(c.final_path())).or_default() += 1;
        }
        let mut changed = false;
        for c in items.iter_mut().filter(|c| c.will_rename()) {
            if counts.get(&path_key(&c.destination)).copied().unwrap_or(0) > 1 {
                c.status = CandidateStatus::Conflict("変更後の名前が重複しています".into());
                c.destination = c.source.clone();
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::rule::RuleKind;

    fn rule(kind: RuleKind, a: &str, b: &str) -> Rule {
        Rule {
            a: a.into(),
            b: b.into(),
            ..Rule::new(kind)
        }
    }

    /// `names` を対象にする。`others` は対象外だがディスク上にある項目。
    fn plan(names: &[&str], rules: &[Rule], others: &[&str]) -> RenamePlan {
        let path = |n: &&str| PathBuf::from("/data").join(n);
        let entries: Vec<FileEntry> = names
            .iter()
            .map(|n| FileEntry {
                path: path(n),
                is_dir: false,
            })
            .collect();
        let disk: HashSet<PathBuf> = names.iter().chain(others).map(path).collect();
        build_plan(&entries, rules, |p| disk.contains(p))
    }

    #[test]
    fn numbering_follows_entry_order() {
        let p = plan(&["b.txt", "a.txt"], &[rule(RuleKind::Number, "_", "")], &[]);
        assert_eq!(p.items[0].new_name, "001_b.txt");
        assert_eq!(p.items[1].new_name, "002_a.txt");
    }

    #[test]
    fn extension_is_split_again_for_each_rule() {
        let rules = [
            rule(RuleKind::Extension, "jpg", ""),
            rule(RuleKind::Suffix, "_x", ""),
        ];
        assert_eq!(plan(&["a.txt"], &rules, &[]).items[0].new_name, "a_x.jpg");
    }

    #[test]
    fn parent_folder_from_path() {
        let p = plan(
            &["sub/a.txt"],
            &[rule(RuleKind::Prefix, r"\f1-\f0-", "")],
            &[],
        );
        assert_eq!(p.items[0].new_name, "data-sub-a.txt");
    }

    #[test]
    fn duplicate_destinations_conflict() {
        let p = plan(
            &["a1.txt", "a2.txt"],
            &[rule(RuleKind::Regex, r"\d", "")],
            &[],
        );
        assert!(
            p.items
                .iter()
                .all(|c| matches!(c.status, CandidateStatus::Conflict(_)))
        );
        assert!(!p.can_execute());
        assert_eq!(
            p.first_error().as_deref(),
            Some("変更後の名前が重複しています: a.txt")
        );
    }

    #[test]
    fn existing_and_missing_files() {
        let rules = [rule(RuleKind::Prefix, "x", "")];
        let p = plan(&["a.txt"], &rules, &["xa.txt"]);
        assert!(matches!(p.items[0].status, CandidateStatus::Conflict(_)));

        let entry = FileEntry {
            path: "/data/gone.txt".into(),
            is_dir: false,
        };
        let p = build_plan(&[entry], &rules, |_| false);
        assert!(matches!(p.items[0].status, CandidateStatus::Invalid(_)));
    }

    #[test]
    fn swap_names_is_allowed() {
        let replace = |a, b| rule(RuleKind::Replace, a, b);
        let p = plan(
            &["a.txt", "b.txt"],
            &[replace("a", "x"), replace("b", "a"), replace("x", "b")],
            &[],
        );
        assert_eq!(p.summary().ready, 2);
        assert!(p.can_execute());
    }

    #[test]
    fn invalid_name_reported() {
        let p = plan(&["a.txt"], &[rule(RuleKind::Suffix, "/", "")], &[]);
        assert!(matches!(p.items[0].status, CandidateStatus::Invalid(_)));
    }

    #[test]
    fn rule_error_reports_index() {
        let mut rules = [
            rule(RuleKind::Regex, "(", ""),
            rule(RuleKind::Replace, "a", "b"),
            rule(RuleKind::Regex, "[", ""),
        ];
        rules[0].enabled = false;
        let p = plan(&["a.txt", "b.txt"], &rules, &[]);
        assert_eq!(p.rule_error.as_ref().map(|e| e.index), Some(2));
        assert_eq!(p.summary().errors, 2);
        assert!(!p.can_execute());
    }
}
