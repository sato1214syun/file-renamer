//! v0.4 以前のルール JSON（種類ごとに項目が異なる形式）を現在の形式に変換する。

use serde::Deserialize;
use serde_json::Value;

use crate::rule::{Placement, Rule, RuleKind, Scope};

#[derive(Deserialize)]
struct OldEntry {
    enabled: bool,
    rule: OldRule,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OldRule {
    Replace {
        from: String,
        to: String,
        case_sensitive: bool,
    },
    RegexReplace {
        pattern: String,
        replacement: String,
    },
    Prefix {
        value: String,
    },
    Suffix {
        value: String,
    },
    Insert {
        position: i64,
        value: String,
    },
    Remove {
        start: i64,
        count: i64,
    },
    Numbering {
        start: i64,
        step: i64,
        digits: i64,
        separator: String,
        position: String,
    },
    Case {
        mode: String,
    },
    WidthConvert {
        direction: String,
        alnum: bool,
        symbol: bool,
        space: bool,
        katakana: bool,
    },
    Extension {
        mode: String,
        extension: String,
    },
}

/// 旧プリセット（`{"rules": [...], "plan_options": {...}}`）のルールを変換する。
/// 読み取れないルールは飛ばす。
pub fn migrate_preset(preset: &Value) -> Vec<Rule> {
    let include_extension = preset["plan_options"]["include_extension"]
        .as_bool()
        .unwrap_or(false);
    preset["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| OldEntry::deserialize(v).ok())
        .map(|entry| {
            let mut rule = convert(entry.rule);
            rule.enabled &= entry.enabled;
            if include_extension {
                rule.scope = Scope::All;
            }
            rule
        })
        .collect()
}

fn convert(old: OldRule) -> Rule {
    let new = Rule::new;
    match old {
        OldRule::Replace {
            from,
            to,
            case_sensitive,
        } => Rule {
            a: from,
            b: to,
            ignorecase: !case_sensitive,
            ..new(RuleKind::Replace)
        },
        OldRule::RegexReplace {
            pattern,
            replacement,
        } => Rule {
            a: pattern,
            b: replacement,
            ..new(RuleKind::Regex)
        },
        OldRule::Prefix { value } => Rule {
            a: value,
            ..new(RuleKind::Prefix)
        },
        OldRule::Suffix { value } => Rule {
            a: value,
            ..new(RuleKind::Suffix)
        },
        OldRule::Insert { position, value } => Rule {
            a: value,
            position,
            ..new(RuleKind::Insert)
        },
        OldRule::Remove { start, count } => Rule {
            position: start,
            count,
            ..new(RuleKind::Delete)
        },
        OldRule::Numbering {
            start,
            step,
            digits,
            separator,
            position,
        } => Rule {
            a: separator,
            start,
            step,
            digits,
            placement: if position == "Prefix" {
                Placement::Prefix
            } else {
                Placement::Suffix
            },
            ..new(RuleKind::Number)
        },
        OldRule::Case { mode } => Rule {
            a: mode.to_lowercase(),
            ..new(RuleKind::Case)
        },
        OldRule::WidthConvert {
            direction,
            alnum,
            symbol,
            space,
            katakana,
        } => Rule {
            tofull: direction == "ToFull",
            alnum,
            symbol,
            space,
            katakana,
            ..new(RuleKind::WidthTypes)
        },
        OldRule::Extension { mode, extension } => match mode.as_str() {
            "Remove" => new(RuleKind::Extension),
            "Lower" | "Upper" => Rule {
                a: mode.to_lowercase(),
                ..new(RuleKind::ExtensionCase)
            },
            _ => Rule {
                // 旧形式では空欄は「変更しない」だったが、現在は「削除」になるため無効にしておく
                enabled: !extension.trim_start_matches('.').is_empty(),
                a: extension,
                ..new(RuleKind::Extension)
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_old_rules() {
        let preset: Value = serde_json::from_str(
            r#"{"version":1,"plan_options":{"include_extension":true},"rules":[
              {"enabled":false,"rule":{"type":"replace","from":"a","to":"b","case_sensitive":false}},
              {"enabled":true,"rule":{"type":"numbering","start":2,"step":3,"digits":4,"separator":"_","position":"Suffix"}},
              {"enabled":true,"rule":{"type":"case","mode":"Title"}},
              {"enabled":true,"rule":{"type":"width_convert","direction":"ToFull","alnum":true,"symbol":false,"space":false,"katakana":true}},
              {"enabled":true,"rule":{"type":"extension","mode":"Replace","extension":""}},
              {"enabled":true,"rule":{"type":"extension","mode":"Lower","extension":""}},
              {"enabled":true,"rule":{"type":"???"}}
            ]}"#,
        )
        .unwrap();
        let rules = migrate_preset(&preset);
        assert_eq!(rules.len(), 6);
        assert!(!rules[0].enabled && rules[0].ignorecase && rules[0].scope == Scope::All);
        assert_eq!((rules[1].start, rules[1].step, rules[1].digits), (2, 3, 4));
        assert_eq!(rules[1].placement, Placement::Suffix);
        assert_eq!(rules[2].a, "title");
        assert!(rules[3].tofull && rules[3].katakana && !rules[3].symbol);
        assert!(!rules[4].enabled);
        assert_eq!(rules[5].kind, RuleKind::ExtensionCase);
    }
}
