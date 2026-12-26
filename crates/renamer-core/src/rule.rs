//! リネームルール。JSON の項目名と動作は Scriptable 版（iPad）と共通で、設定を相互に取り込める。

use regress::{Match, Regex};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::platform::Platform;
use crate::token::expand_tokens;
use crate::width::{self, WidthTargets};

/// 1 セットに含められるルール数の上限。
pub const MAX_RULES: usize = 50;
const MAX_DIGITS: i64 = 30;

/// 保存用のキーと表示名を持つ列挙型。
macro_rules! keyed_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $key:literal => $label:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
        pub enum $name {
            $(#[serde(rename = $key)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn key(self) -> &'static str {
                match self { $(Self::$variant => $key),+ }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }

            pub fn from_key(key: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.key() == key)
            }

            pub fn index(self) -> usize {
                Self::ALL.iter().position(|v| *v == self).unwrap_or(0)
            }
        }
    };
}

keyed_enum!(RuleKind {
    Replace = "replace" => "文字列置換",
    Regex = "regex" => "正規表現置換",
    Prefix = "prefix" => "先頭に追加",
    Suffix = "suffix" => "末尾に追加",
    Insert = "insert" => "位置指定で挿入",
    Delete = "delete" => "文字数削除",
    Paren = "paren" => "括弧 ( ) と中身を削除",
    Bracket = "bracket" => "括弧 [ ] と中身を削除",
    Trim = "trim" => "先頭・末尾の空白を削除",
    Number = "number" => "連番",
    Digits = "digits" => "数字の桁数を揃える",
    Case = "case" => "大文字・小文字",
    Width = "width" => "全角→半角（NFKC）",
    Extension = "extension" => "拡張子変更",
    // ここから下はデスクトップ版だけの処理（Scriptable 版では読み飛ばされる）
    WidthTypes = "widthtypes" => "全角⇔半角（文字種を指定）",
    ExtensionCase = "extcase" => "拡張子の大文字・小文字",
});

keyed_enum!(
    /// ルールを適用する範囲。
    Scope {
        Stem = "stem" => "拡張子を除く",
        All = "all" => "拡張子を含む",
    }
);

keyed_enum!(DeleteFrom {
    Start = "start" => "先頭から",
    Pos = "pos" => "位置を指定",
    End = "end" => "末尾から",
});

keyed_enum!(Side {
    Both = "both" => "先頭と末尾",
    Start = "start" => "先頭のみ",
    End = "end" => "末尾のみ",
});

keyed_enum!(Placement {
    Prefix = "prefix" => "先頭",
    Suffix = "suffix" => "末尾",
});

keyed_enum!(
    /// 「大文字・小文字」の変換方法。値は `Rule::a` に保存する。
    CaseMode {
        Lower = "lower" => "小文字",
        Upper = "upper" => "大文字",
        Title = "title" => "単語先頭を大文字",
    }
);

/// 1 件のルール。処理の種類を切り替えても入力値が残るよう、全種類の設定を平らに持つ。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    #[serde(rename = "type")]
    pub kind: RuleKind,
    pub enabled: bool,
    pub scope: Scope,
    pub a: String,
    pub b: String,
    pub position: i64,
    pub count: i64,
    pub from: DeleteFrom,
    /// 括弧の削除で全角の括弧も対象にする
    pub fullwidth: bool,
    pub side: Side,
    pub start: i64,
    pub step: i64,
    pub digits: i64,
    pub placement: Placement,
    pub ignorecase: bool,
    // ---- 「全角⇔半角（文字種を指定）」用
    /// true = 半角 → 全角
    pub tofull: bool,
    pub alnum: bool,
    pub symbol: bool,
    pub space: bool,
    pub katakana: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            kind: RuleKind::Replace,
            enabled: true,
            scope: Scope::Stem,
            a: String::new(),
            b: String::new(),
            position: 0,
            count: 1,
            from: DeleteFrom::Pos,
            fullwidth: true,
            side: Side::Both,
            start: 1,
            step: 1,
            digits: 3,
            placement: Placement::Prefix,
            ignorecase: false,
            tofull: false,
            alnum: true,
            symbol: true,
            space: true,
            katakana: false,
        }
    }
}

impl<'de> Deserialize<'de> for Rule {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_json(&value).ok_or_else(|| serde::de::Error::custom("不明なリネームルールです"))
    }
}

impl Rule {
    pub fn new(kind: RuleKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// JSON から読み込む。足りない項目や型の違う項目は既定値で補い、
    /// 種類が不明なものだけ `None` にする。
    pub fn from_json(value: &Value) -> Option<Self> {
        let o = value.as_object()?;
        let kind = RuleKind::from_key(o.get("type")?.as_str()?)?;
        let d = Self::default();
        let key = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("");
        Some(Self {
            kind,
            enabled: bool_of(o, "enabled", d.enabled),
            scope: Scope::from_key(key("scope")).unwrap_or(d.scope),
            a: string_of(o, "a"),
            b: string_of(o, "b"),
            position: int_of(o, "position", d.position),
            count: int_of(o, "count", d.count),
            from: DeleteFrom::from_key(key("from")).unwrap_or(d.from),
            fullwidth: bool_of(o, "fullwidth", d.fullwidth),
            side: Side::from_key(key("side")).unwrap_or(d.side),
            start: int_of(o, "start", d.start),
            step: int_of(o, "step", d.step),
            digits: int_of(o, "digits", d.digits),
            placement: Placement::from_key(key("placement")).unwrap_or(d.placement),
            ignorecase: bool_of(o, "ignorecase", d.ignorecase),
            tofull: bool_of(o, "tofull", d.tofull),
            alnum: bool_of(o, "alnum", d.alnum),
            symbol: bool_of(o, "symbol", d.symbol),
            space: bool_of(o, "space", d.space),
            katakana: bool_of(o, "katakana", d.katakana),
        })
    }

    pub fn case_mode(&self) -> CaseMode {
        CaseMode::from_key(&self.a).unwrap_or(CaseMode::Lower)
    }

    fn width_targets(&self) -> WidthTargets {
        WidthTargets {
            alnum: self.alnum,
            symbol: self.symbol,
            space: self.space,
            katakana: self.katakana,
        }
    }

    /// ルール一覧に表示する 1 行の説明。
    pub fn detail(&self) -> String {
        let q = |s: &str| {
            if s.is_empty() {
                "…".to_string()
            } else {
                format!("「{s}」")
            }
        };
        let full = |s: &str| {
            if self.fullwidth {
                s.to_string()
            } else {
                String::new()
            }
        };
        let text = match self.kind {
            RuleKind::Replace | RuleKind::Regex => format!("{} → {}", q(&self.a), q(&self.b)),
            RuleKind::Prefix | RuleKind::Suffix => q(&self.a),
            RuleKind::Insert => format!("{}文字目に {}", self.position, q(&self.a)),
            RuleKind::Delete => match self.from {
                DeleteFrom::Start => format!("先頭から{}文字", self.count),
                DeleteFrom::End => format!("末尾から{}文字", self.count),
                DeleteFrom::Pos => format!("{}文字目から{}文字", self.position, self.count),
            },
            RuleKind::Paren => format!("(…){}", full("・（…）")),
            RuleKind::Bracket => format!("[…]{}", full("・［…］")),
            RuleKind::Trim => match self.side {
                Side::Both => "先頭と末尾".into(),
                Side::Start => "先頭".into(),
                Side::End => "末尾".into(),
            },
            RuleKind::Number => format!(
                "{}から+{}・{}桁・{}",
                self.start,
                self.step,
                self.digits,
                self.placement.label()
            ),
            RuleKind::Digits => format!("{}桁にゼロ埋め", self.digits),
            RuleKind::Case => self.case_mode().label().into(),
            RuleKind::Width => String::new(),
            RuleKind::Extension => {
                let ext = self.a.trim_start_matches('.');
                return if ext.is_empty() {
                    "拡張子を削除".into()
                } else {
                    format!(".{ext}")
                };
            }
            RuleKind::WidthTypes => {
                let kinds: Vec<&str> = [
                    (self.alnum, "英数字"),
                    (self.symbol, "記号"),
                    (self.space, "スペース"),
                    (self.katakana, "カタカナ"),
                ]
                .into_iter()
                .filter_map(|(on, name)| on.then_some(name))
                .collect();
                let direction = if self.tofull {
                    "半角→全角"
                } else {
                    "全角→半角"
                };
                if kinds.is_empty() {
                    format!("{direction}・対象なし")
                } else {
                    format!("{direction}・{}", kinds.join("・"))
                }
            }
            RuleKind::ExtensionCase => return self.case_mode().label().into(),
        };
        if self.scope == Scope::All {
            format!("{text}（拡張子含む）")
        } else {
            text
        }
    }

    /// 正規表現などを事前に準備する。エラーは 1 行の日本語メッセージ。
    pub fn compile(&self) -> Result<CompiledRule<'_>, String> {
        let flags = if self.ignorecase { "iu" } else { "u" };
        let mut pieces = Vec::new();
        let regex = match self.kind {
            _ if self.a.is_empty() => None,
            RuleKind::Regex => {
                pieces = parse_replacement(&self.b);
                Some(Regex::with_flags(&self.a, flags).map_err(|e| regex_error(&e.to_string()))?)
            }
            RuleKind::Replace if self.ignorecase => Some(
                Regex::with_flags(&regress::escape(&self.a), flags)
                    .map_err(|e| regex_error(&e.to_string()))?,
            ),
            _ => None,
        };
        Ok(CompiledRule {
            rule: self,
            regex,
            pieces,
        })
    }
}

fn bool_of(o: &Map<String, Value>, key: &str, default: bool) -> bool {
    o.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn string_of(o: &Map<String, Value>, key: &str) -> String {
    match o.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => v.to_string(),
        _ => String::new(),
    }
}

fn int_of(o: &Map<String, Value>, key: &str, default: i64) -> i64 {
    match o.get(key) {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

// ---------------------------------------------------------------- 正規表現

/// 置換文字列の構成要素（JavaScript の `String.replace` と同じ書式）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Literal(String),
    /// `$&`
    Whole,
    /// `` $` ``
    Before,
    /// `$'`
    After,
    /// `$1`〜`$99`（1〜2 桁の数字のまま保持）
    Group(String),
    /// `$<name>`
    Named(String),
}

fn parse_replacement(s: &str) -> Vec<Piece> {
    let chars: Vec<char> = s.chars().collect();
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '$' {
            literal.push(c);
            continue;
        }
        let piece = match chars.get(i) {
            Some('$') => {
                i += 1;
                literal.push('$');
                continue;
            }
            Some('&') => {
                i += 1;
                Piece::Whole
            }
            Some('`') => {
                i += 1;
                Piece::Before
            }
            Some('\'') => {
                i += 1;
                Piece::After
            }
            Some(d) if d.is_ascii_digit() => {
                let digits: String = chars[i..]
                    .iter()
                    .take(2)
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                i += digits.len();
                Piece::Group(digits)
            }
            Some('<') => match chars[i..].iter().position(|c| *c == '>') {
                Some(end) => {
                    let name = chars[i + 1..i + end].iter().collect();
                    i += end + 1;
                    Piece::Named(name)
                }
                None => {
                    literal.push('$');
                    continue;
                }
            },
            _ => {
                literal.push('$');
                continue;
            }
        };
        if !literal.is_empty() {
            pieces.push(Piece::Literal(std::mem::take(&mut literal)));
        }
        pieces.push(piece);
    }
    if !literal.is_empty() {
        pieces.push(Piece::Literal(literal));
    }
    pieces
}

/// `pieces` を 1 か所の一致に当てはめる。`literals` は記号を展開済みの固定文字列。
fn substitute(pieces: &[Piece], literals: &[String], text: &str, m: &Match) -> String {
    let groups = m.groups().count() - 1;
    let group = |n: usize| m.group(n).map(|r| &text[r]).unwrap_or("");
    let mut out = String::new();
    for (piece, literal) in pieces.iter().zip(literals) {
        match piece {
            Piece::Literal(_) => out.push_str(literal),
            Piece::Whole => out.push_str(&text[m.range()]),
            Piece::Before => out.push_str(&text[..m.start()]),
            Piece::After => out.push_str(&text[m.end()..]),
            Piece::Group(digits) => {
                let whole: usize = digits.parse().unwrap_or(0);
                let first: usize = digits[..1].parse().unwrap_or(0);
                if (1..=groups).contains(&whole) {
                    out.push_str(group(whole));
                } else if digits.len() == 2 && (1..=groups).contains(&first) {
                    out.push_str(group(first));
                    out.push_str(&digits[1..]);
                } else {
                    // 対応するグループがなければ文字のまま
                    out.push('$');
                    out.push_str(digits);
                }
            }
            Piece::Named(name) => {
                if m.named_groups().next().is_none() {
                    out.push_str(&format!("$<{name}>"));
                } else if let Some(r) = m.named_group(name) {
                    out.push_str(&text[r]);
                }
            }
        }
    }
    out
}

fn regex_error(message: &str) -> String {
    const TABLE: &[(&str, &str)] = &[
        ("Unbalanced parenthesis", "( ) の対応が取れていません"),
        ("Unbalanced bracket", "[ ] の対応が取れていません"),
        ("Invalid character escape", "使えないエスケープ（\\）です"),
        ("Incomplete escape", "末尾の「\\」の後に文字がありません"),
        ("Unterminated escape", "末尾の「\\」の後に文字がありません"),
        ("Invalid character range", "[ ] 内の範囲の順序が逆です"),
        ("Invalid quantifier", "{ } の回数の指定が不正です"),
        ("Invalid braced quantifier", "{ } の回数の指定が不正です"),
        (
            "Quantifier not allowed here",
            "* + ? { } の前に対象の文字がありません",
        ),
        (
            "Invalid atom character",
            "* + ? ] } などの記号の位置が不正です（文字として使うには \\ を付けます）",
        ),
        ("Duplicate capture group name", "グループ名が重複しています"),
        ("Invalid property name", "\\p{ } の名前が不正です"),
        (
            "Invalid named backreference syntax",
            "\\k<名前> の書式が不正です",
        ),
    ];
    let detail = TABLE
        .iter()
        .find(|(en, _)| message.contains(en))
        .map(|(_, ja)| ja.to_string())
        .unwrap_or_else(|| message.replace('\n', " "));
    format!("正規表現の誤り: {detail}")
}

// ---------------------------------------------------------------- 適用

/// `photo.tar.gz` → (`photo.tar`, `.gz`)。`.bashrc` のような先頭ドットのみの名前は拡張子なし。
pub fn split_extension(name: &str) -> (&str, &str) {
    let lead = name.len() - name.trim_start_matches('.').len();
    match name.rfind('.') {
        Some(i) if i > 0 && i >= lead => name.split_at(i),
        _ => (name, ""),
    }
}

/// ルール適用時の項目ごとの情報。
#[derive(Debug, Clone, Copy)]
pub struct ApplyContext<'a> {
    /// 対象項目の通し番号（0 始まり）
    pub index: usize,
    pub is_dir: bool,
    /// 親フォルダ名（`[0]` = 直接の親）。`\f0`〜`\f9` の展開に使う
    pub parents: &'a [String],
}

pub struct CompiledRule<'a> {
    rule: &'a Rule,
    regex: Option<Regex>,
    pieces: Vec<Piece>,
}

impl CompiledRule<'_> {
    /// 名前全体を受け取り、ルールを適用した名前を返す。
    pub fn apply(&self, name: &str, ctx: &ApplyContext<'_>) -> String {
        let r = self.rule;
        let (stem, ext) = if ctx.is_dir {
            (name, "")
        } else {
            split_extension(name)
        };
        match r.kind {
            RuleKind::Extension if ctx.is_dir => return name.to_string(),
            RuleKind::Extension => {
                let new_ext = r.a.trim_start_matches('.');
                return if new_ext.is_empty() {
                    stem.to_string()
                } else {
                    format!("{stem}.{new_ext}")
                };
            }
            RuleKind::ExtensionCase => {
                return format!("{stem}{}", change_case(ext, r.case_mode()));
            }
            _ => {}
        }
        if r.scope == Scope::All {
            self.apply_text(name, ctx)
        } else {
            self.apply_text(stem, ctx) + ext
        }
    }

    fn apply_text(&self, text: &str, ctx: &ApplyContext<'_>) -> String {
        let r = self.rule;
        let expand = |s: &str| expand_tokens(s, ctx.parents);
        match r.kind {
            RuleKind::Replace if r.a.is_empty() => text.to_string(),
            RuleKind::Replace => {
                let to = expand(&r.b);
                match &self.regex {
                    Some(re) => re.replace_all_with(text, |_: &Match| to.clone()),
                    None => text.replace(&r.a, &to),
                }
            }
            RuleKind::Regex => {
                let Some(re) = &self.regex else {
                    return text.to_string();
                };
                // 展開は固定文字列だけに行う（グループの中身は展開しない）
                let literals: Vec<String> = self
                    .pieces
                    .iter()
                    .map(|p| match p {
                        Piece::Literal(s) => expand(s),
                        _ => String::new(),
                    })
                    .collect();
                re.replace_all_with(text, |m: &Match| {
                    substitute(&self.pieces, &literals, text, m)
                })
            }
            RuleKind::Prefix => expand(&r.a) + text,
            RuleKind::Suffix => text.to_string() + &expand(&r.a),
            RuleKind::Insert => {
                let (head, tail) = split_at_char(text, to_len(r.position));
                format!("{head}{}{tail}", expand(&r.a))
            }
            RuleKind::Delete => {
                let count = to_len(r.count);
                let start = match r.from {
                    DeleteFrom::Start => 0,
                    DeleteFrom::Pos => to_len(r.position),
                    DeleteFrom::End => text.chars().count().saturating_sub(count),
                };
                let (head, rest) = split_at_char(text, start);
                format!("{head}{}", split_at_char(rest, count).1)
            }
            RuleKind::Paren | RuleKind::Bracket => {
                let (half, full) = if r.kind == RuleKind::Paren {
                    (('(', ')'), ('（', '）'))
                } else {
                    (('[', ']'), ('［', '］'))
                };
                let text = remove_enclosed(text, half);
                if r.fullwidth {
                    remove_enclosed(&text, full)
                } else {
                    text
                }
            }
            RuleKind::Trim => {
                let space = |c: char| c.is_whitespace() || c == '\u{feff}';
                match r.side {
                    Side::Both => text.trim_matches(space),
                    Side::Start => text.trim_start_matches(space),
                    Side::End => text.trim_end_matches(space),
                }
                .to_string()
            }
            RuleKind::Number => {
                let n = r
                    .start
                    .saturating_add((ctx.index as i64).saturating_mul(r.step));
                let n = pad_zero(&n.to_string(), r.digits.clamp(0, MAX_DIGITS));
                let separator = expand(&r.a);
                match r.placement {
                    Placement::Prefix => format!("{n}{separator}{text}"),
                    Placement::Suffix => format!("{text}{separator}{n}"),
                }
            }
            RuleKind::Digits => pad_numbers(text, r.digits.clamp(1, MAX_DIGITS)),
            RuleKind::Case => change_case(text, r.case_mode()),
            RuleKind::Width => nfkc(text, Platform::current()),
            RuleKind::WidthTypes if r.tofull => width::to_full(text, &r.width_targets()),
            RuleKind::WidthTypes => width::to_half(text, &r.width_targets(), Platform::current()),
            RuleKind::Extension | RuleKind::ExtensionCase => text.to_string(),
        }
    }
}

fn to_len(n: i64) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// 先頭から `n` 文字目で分ける。
fn split_at_char(s: &str, n: usize) -> (&str, &str) {
    let byte = s.char_indices().nth(n).map_or(s.len(), |(i, _)| i);
    s.split_at(byte)
}

/// 括弧と中身を、括弧ごとに最短一致で削除する。
fn remove_enclosed(s: &str, (open, close): (char, char)) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find(open) {
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start + len + close.len_utf8()..];
    }
    out + rest
}

fn pad_zero(s: &str, width: i64) -> String {
    let missing = to_len(width).saturating_sub(s.chars().count());
    "0".repeat(missing) + s
}

/// 文字列中の数字の並びをそれぞれゼロ埋めする。長い数字はそのまま。
fn pad_numbers(s: &str, width: i64) -> String {
    let mut out = String::with_capacity(s.len());
    let mut number = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        if !number.is_empty() {
            out.push_str(&pad_zero(&number, width));
            number.clear();
        }
        out.push(c);
    }
    if !number.is_empty() {
        out.push_str(&pad_zero(&number, width));
    }
    out
}

fn change_case(s: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => s.to_lowercase(),
        CaseMode::Upper => s.to_uppercase(),
        CaseMode::Title => {
            let mut out = String::with_capacity(s.len());
            let mut word_start = true;
            for c in s.to_lowercase().chars() {
                if word_start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                word_start = !c.is_alphanumeric();
            }
            out
        }
    }
}

/// NFKC 正規化。変換するとファイル名に使えなくなる文字（Windows の「：」など）は残す。
fn nfkc(s: &str, platform: Platform) -> String {
    let keep = |c: char| {
        !platform.is_forbidden_char(c)
            && std::iter::once(c)
                .nfkc()
                .any(|n| platform.is_forbidden_char(n))
    };
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    for c in s.chars() {
        if keep(c) {
            out.extend(run.nfkc());
            run.clear();
            out.push(c);
        } else {
            run.push(c);
        }
    }
    out.extend(run.nfkc());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: RuleKind, a: &str, b: &str) -> Rule {
        Rule {
            a: a.into(),
            b: b.into(),
            ..Rule::new(kind)
        }
    }

    fn run_with(rule: &Rule, name: &str, index: usize, parents: &[&str]) -> String {
        let parents: Vec<String> = parents.iter().map(|s| s.to_string()).collect();
        rule.compile().unwrap().apply(
            name,
            &ApplyContext {
                index,
                is_dir: false,
                parents: &parents,
            },
        )
    }

    fn run(rule: &Rule, name: &str) -> String {
        run_with(rule, name, 0, &[])
    }

    fn regex(a: &str, b: &str) -> Rule {
        rule(RuleKind::Regex, a, b)
    }

    #[test]
    fn replace_and_scope() {
        let mut r = rule(RuleKind::Replace, "a", "x");
        assert_eq!(run(&r, "aAa.dat"), "xAx.dat");
        r.scope = Scope::All;
        assert_eq!(run(&r, "aAa.dat"), "xAx.dxt");
        r.ignorecase = true;
        r.b = "$1".into();
        assert_eq!(run(&r, "aA.dat"), "$1$1.d$1t");
        assert_eq!(run(&rule(RuleKind::Replace, "", "x"), "a.txt"), "a.txt");
        // 大文字小文字を無視しても、検索文字列は正規表現として扱わない
        let mut r = rule(RuleKind::Replace, "(1-A)", "");
        r.ignorecase = true;
        assert_eq!(run(&r, "x(1-a).txt"), "x.txt");
    }

    #[test]
    fn regex_replacement_like_javascript() {
        assert_eq!(
            run(&regex(r"(\d+)_(\w+)", "$2_$1"), "01_ab.txt"),
            "ab_01.txt"
        );
        assert_eq!(run(&regex("(a)", "$10"), "a.txt"), "a0.txt");
        assert_eq!(run(&regex("a", "$$$&"), "a.txt"), "$a.txt");
        assert_eq!(run(&regex("a", "$1"), "a.txt"), "$1.txt");
        assert_eq!(run(&regex("b", "[$`|$']"), "abc.txt"), "a[a|c]c.txt");
        assert_eq!(run(&regex("(?<n>b)", "$<n>$<n>"), "abc.txt"), "abbc.txt");
        assert_eq!(run(&regex("^", "x"), "abc.txt"), "xabc.txt");
    }

    #[test]
    fn regex_supports_javascript_syntax() {
        assert_eq!(run(&regex(r"(?<=_)\d+", "N"), "1_23.txt"), "1_N.txt");
        assert_eq!(run(&regex(r"(.)\1", "$1"), "aabb.txt"), "ab.txt");
        // \d は半角数字のみ
        assert_eq!(run(&regex(r"\d", ""), "1１.txt"), "１.txt");
        let mut r = regex("IMG", "");
        r.ignorecase = true;
        assert_eq!(run(&r, "img1.jpg"), "1.jpg");
    }

    #[test]
    fn regex_error_is_single_line_japanese() {
        for pattern in ["ab(", "[a", "*", "a)"] {
            let err = regex(pattern, "").compile().err().expect(pattern);
            assert!(err.starts_with("正規表現の誤り") && !err.contains('\n'));
            assert!(
                err.contains("( )") || err.contains("[ ]") || err.contains('*'),
                "{err}"
            );
        }
    }

    #[test]
    fn parent_folder_tokens() {
        let parents = ["旅行", "2024"];
        let r = rule(RuleKind::Prefix, r"\f1_\f0_", "");
        assert_eq!(run_with(&r, "a.jpg", 0, &parents), "2024_旅行_a.jpg");
        // グループの中身に \f0 が含まれていても展開しない
        let r = regex("(.+)", r"$1-\f0");
        assert_eq!(run_with(&r, r"x\f0.txt", 0, &parents), r"x\f0-旅行.txt");
    }

    #[test]
    fn insert_and_delete_by_char() {
        let mut r = rule(RuleKind::Insert, "X", "");
        r.position = 2;
        assert_eq!(run(&r, "あいう.txt"), "あいXう.txt");
        r.position = 99;
        assert_eq!(run(&r, "あ.txt"), "あX.txt");
        r.position = -1;
        assert_eq!(run(&r, "あ.txt"), "Xあ.txt");

        let mut r = Rule::new(RuleKind::Delete);
        r.position = 1;
        assert_eq!(run(&r, "あいう.txt"), "あう.txt");
        r.count = 2;
        r.from = DeleteFrom::Start;
        assert_eq!(run(&r, "あいう.txt"), "う.txt");
        r.from = DeleteFrom::End;
        assert_eq!(run(&r, "あいう.txt"), "あ.txt");
        r.count = 9;
        assert_eq!(run(&r, "あいう.txt"), ".txt");
    }

    #[test]
    fn brackets_and_trim() {
        let mut r = Rule::new(RuleKind::Paren);
        assert_eq!(run(&r, "a(1)b（2）(x.txt"), "ab(x.txt");
        assert_eq!(run(&r, "((a)b).txt"), "b).txt");
        r.fullwidth = false;
        assert_eq!(run(&r, "a(1)b（2）.txt"), "ab（2）.txt");
        assert_eq!(run(&Rule::new(RuleKind::Bracket), "[x]a［y］.txt"), "a.txt");

        let mut r = Rule::new(RuleKind::Trim);
        assert_eq!(run(&r, " 　a 　.txt"), "a.txt");
        r.side = Side::Start;
        assert_eq!(run(&r, " a .txt"), "a .txt");
    }

    #[test]
    fn numbering_and_digits() {
        let mut r = rule(RuleKind::Number, "-", "");
        r.step = 2;
        assert_eq!(run_with(&r, "a.jpg", 2, &[]), "005-a.jpg");
        r.placement = Placement::Suffix;
        assert_eq!(run_with(&r, "a.jpg", 2, &[]), "a-005.jpg");
        assert_eq!(
            run(&Rule::new(RuleKind::Digits), "a1b22c3333.txt"),
            "a001b022c3333.txt"
        );
    }

    #[test]
    fn case_modes() {
        assert_eq!(run(&rule(RuleKind::Case, "", ""), "AbC.TXT"), "abc.TXT");
        assert_eq!(run(&rule(RuleKind::Case, "upper", ""), "ab.txt"), "AB.txt");
        assert_eq!(
            run(
                &rule(RuleKind::Case, "title", ""),
                "hello WORLD-foo 1st.txt"
            ),
            "Hello World-Foo 1st.txt"
        );
        assert_eq!(
            run(&rule(RuleKind::ExtensionCase, "", ""), "A.JPG"),
            "A.jpg"
        );
    }

    #[test]
    fn width_conversion() {
        assert_eq!(
            run(&Rule::new(RuleKind::Width), "ＡＢ１　ｶﾞ.txt"),
            "AB1 ガ.txt"
        );
        assert_eq!(nfkc("Ａ：Ｂ", Platform::Windows), "A：B");
        assert_eq!(nfkc("Ａ／Ｂ", Platform::Unix), "A／B");
        let mut r = Rule::new(RuleKind::WidthTypes);
        r.tofull = true;
        r.symbol = false;
        r.space = false;
        r.katakana = true;
        assert_eq!(run(&r, "ab ｶﾞ.txt"), "ａｂ ガ.txt");
    }

    #[test]
    fn extension() {
        assert_eq!(
            run(&rule(RuleKind::Extension, ".jpeg", ""), "a.b.jpg"),
            "a.b.jpeg"
        );
        assert_eq!(run(&rule(RuleKind::Extension, "", ""), "a.jpg"), "a");
        assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
        assert_eq!(split_extension("..a.txt"), ("..a", ".txt"));
        assert_eq!(split_extension("a."), ("a", "."));
    }

    #[test]
    fn json_is_compatible_with_scriptable() {
        let r: Rule = serde_json::from_str(
            r#"{"type":"number","a":"_","start":"5","digits":null,"placement":"suffix","open":true}"#,
        )
        .unwrap();
        assert_eq!((r.start, r.digits, r.placement), (5, 3, Placement::Suffix));
        assert!(serde_json::from_str::<Rule>(r#"{"type":"unknown"}"#).is_err());
        for kind in RuleKind::ALL {
            let rule = Rule::new(*kind);
            let json = serde_json::to_string(&rule).unwrap();
            assert!(json.contains(&format!(r#""type":"{}""#, kind.key())));
            assert_eq!(serde_json::from_str::<Rule>(&json).unwrap(), rule);
        }
    }
}
