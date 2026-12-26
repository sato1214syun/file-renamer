//! アプリ全体の状態と操作。描画は `views` モジュールに分割している。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    App, Context, CursorStyle, DragMoveEvent, Entity, ExternalPaths, FocusHandle, KeyBinding,
    KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point,
    ScrollHandle, SharedString, Subscription, Task, UniformListScrollHandle, Window,
    WindowAppearance, actions, div, point, prelude::*, px, rgb,
};
use renamer_core::{
    CandidateStatus, FileEntry, MAX_RULES, RenamePlan, RenamerError, Rule, RuleKind, build_plan,
};
use renamer_fs::{
    DirItem, ImportedSettings, MAX_SET_NAME, Operation, Place, RuleSets, UndoJournal, execute_plan,
    list_dir, list_places, load_added_places, load_rule_sets, save_added_places, save_rule_sets,
    undo,
};

use crate::components::Ui;
use crate::session::{DEFAULT_LEFT_WIDTH, Session};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{COMPACT, NORMAL, ThemeMode};
use crate::views::DraggedRule;

actions!(flex_renamer, [SelectAllFiles, Refresh]);

const CONTEXT: &str = "FlexRenamer";

/// キーバインドを登録する（起動時に 1 回）。
pub fn bind_keys(cx: &mut App) {
    let ctx = Some(CONTEXT);
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.bind_keys([
        KeyBinding::new(select_all, SelectAllFiles, ctx),
        KeyBinding::new("f5", Refresh, ctx),
    ]);
}

const MIN_LEFT_WIDTH: f32 = 280.0;
/// 右カラムに最低限残す幅
const MIN_RIGHT_WIDTH: f32 = 300.0;
const MAX_CONTENT_WIDTH: f32 = 1500.0;
/// これ以下の幅では 1 カラムで表示する
const NARROW_WIDTH: f32 = 820.0;
const PAGE_PADDING: f32 = 8.0;

/// 開閉するメニュー・ドロップダウンの識別子。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popup {
    Settings,
    /// 設定メニューの中のテーマ選択
    Theme,
    Places,
    RuleSets,
    SetMenu,
    /// ルール ID と、ルール内の番号（0 = 処理の種類、1 = その他）
    Rule(u64, usize),
}

impl Popup {
    pub fn id(self) -> usize {
        match self {
            Self::Settings => 0,
            Self::Theme => 1,
            Self::Places => 2,
            Self::RuleSets => 3,
            Self::SetMenu => 4,
            Self::Rule(id, slot) => 10 + id as usize * 2 + slot,
        }
    }
}

/// スクロールできる領域
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollTarget {
    Left,
    Files,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DragKind {
    /// 左右のカラムの境界
    Divider,
    /// スクロールバーのつまみ（ratio = 1px 動かしたときのスクロール量）
    Thumb {
        target: ScrollTarget,
        ratio: f32,
        max: f32,
    },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ActiveDrag {
    pub kind: DragKind,
    start: Point<Pixels>,
    start_value: f32,
}

/// 並べ替え中のルール。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RuleDrag {
    pub from: usize,
    /// この番号のルールの前に挿入する（末尾なら件数と同じ）
    pub insert_at: usize,
}

/// 入力欄で編集するルールの項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputField {
    A,
    B,
    Position,
    Count,
    Start,
    Step,
    Digits,
}

impl InputField {
    fn for_kind(kind: RuleKind) -> &'static [Self] {
        match kind {
            RuleKind::Replace | RuleKind::Regex => &[Self::A, Self::B],
            RuleKind::Prefix | RuleKind::Suffix | RuleKind::Extension => &[Self::A],
            RuleKind::Insert => &[Self::A, Self::Position],
            RuleKind::Delete => &[Self::Position, Self::Count],
            RuleKind::Number => &[Self::Start, Self::Step, Self::Digits, Self::A],
            RuleKind::Digits => &[Self::Digits],
            _ => &[],
        }
    }

    fn get(self, rule: &Rule) -> String {
        match self {
            Self::A => rule.a.clone(),
            Self::B => rule.b.clone(),
            Self::Position => rule.position.to_string(),
            Self::Count => rule.count.to_string(),
            Self::Start => rule.start.to_string(),
            Self::Step => rule.step.to_string(),
            Self::Digits => rule.digits.to_string(),
        }
    }

    /// 入力を反映する。数値として読めなければ何もせず false を返す（空欄は 0）。
    fn set(self, rule: &mut Rule, text: &str) -> bool {
        let number = match text.trim() {
            "" => Ok(0),
            t => t.parse::<i64>(),
        };
        let slot = match self {
            Self::A => {
                rule.a = text.into();
                return true;
            }
            Self::B => {
                rule.b = text.into();
                return true;
            }
            Self::Position => &mut rule.position,
            Self::Count => &mut rule.count,
            Self::Start => &mut rule.start,
            Self::Step => &mut rule.step,
            Self::Digits => &mut rule.digits,
        };
        match number {
            Ok(n) => {
                *slot = n;
                true
            }
            Err(_) => false,
        }
    }
}

pub(crate) struct RuleInput {
    field: InputField,
    pub input: Entity<TextInput>,
    pub invalid: bool,
    _subscription: Subscription,
}

/// ルールとその編集欄。
pub(crate) struct RuleState {
    /// 並べ替えても変わらない番号
    pub id: u64,
    pub rule: Rule,
    pub open: bool,
    inputs: Vec<RuleInput>,
}

impl RuleState {
    pub fn input(&self, field: InputField) -> Option<&RuleInput> {
        self.inputs.iter().find(|i| i.field == field)
    }
}

type OnAccept = Box<dyn FnOnce(&mut RenamerView, String, &mut Context<RenamerView>)>;

/// 確認・入力ダイアログ。
pub(crate) struct Modal {
    pub message: SharedString,
    pub ok: &'static str,
    pub danger: bool,
    pub input: Option<Entity<TextInput>>,
    on_accept: OnAccept,
}

pub(crate) struct Toast {
    pub message: SharedString,
    pub is_error: bool,
    /// エラー以外は時間が経つと消す
    _timer: Option<Task<()>>,
}

pub struct RenamerView {
    // ---- 場所・ファイル一覧
    pub(crate) places: Vec<Place>,
    pub(crate) current: PathBuf,
    pub(crate) items: Vec<DirItem>,
    pub(crate) loading: bool,
    browse_task: Option<Task<()>>,
    /// 選択した項目（選択した順 = 連番の順）
    pub(crate) selected: Vec<PathBuf>,
    selected_set: HashSet<PathBuf>,

    // ---- ルール
    pub(crate) rules: Vec<RuleState>,
    next_rule_id: u64,
    pub(crate) rule_sets: RuleSets,
    /// 読み出しているルールセット（なければ空）
    pub(crate) loaded_set: String,
    /// 最後に保存・読み出したときのルール（未保存の変更の判定用）
    saved_rules: Vec<Rule>,
    pub(crate) rule_drag: Option<RuleDrag>,

    // ---- プレビュー・実行
    pub(crate) plan: RenamePlan,
    /// 表示する `plan.items` の番号
    pub(crate) visible: Vec<usize>,
    /// `plan` が最新の選択・ルールに対応しているか
    plan_ready: bool,
    preview_task: Option<Task<()>>,
    /// プレビューのエラーを通知しているか
    preview_error: bool,
    pub(crate) busy: bool,

    // ---- 表示
    pub(crate) theme_mode: ThemeMode,
    system_is_dark: bool,
    pub(crate) compact: bool,
    pub(crate) hide_same: bool,
    pub(crate) show_hidden: bool,
    left_width: f32,
    pub(crate) hints: [bool; 2],
    popups: Vec<Popup>,
    /// 外側クリックで閉じた直後に、同じボタンのクリックで再び開かないようにする
    popup_closed: Option<(Popup, Instant)>,
    pub(crate) modal: Option<Modal>,
    pub(crate) toast: Option<Toast>,
    pub(crate) drag: Option<ActiveDrag>,
    root_focus: FocusHandle,
    pub(crate) modal_focus: FocusHandle,
    next_focus: Option<FocusHandle>,

    // ---- スクロール
    left_scroll: ScrollHandle,
    pub(crate) file_scroll: UniformListScrollHandle,
    pub(crate) preview_scroll: UniformListScrollHandle,

    /// 描画に使ったスクロール範囲（変わったらスクロールバーを描き直す）
    drawn_scroll: [(Pixels, Pixels); 3],

    last_session: Session,
    _appearance_subscription: Subscription,
}

impl RenamerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = Session::load();
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        let root_focus = cx.focus_handle();
        let left_width = if session.left_width.is_finite() {
            session.left_width
        } else {
            DEFAULT_LEFT_WIDTH
        };

        let mut this = Self {
            places: Vec::new(),
            current: session.last_folder.clone().unwrap_or_default(),
            items: Vec::new(),
            loading: true,
            browse_task: None,
            selected: Vec::new(),
            selected_set: HashSet::new(),
            rules: Vec::new(),
            next_rule_id: 0,
            rule_sets: load_rule_sets(),
            loaded_set: String::new(),
            saved_rules: Vec::new(),
            rule_drag: None,
            plan: RenamePlan::default(),
            visible: Vec::new(),
            plan_ready: false,
            preview_task: None,
            preview_error: false,
            busy: false,
            theme_mode: session.theme,
            system_is_dark: false,
            compact: session.compact,
            hide_same: session.hide_same,
            show_hidden: session.show_hidden,
            left_width,
            hints: [false; 2],
            popups: Vec::new(),
            popup_closed: None,
            modal: None,
            toast: None,
            drag: None,
            next_focus: Some(root_focus.clone()),
            root_focus,
            modal_focus: cx.focus_handle(),
            left_scroll: ScrollHandle::new(),
            file_scroll: UniformListScrollHandle::new(),
            preview_scroll: UniformListScrollHandle::new(),
            drawn_scroll: Default::default(),
            last_session: session.clone(),
            _appearance_subscription: appearance,
        };
        for (i, rule) in session.rules.into_iter().enumerate() {
            let open = session.open.get(i).copied().unwrap_or(false);
            this.push_rule(rule, open, cx);
        }
        if this.rules.is_empty() {
            this.push_rule(Rule::default(), true, cx);
        }
        match this.rule_sets.get(&session.loaded_set) {
            Some(rules) => {
                this.saved_rules = rules.clone();
                this.loaded_set = session.loaded_set;
            }
            None => this.saved_rules = this.current_rules(),
        }
        this.load_places(None, None, cx);
        this
    }

    pub(crate) fn ui(&self) -> Ui {
        Ui {
            t: self.theme_mode.theme(self.system_is_dark),
            m: if self.compact { &COMPACT } else { &NORMAL },
        }
    }

    /// 現在の状態を session.json に保存する（内容が変わったときだけ書き込む）。
    pub(crate) fn persist(&mut self, cx: &mut Context<Self>) {
        let session = Session {
            rules: self.current_rules(),
            open: self.rules.iter().map(|r| r.open).collect(),
            loaded_set: self.loaded_set.clone(),
            theme: self.theme_mode,
            compact: self.compact,
            hide_same: self.hide_same,
            show_hidden: self.show_hidden,
            last_folder: (!self.current.as_os_str().is_empty()).then(|| self.current.clone()),
            left_width: self.left_width,
        };
        if session != self.last_session {
            match session.save() {
                Ok(()) => self.last_session = session,
                Err(err) => tracing::warn!("セッションを保存できません: {err}"),
            }
        }
        cx.notify();
    }

    // ---------------------------------------------------------------- 場所・ファイル一覧

    /// 場所の一覧を読み直し、`target`（なければ現在のフォルダ）を開く。
    /// 開けなければ、現在のフォルダ、最初の場所の順に試す。
    fn load_places(
        &mut self,
        target: Option<PathBuf>,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let show_hidden = self.show_hidden;
        let mut candidates: Vec<PathBuf> = target.into_iter().collect();
        candidates.push(self.current.clone());
        self.browse_task = Some(cx.spawn(async move |this, cx| {
            let (places, opened) = cx
                .background_spawn(async move {
                    let places = list_places(&load_added_places());
                    candidates.extend(places.first().map(|p| p.path.clone()));
                    let opened = candidates
                        .into_iter()
                        .filter(|p| p.is_absolute())
                        .find_map(|p| list_dir(&p, show_hidden).ok().map(|items| (p, items)));
                    (places, opened)
                })
                .await;
            this.update(cx, |this, cx| {
                this.places = places;
                match opened {
                    Some((path, items)) => {
                        this.show_folder(path, items, cx);
                        if let Some(message) = message {
                            this.notify(message, cx);
                        }
                    }
                    None => {
                        this.loading = false;
                        this.fail("開けるフォルダがありません", cx);
                    }
                }
                this.schedule_preview(cx);
            })
            .ok();
        }));
    }

    pub(crate) fn browse(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let show_hidden = self.show_hidden;
        self.browse_task = Some(cx.spawn(async move |this, cx| {
            let (path, result) = cx
                .background_spawn(async move {
                    let result = list_dir(&path, show_hidden);
                    (path, result)
                })
                .await;
            this.update(cx, |this, cx| match result {
                Ok(items) => this.show_folder(path, items, cx),
                Err(err) => this.fail(err.to_string(), cx),
            })
            .ok();
        }));
    }

    fn show_folder(&mut self, path: PathBuf, items: Vec<DirItem>, cx: &mut Context<Self>) {
        if self.current != path {
            self.file_scroll = UniformListScrollHandle::new();
        }
        self.current = path;
        self.items = items;
        self.loading = false;
        self.persist(cx);
    }

    /// 現在のフォルダを含む場所のうち、最も深いもの。
    pub(crate) fn current_place(&self) -> Option<&Place> {
        self.places
            .iter()
            .filter(|p| self.current.starts_with(&p.path))
            .max_by_key(|p| p.path.components().count())
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load_places(None, Some("更新しました".into()), cx);
    }

    /// フォルダを選んで場所の一覧に追加し、開く。
    pub(crate) fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| this.add_place(path, cx)).ok();
        })
        .detach();
    }

    fn add_place(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let known = self.places.iter().find(|p| p.path == path);
        let name = match known {
            Some(place) => place.name.clone(),
            None => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let mut added = load_added_places();
                added.push(Place {
                    name: name.clone(),
                    path: path.clone(),
                });
                if let Err(err) = save_added_places(&added) {
                    self.fail(err.to_string(), cx);
                    return;
                }
                name
            }
        };
        self.load_places(Some(path), Some(format!("「{name}」を追加しました")), cx);
    }

    /// ドロップされた項目を選択に追加する。フォルダ 1 つだけなら、選択せずに開く。
    fn drop_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.busy || self.modal.is_some() {
            return;
        }
        if let [path] = paths
            && path.is_dir()
        {
            self.browse(path.clone(), cx);
            return;
        }
        for path in paths {
            if path.file_name().is_some() {
                self.select_path(path);
            }
        }
        if let Some(parent) = paths.first().and_then(|p| p.parent()) {
            self.browse(parent.to_path_buf(), cx);
        }
        self.schedule_preview(cx);
    }

    // ---------------------------------------------------------------- 選択

    pub(crate) fn is_selected(&self, path: &Path) -> bool {
        self.selected_set.contains(path)
    }

    fn select_path(&mut self, path: &Path) {
        if self.selected_set.insert(path.to_path_buf()) {
            self.selected.push(path.to_path_buf());
        }
    }

    pub(crate) fn toggle(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.selected_set.remove(path) {
            self.selected.retain(|p| p != path);
        } else {
            self.select_path(path);
        }
        self.schedule_preview(cx);
    }

    /// 表示中の項目をすべて選択／解除する。
    pub(crate) fn select_all(&mut self, on: bool, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.items.iter().map(|x| x.path.clone()).collect();
        if on {
            for path in &paths {
                self.select_path(path);
            }
        } else {
            for path in &paths {
                self.selected_set.remove(path);
            }
            self.selected.retain(|p| self.selected_set.contains(p));
        }
        self.schedule_preview(cx);
    }

    fn clear_selection(&mut self) {
        self.selected.clear();
        self.selected_set.clear();
    }

    pub(crate) fn confirm_clear_selection(&mut self, cx: &mut Context<Self>) {
        let n = self.selected.len();
        if n == 0 {
            return;
        }
        self.ask(
            format!("選択中の{n}件（他のフォルダを含む）をすべて解除しますか？"),
            "解除",
            cx,
            move |this, _, cx| {
                this.clear_selection();
                this.start_preview(Duration::ZERO, false, cx);
                this.notify(format!("{n}件の選択を解除しました"), cx);
            },
        );
    }

    // ---------------------------------------------------------------- ルール

    pub(crate) fn current_rules(&self) -> Vec<Rule> {
        self.rules.iter().map(|r| r.rule.clone()).collect()
    }

    fn push_rule(&mut self, rule: Rule, open: bool, cx: &mut Context<Self>) {
        let id = self.next_rule_id;
        self.next_rule_id += 1;
        let inputs = Self::build_inputs(id, &rule, cx);
        self.rules.push(RuleState {
            id,
            rule,
            open,
            inputs,
        });
    }

    fn build_inputs(id: u64, rule: &Rule, cx: &mut Context<Self>) -> Vec<RuleInput> {
        InputField::for_kind(rule.kind)
            .iter()
            .map(|&field| {
                let input = cx.new(|cx| TextInput::new(cx, field.get(rule), ""));
                let subscription = cx.subscribe(
                    &input,
                    move |this: &mut Self, input, _: &TextInputEvent, cx| {
                        let text = input.read(cx).text().to_string();
                        this.on_input_changed(id, field, &text, cx);
                    },
                );
                RuleInput {
                    field,
                    input,
                    invalid: false,
                    _subscription: subscription,
                }
            })
            .collect()
    }

    fn on_input_changed(&mut self, id: u64, field: InputField, text: &str, cx: &mut Context<Self>) {
        let Some(state) = self.rules.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let ok = field.set(&mut state.rule, text);
        if let Some(input) = state.inputs.iter_mut().find(|i| i.field == field) {
            input.invalid = !ok;
        }
        self.rules_changed(cx);
    }

    fn rules_changed(&mut self, cx: &mut Context<Self>) {
        self.persist(cx);
        self.schedule_preview(cx);
    }

    pub(crate) fn edit_rule(
        &mut self,
        id: u64,
        edit: impl FnOnce(&mut Rule),
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self.rules.iter_mut().find(|r| r.id == id) {
            edit(&mut state.rule);
            self.rules_changed(cx);
        }
    }

    pub(crate) fn set_rule_kind(&mut self, id: u64, kind: RuleKind, cx: &mut Context<Self>) {
        if let Some(state) = self.rules.iter_mut().find(|r| r.id == id) {
            state.rule.kind = kind;
            state.inputs = Self::build_inputs(id, &state.rule, cx);
            self.rules_changed(cx);
        }
    }

    pub(crate) fn add_rule(&mut self, cx: &mut Context<Self>) {
        if self.rules.len() >= MAX_RULES {
            self.fail(format!("ルールは最大{MAX_RULES}件です"), cx);
            return;
        }
        for rule in &mut self.rules {
            rule.open = false;
        }
        self.push_rule(Rule::default(), true, cx);
        self.rules_changed(cx);
    }

    pub(crate) fn remove_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rules.len() {
            self.rules.remove(index);
            self.rules_changed(cx);
        }
    }

    pub(crate) fn toggle_open(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.rules.get_mut(index) {
            state.open = !state.open;
            self.persist(cx);
        }
    }

    pub(crate) fn move_rule(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from < self.rules.len() && to < self.rules.len() && from != to {
            let rule = self.rules.remove(from);
            self.rules.insert(to, rule);
            self.rules_changed(cx);
        }
    }

    pub(crate) fn set_rule_drag(&mut self, from: usize, insert_at: usize, cx: &mut Context<Self>) {
        let drag = Some(RuleDrag { from, insert_at });
        if self.rule_drag != drag {
            self.rule_drag = drag;
            cx.notify();
        }
    }

    fn drop_rule(&mut self, _: &DraggedRule, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(RuleDrag { from, insert_at }) = self.rule_drag.take() {
            let to = if insert_at > from {
                insert_at - 1
            } else {
                insert_at
            };
            self.move_rule(from, to, cx);
        }
        cx.notify();
    }

    // ---------------------------------------------------------------- ルールセット

    /// 編集中のルールを置き換える。
    fn apply_rules(&mut self, rules: Vec<Rule>, cx: &mut Context<Self>) {
        self.rules.clear();
        for rule in rules {
            self.push_rule(rule, false, cx);
        }
        if self.rules.is_empty() {
            self.push_rule(Rule::default(), true, cx);
        }
        self.rules_changed(cx);
    }

    pub(crate) fn choose_rule_set(&mut self, name: String, cx: &mut Context<Self>) {
        if self.current_rules() == self.saved_rules {
            self.load_rule_set(name, cx);
            return;
        }
        self.ask(
            format!("編集中のルールは保存されていません。\n「{name}」を読み出して置き換えますか？"),
            "読み出す",
            cx,
            move |this, _, cx| this.load_rule_set(name, cx),
        );
    }

    fn load_rule_set(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(rules) = self.rule_sets.get(&name).cloned() else {
            return;
        };
        self.notify(format!("「{name}」を読み出しました"), cx);
        self.loaded_set = name;
        self.apply_rules(rules, cx);
        self.saved_rules = self.current_rules();
    }

    /// `rule_sets` を変更してファイルに保存する。失敗したら変更を取り消す。
    fn update_rule_sets(
        &mut self,
        change: impl FnOnce(&mut RuleSets),
        cx: &mut Context<Self>,
    ) -> bool {
        let mut sets = self.rule_sets.clone();
        change(&mut sets);
        match save_rule_sets(&sets) {
            Ok(()) => {
                self.rule_sets = sets;
                true
            }
            Err(err) => {
                self.fail(format!("保存できませんでした: {err}"), cx);
                false
            }
        }
    }

    pub(crate) fn save_rule_set(&mut self, name: String, cx: &mut Context<Self>) {
        let rules = self.current_rules();
        let saved = rules.clone();
        let key = name.clone();
        if self.update_rule_sets(|sets| drop(sets.insert(key, rules)), cx) {
            self.saved_rules = saved;
            self.notify(format!("「{name}」を保存しました"), cx);
            self.loaded_set = name;
            self.persist(cx);
        }
    }

    pub(crate) fn save_rule_set_as(&mut self, cx: &mut Context<Self>) {
        self.ask("ルールセット名", "保存", cx, |this, name, cx| {
            let name = name.trim().to_string();
            if name.is_empty() || name.chars().count() > MAX_SET_NAME {
                this.fail(format!("名前は1〜{MAX_SET_NAME}文字で入力してください"), cx);
            } else if name != this.loaded_set && this.rule_sets.contains_key(&name) {
                this.ask(
                    format!("「{name}」は既にあります。上書きしますか？"),
                    "上書き",
                    cx,
                    move |this, _, cx| this.save_rule_set(name, cx),
                );
            } else {
                this.save_rule_set(name, cx);
            }
        });
        let name = self.loaded_set.clone();
        let input = cx.new(|cx| TextInput::new(cx, name, ""));
        self.next_focus = Some(input.read(cx).focus_handle.clone());
        if let Some(modal) = &mut self.modal {
            modal.input = Some(input);
        }
    }

    pub(crate) fn delete_rule_set(&mut self, cx: &mut Context<Self>) {
        let name = self.loaded_set.clone();
        self.ask(
            format!("「{name}」を削除しますか？"),
            "削除",
            cx,
            move |this, _, cx| {
                if this.update_rule_sets(|sets| drop(sets.remove(&name)), cx) {
                    this.loaded_set.clear();
                    this.persist(cx);
                    this.notify("削除しました", cx);
                }
            },
        );
        if let Some(modal) = &mut self.modal {
            modal.danger = true;
        }
    }

    // ---------------------------------------------------------------- 設定の書き出し・取り込み

    pub(crate) fn export_settings(&mut self, cx: &mut Context<Self>) {
        let dir = self.current.clone();
        let receiver = cx.prompt_for_new_path(&dir, Some("flex-renamer-settings.json"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let rules = this.current_rules();
                match renamer_fs::export_settings(&path, &this.rule_sets, &rules) {
                    Ok(()) => this.notify(
                        format!(
                            "{}件のルールセットをエクスポートしました",
                            this.rule_sets.len()
                        ),
                        cx,
                    ),
                    Err(err) => this.fail(err.to_string(), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn import_settings(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| match renamer_fs::import_settings(&path) {
                Ok(settings) => this.confirm_import(settings, cx),
                Err(err) => this.fail(err.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn confirm_import(&mut self, settings: ImportedSettings, cx: &mut Context<Self>) {
        let ImportedSettings { sets, current } = settings;
        let count = sets.len();
        let same = sets
            .keys()
            .filter(|k| self.rule_sets.contains_key(*k))
            .count();
        self.ask(
            format!(
                "{count}件のルールセットを取り込みます（同名{same}件は上書き）。よろしいですか？"
            ),
            "取り込む",
            cx,
            move |this, _, cx| {
                if !this.update_rule_sets(|all| all.extend(sets), cx) {
                    return;
                }
                this.notify(format!("{count}件をインポートしました"), cx);
                if current.is_empty() {
                    return;
                }
                this.ask(
                    "エクスポート時の編集中ルールも適用しますか？",
                    "適用",
                    cx,
                    move |this, _, cx| {
                        this.loaded_set.clear();
                        this.apply_rules(current, cx);
                    },
                );
            },
        );
    }

    // ---------------------------------------------------------------- プレビュー

    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        self.start_preview(Duration::from_millis(150), false, cx);
    }

    /// プレビューを作り直す。前の計算は破棄する。
    /// 時間のかかる正規表現でも画面が止まらないよう、別スレッドで計算する。
    fn start_preview(&mut self, delay: Duration, then_confirm: bool, cx: &mut Context<Self>) {
        self.plan_ready = false;
        let paths = self.selected.clone();
        let rules = self.current_rules();
        self.preview_task = Some(cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let plan = cx
                .background_spawn(async move { make_plan(paths, &rules) })
                .await;
            this.update(cx, |this, cx| {
                this.apply_plan(plan, cx);
                if then_confirm {
                    this.confirm_run(cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn apply_plan(&mut self, plan: RenamePlan, cx: &mut Context<Self>) {
        self.plan = plan;
        self.plan_ready = true;
        self.update_visible();
        match self.plan.first_error() {
            Some(message) => {
                self.fail(message, cx);
                self.preview_error = true;
            }
            None if self.preview_error => self.close_toast(cx),
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn update_visible(&mut self) {
        self.visible = (0..self.plan.len())
            .filter(|i| !self.hide_same || self.plan.items[*i].status != CandidateStatus::Unchanged)
            .collect();
    }

    // ---------------------------------------------------------------- 実行・Undo

    pub(crate) fn can_run(&self) -> bool {
        !self.busy && self.plan_ready && self.plan.can_execute()
    }

    /// 最新の状態でプレビューを作り直してから確認する。
    pub(crate) fn run(&mut self, cx: &mut Context<Self>) {
        if self.can_run() {
            self.start_preview(Duration::ZERO, true, cx);
        }
    }

    fn confirm_run(&mut self, cx: &mut Context<Self>) {
        if !self.can_run() {
            return;
        }
        let n = self.plan.summary().ready;
        self.ask(
            format!("{n}件の名前を変更しますか？"),
            "変更する",
            cx,
            |this, _, cx| this.execute(cx),
        );
    }

    fn execute(&mut self, cx: &mut Context<Self>) {
        let paths = self.selected.clone();
        let rules = self.current_rules();
        self.run_operations("件を変更しました", cx, move || {
            let journal = execute_plan(&make_plan(paths, &rules))?;
            let warning = journal
                .save_default()
                .err()
                .map(|e| format!("Undo 情報の保存に失敗: {e}"));
            Ok((journal.operations, warning))
        });
    }

    pub(crate) fn confirm_undo(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.ask(
            "直前のリネームを元に戻しますか？",
            "元に戻す",
            cx,
            |this, _, cx| {
                this.run_operations("件を元に戻しました", cx, || {
                    let journal = UndoJournal::load_default()
                        .filter(|j| !j.is_empty())
                        .ok_or_else(|| RenamerError::Other("取り消せる履歴がありません".into()))?;
                    let done = undo(&journal)?;
                    UndoJournal::clear_default();
                    Ok((done.operations, None))
                });
            },
        );
    }

    /// リネーム・Undo を別スレッドで実行し、結果を画面に反映する。
    /// `work` は行った操作と、成功したが伝えるべき問題を返す。
    fn run_operations(
        &mut self,
        done_message: &'static str,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> renamer_core::Result<(Vec<Operation>, Option<String>)> + Send + 'static,
    ) {
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { work() }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((ops, warning)) => {
                        this.clear_selection();
                        this.follow_renames(&ops);
                        let message = format!("{}{done_message}", ops.len());
                        match warning {
                            Some(warning) => {
                                this.load_places(None, None, cx);
                                this.fail(format!("{message}（{warning}）"), cx);
                            }
                            None => this.load_places(None, Some(message), cx),
                        }
                    }
                    Err(err) => {
                        this.fail(err.to_string(), cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// 開いているフォルダや追加した場所の名前が変わっていれば、新しいパスに追従する。
    fn follow_renames(&mut self, ops: &[Operation]) {
        self.current = remap_path(&self.current, ops);
        let added = load_added_places();
        let moved: Vec<Place> = added
            .iter()
            .map(|p| Place {
                name: p.name.clone(),
                path: remap_path(&p.path, ops),
            })
            .collect();
        if moved != added
            && let Err(err) = save_added_places(&moved)
        {
            tracing::warn!("追加した場所を更新できません: {err}");
        }
    }

    // ---------------------------------------------------------------- 通知・ダイアログ・メニュー

    pub(crate) fn notify(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            this.update(cx, |this, cx| this.close_toast(cx)).ok();
        });
        self.preview_error = false;
        self.toast = Some(Toast {
            message: message.into(),
            is_error: false,
            _timer: Some(timer),
        });
        cx.notify();
    }

    fn fail(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.preview_error = false;
        self.toast = Some(Toast {
            message: message.into(),
            is_error: true,
            _timer: None,
        });
        cx.notify();
    }

    pub(crate) fn close_toast(&mut self, cx: &mut Context<Self>) {
        self.preview_error = false;
        self.toast = None;
        cx.notify();
    }

    fn ask(
        &mut self,
        message: impl Into<SharedString>,
        ok: &'static str,
        cx: &mut Context<Self>,
        on_accept: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) {
        self.popups.clear();
        self.modal = Some(Modal {
            message: message.into(),
            ok,
            danger: false,
            input: None,
            on_accept: Box::new(on_accept),
        });
        self.next_focus = Some(self.modal_focus.clone());
        cx.notify();
    }

    pub(crate) fn accept_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = self.modal.take() {
            let text = modal
                .input
                .map(|i| i.read(cx).text().to_string())
                .unwrap_or_default();
            self.next_focus = Some(self.root_focus.clone());
            (modal.on_accept)(self, text, cx);
            cx.notify();
        }
    }

    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        self.next_focus = Some(self.root_focus.clone());
        cx.notify();
    }

    pub(crate) fn is_open(&self, popup: Popup) -> bool {
        self.popups.contains(&popup)
    }

    pub(crate) fn toggle_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        // 開いているメニューの外（＝このボタン）を押して閉じた直後なら、閉じたままにする
        let just_closed = self
            .popup_closed
            .take()
            .is_some_and(|(p, at)| p == popup && at.elapsed() < Duration::from_millis(400));
        if self.is_open(popup) {
            self.close_popup(popup, cx);
            self.popup_closed = None;
        } else if !just_closed {
            // 同時に開くのは、設定メニューとその中のテーマ選択だけ
            if popup != Popup::Theme {
                self.popups.clear();
            }
            self.popups.push(popup);
        }
        cx.notify();
    }

    /// メニューの外側が押されたとき、または項目が選ばれたとき。
    pub(crate) fn close_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        if !self.is_open(popup) {
            return;
        }
        // 設定メニューを閉じるときは、中のテーマ選択も閉じる
        self.popups
            .retain(|p| *p != popup && !(popup == Popup::Settings && *p == Popup::Theme));
        self.popup_closed = Some((popup, Instant::now()));
        cx.notify();
    }

    pub(crate) fn close_popups(&mut self, cx: &mut Context<Self>) {
        self.popups.clear();
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.modal.is_some() => self.close_modal(cx),
            "escape" => self.close_popups(cx),
            "enter" if self.modal.is_some() => self.accept_modal(cx),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- 境界・つまみのドラッグ

    pub(crate) fn scroll_handle(&self, target: ScrollTarget) -> ScrollHandle {
        match target {
            ScrollTarget::Left => self.left_scroll.clone(),
            ScrollTarget::Files => self.file_scroll.0.borrow().base_handle.clone(),
            ScrollTarget::Preview => self.preview_scroll.0.borrow().base_handle.clone(),
        }
    }

    fn scroll_metrics(&self) -> [(Pixels, Pixels); 3] {
        [
            ScrollTarget::Left,
            ScrollTarget::Files,
            ScrollTarget::Preview,
        ]
        .map(|target| {
            let handle = self.scroll_handle(target);
            (handle.bounds().size.height, handle.max_offset().height)
        })
    }

    pub(crate) fn begin_drag(
        &mut self,
        kind: DragKind,
        start: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let start_value = match kind {
            DragKind::Divider => self.left_width,
            DragKind::Thumb { target, .. } => -f32::from(self.scroll_handle(target).offset().y),
        };
        self.drag = Some(ActiveDrag {
            kind,
            start,
            start_value,
        });
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag else {
            return;
        };
        // ウィンドウ外でボタンを離した場合
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        match drag.kind {
            DragKind::Divider => {
                let dx = f32::from(event.position.x - drag.start.x);
                self.left_width = clamp_left_width(drag.start_value + dx, content_width(window));
            }
            DragKind::Thumb { target, ratio, max } => {
                let dy = f32::from(event.position.y - drag.start.y);
                let pos = (drag.start_value + dy * ratio).clamp(0.0, max);
                let handle = self.scroll_handle(target);
                handle.set_offset(point(handle.offset().x, px(-pos)));
            }
        }
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.persist(cx);
        }
    }

    /// 並べ替え中に上下の端へ近づいたら、左カラムをスクロールする。
    fn scroll_while_dragging(
        &mut self,
        event: &DragMoveEvent<DraggedRule>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let y = event.event.position.y;
        let step = if y < px(80.0) {
            px(14.0)
        } else if y > window.viewport_size().height - px(90.0) {
            px(-14.0)
        } else {
            return;
        };
        let offset = self.left_scroll.offset();
        let max = self.left_scroll.max_offset().height;
        self.left_scroll
            .set_offset(point(offset.x, (offset.y + step).clamp(-max, px(0.0))));
        cx.notify();
    }
}

/// 選択された項目の現在の種類を調べ、リネーム計画を作る。
fn make_plan(paths: Vec<PathBuf>, rules: &[Rule]) -> RenamePlan {
    let entries: Vec<FileEntry> = paths
        .into_iter()
        .map(|path| FileEntry {
            is_dir: path.is_dir(),
            path,
        })
        .collect();
    build_plan(&entries, rules, |p| p.symlink_metadata().is_ok())
}

/// パス自体、またはその親フォルダがリネームされていれば新しいパスを返す。
fn remap_path(path: &Path, ops: &[Operation]) -> PathBuf {
    let mut path = path.to_path_buf();
    for op in ops {
        if path == op.from {
            path = op.to.clone();
        } else if let Ok(rest) = path.strip_prefix(&op.from) {
            path = op.to.join(rest);
        }
    }
    path
}

fn content_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width).min(MAX_CONTENT_WIDTH) - PAGE_PADDING * 2.0
}

fn clamp_left_width(width: f32, content: f32) -> f32 {
    width.clamp(
        MIN_LEFT_WIDTH,
        (content - MIN_RIGHT_WIDTH).max(MIN_LEFT_WIDTH),
    )
}

impl Render for RenamerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.system_is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        if let Some(focus) = self.next_focus.take() {
            window.focus(&focus);
        } else if window.focused(cx).is_none() {
            // 入力欄が消えてもショートカットキーが効くようにする
            window.focus(&self.root_focus);
        }
        // スクロールバーは前回の配置をもとに描くため、配置が変わったらもう一度描く
        self.drawn_scroll = self.scroll_metrics();
        cx.on_next_frame(window, |this, _, cx| {
            if this.scroll_metrics() != this.drawn_scroll {
                cx.notify();
            }
        });
        let ui = self.ui();
        let content = content_width(window);
        let narrow = f32::from(window.viewport_size().width) <= NARROW_WIDTH;
        let scrollbar = crate::views::SCROLLBAR;

        let column_width = if narrow {
            content
        } else {
            clamp_left_width(self.left_width, content)
        };
        let files = self.render_files_card(column_width - scrollbar, window, cx);
        let rules = self.render_rules_card(window, cx);
        let preview = self.render_preview_card(cx);
        let cards = div()
            .flex()
            .flex_col()
            .gap(px(ui.m.card_gap))
            .pr(px(scrollbar))
            .child(files)
            .child(rules);
        let main = div().flex().flex_1().min_h(px(0.0)).w_full();
        let main = if narrow {
            let height = window.viewport_size().height * 0.5;
            let cards = cards.child(preview.flex_none().h(height));
            main.child(self.scroll_area(ScrollTarget::Left, cards, cx).size_full())
        } else {
            main.child(
                self.scroll_area(ScrollTarget::Left, cards, cx)
                    .flex_none()
                    .w(px(column_width))
                    .h_full(),
            )
            .child(self.divider(cx))
            .child(preview.flex_1().h_full())
        };

        div()
            .id("root")
            .key_context(CONTEXT)
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &SelectAllFiles, _, cx| {
                if this.modal.is_none() {
                    this.select_all(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| {
                if this.modal.is_none() {
                    this.refresh(cx);
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.drop_paths(paths.paths(), cx);
            }))
            .on_drop(cx.listener(Self::drop_rule))
            .on_drag_move(cx.listener(Self::scroll_while_dragging))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_drag(cx)),
            )
            .when(
                self.drag.is_some_and(|d| d.kind == DragKind::Divider),
                |d| d.cursor(CursorStyle::ResizeColumn),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(ui.t.bg))
            .text_color(rgb(ui.t.ink))
            .text_size(px(ui.m.font))
            .line_height(px(20.0))
            .child(self.render_header(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(MAX_CONTENT_WIDTH))
                            .h_full()
                            .flex()
                            .flex_col()
                            .gap(px(ui.m.card_gap))
                            .p(px(PAGE_PADDING))
                            .child(main)
                            .child(self.render_actions(cx)),
                    ),
            )
            .children(self.render_toast(cx))
            .children(self.render_modal(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_fields_update_rules() {
        let mut rule = Rule::default();
        assert!(InputField::Count.set(&mut rule, " 12 "));
        assert!(!InputField::Count.set(&mut rule, "x"));
        assert_eq!(rule.count, 12);
        assert!(InputField::Count.set(&mut rule, ""));
        assert_eq!(rule.count, 0);
        assert!(InputField::Step.set(&mut rule, "-1"));
        assert_eq!(InputField::Step.get(&rule), "-1");
    }

    #[test]
    fn paths_follow_renames() {
        let op = |from: &str, to: &str| Operation {
            from: from.into(),
            to: to.into(),
        };
        let ops = [op("/a/b/c", "/a/b/x"), op("/a/b", "/a/y")];
        assert_eq!(
            remap_path(Path::new("/a/b/c/d"), &ops),
            Path::new("/a/y/x/d")
        );
        assert_eq!(remap_path(Path::new("/a/bb"), &ops), Path::new("/a/bb"));
    }
}
