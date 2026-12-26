//! ② リネームルール。

use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Corner, Div, DragMoveEvent, Entity, FontWeight, Pixels, Point,
    SharedString, Window, div, prelude::*, px, rgb,
};
use renamer_core::{CaseMode, DeleteFrom, Placement, Rule, RuleKind, Scope, Side};

use crate::app::{InputField, Popup, RenamerView, RuleState};
use crate::components::{ButtonStyle, Ui};
use crate::text_input::TextInput;

const RULE_GAP: f32 = 10.0;

/// ドラッグ中のルール（ポインタに付いて動く札を兼ねる）。
#[derive(Clone)]
pub(crate) struct DraggedRule {
    pub index: usize,
    label: SharedString,
    position: Point<Pixels>,
    ui: Ui,
}

impl Render for DraggedRule {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.ui.t;
        // つかんだ位置の右隣に表示する
        div()
            .pl(self.position.x + px(28.0))
            .pt((self.position.y - px(18.0)).max(px(0.0)))
            .child(
                div()
                    .max_w(px(260.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(rgb(t.drop))
                    .bg(rgb(t.card))
                    .text_color(rgb(t.ink))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .shadow_lg()
                    .truncate()
                    .child(self.label.clone()),
            )
    }
}

impl RenamerView {
    pub(crate) fn render_rules_card(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = self.ui();
        let rules: Vec<AnyElement> = (0..self.rules.len())
            .map(|i| self.render_rule(i, window, cx))
            .collect();
        ui.card()
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .mb(px(6.0))
                    .child(ui.card_title("② リネームルール"))
                    .child(self.info_button(1, cx)),
            )
            .children(self.hint(
                1,
                "上から順に適用されます。⠿ をドラッグして並べ替え（オレンジの線が挿入位置。展開中は \
                 ▲▼ も使用可）。ルールセットはリストで選ぶと読み出し、⋯ で保存・削除します。\
                 正規表現は JavaScript の書式です（置換は $1 など）。追加・置換する文字には \
                 \\f0（入っているフォルダ名）〜\\f9（その 9 つ上）も使えます。",
            ))
            .child(self.render_set_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(RULE_GAP))
                    .py(px(5.0))
                    .children(rules),
            )
            .child(
                ui.button("add-rule", "＋ ルールを追加", ButtonStyle::Primary, true)
                    .w_full()
                    .mt(px(4.0))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_rule(cx))),
            )
            .into_any_element()
    }

    /// ルールセットの選択と保存・削除。
    fn render_set_bar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let ui = self.ui();
        let names: Vec<String> = self.rule_sets.keys().cloned().collect();
        let selected = names
            .iter()
            .position(|n| *n == self.loaded_set)
            .map_or(0, |i| i + 1);
        let placeholder = if names.is_empty() {
            "（保存済みセットなし）"
        } else {
            "ルールセットを選択…"
        };
        let options: Vec<SharedString> = std::iter::once(placeholder.into())
            .chain(names.iter().cloned().map(SharedString::from))
            .collect();
        let select = self.select(
            Popup::RuleSets,
            options,
            selected,
            Rc::new(move |this, i, cx| {
                if let Some(name) = i.checked_sub(1).and_then(|i| names.get(i)) {
                    this.choose_rule_set(name.clone(), cx);
                }
            }),
            window,
            cx,
        );

        let loaded = self.rule_sets.contains_key(&self.loaded_set);
        let more = ui.icon_button("set-menu", "⋯").on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_popup(Popup::SetMenu, cx)),
        );
        let save_label = if loaded {
            format!("「{}」に上書き保存", self.loaded_set)
        } else {
            "上書き保存（セット未選択）".to_string()
        };
        let save = ui
            .menu_item("set-save", save_label, loaded)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if loaded {
                    this.close_popups(cx);
                    this.save_rule_set(this.loaded_set.clone(), cx);
                }
            }));
        let save_as = ui
            .menu_item("set-save-as", "名前を付けて保存…", true)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.close_popups(cx);
                this.save_rule_set_as(cx);
            }));
        let delete = ui
            .menu_item("set-delete", "選択中のセットを削除", loaded)
            .text_color(rgb(ui.t.danger))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if loaded {
                    this.close_popups(cx);
                    this.delete_rule_set(cx);
                }
            }));

        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pb(px(8.0))
            .mb(px(4.0))
            .border_b_1()
            .border_color(rgb(ui.t.border))
            .child(select.flex_1().min_w(px(0.0)))
            .child(self.with_menu(
                Popup::SetMenu,
                more,
                Corner::TopRight,
                window,
                |menu| menu.child(save).child(save_as).child(delete),
                cx,
            ))
    }

    fn render_rule(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui();
        let t = ui.t;
        let state = &self.rules[i];
        let (id, rule) = (state.id as usize, &state.rule);
        let error = self
            .plan
            .rule_error
            .as_ref()
            .filter(|e| e.index == i)
            .map(|e| e.message.clone());
        let last = i + 1 == self.rules.len();
        let drag = self.rule_drag.filter(|_| cx.has_active_drag());
        let dragging = drag.is_some_and(|d| d.from == i);
        // 挿入位置の線。元の位置と変わらないところには出さない
        let line_at = |slot: usize| {
            drag.is_some_and(|d| d.insert_at == slot && slot != d.from && slot != d.from + 1)
        };
        let line = || {
            div()
                .absolute()
                .left(px(6.0))
                .right(px(6.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(rgb(t.drop))
        };
        let title = format!("{}. {}", i + 1, rule.kind.label());
        let detail = rule.detail();

        let handle = div()
            .id(("rule-handle", id))
            .flex_none()
            .w(px(34.0))
            .h(px(38.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(20.0))
            .text_color(rgb(t.muted))
            .cursor_grab()
            .child("⠿")
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_drag(
                DraggedRule {
                    index: i,
                    label: format!("⠿ {title}　{detail}").into(),
                    position: Point::default(),
                    ui,
                },
                |dragged, position, _, cx| {
                    let dragged = DraggedRule {
                        position,
                        ..dragged.clone()
                    };
                    cx.new(|_| dragged)
                },
            );
        let enable = div()
            .id(("rule-enable", id))
            .flex_none()
            .p(px(4.0))
            .cursor_pointer()
            .child(ui.checkbox(rule.enabled.into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.edit_rule(id as u64, |r| r.enabled = !r.enabled, cx);
            }));
        let label = div()
            .flex_1()
            .min_w(px(0.0))
            .when(!rule.enabled, |d| d.opacity(0.45))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(title),
            )
            .when(!detail.is_empty(), |d| d.child(ui.small(detail).truncate()));
        let summary = div()
            .id(("rule-summary", id))
            .flex()
            .items_center()
            .gap(px(6.0))
            .min_h(px(ui.m.summary))
            .px(px(6.0))
            .py(px(3.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_open(i, cx)))
            .child(handle)
            .child(enable)
            .child(label)
            .when(state.open, |d| {
                d.child(
                    ui.mini_button(("rule-up", id), "▲", i > 0)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if i > 0 {
                                this.move_rule(i, i - 1, cx);
                            }
                        })),
                )
                .child(
                    ui.mini_button(("rule-down", id), "▼", !last)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if !last {
                                this.move_rule(i, i + 1, cx);
                            }
                        })),
                )
            })
            .child(
                ui.mini_button(("rule-remove", id), "✕", true)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.remove_rule(i, cx);
                    })),
            );

        div()
            .id(("rule", id))
            .relative()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(if error.is_some() { t.danger } else { t.border }))
            .bg(rgb(t.card))
            .when(dragging, |d| d.opacity(0.35).border_dashed())
            .on_drag_move(
                cx.listener(move |this, e: &DragMoveEvent<DraggedRule>, _, cx| {
                    let (y, bounds) = (e.event.position.y, e.bounds);
                    let from = e.drag(cx).index;
                    let slot = if y < bounds.center().y { i } else { i + 1 };
                    if (y >= bounds.top() || i == 0) && (y <= bounds.bottom() || last) {
                        this.set_rule_drag(from, slot, cx);
                    }
                }),
            )
            .child(summary)
            .when(state.open, |d| {
                d.child(self.render_rule_body(state, window, cx))
            })
            .when_some(error, |d, message| {
                d.child(
                    div()
                        .px(px(10.0))
                        .pb(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(t.danger))
                        .child(message),
                )
            })
            .when(line_at(i), |d| d.child(line().top(px(-RULE_GAP + 1.0))))
            .when(last && line_at(i + 1), |d| {
                d.child(line().bottom(px(-RULE_GAP + 1.0)))
            })
            .into_any_element()
    }

    fn render_rule_body(
        &self,
        state: &RuleState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = self.ui();
        let (id, rule) = (state.id, &state.rule);
        let row = || div().flex().gap(px(6.0));
        let input = |label: &'static str, field: InputField, cx: &mut Context<Self>| {
            let frame = state
                .input(field)
                .map(|i| self.input_frame(&i.input, i.invalid, window, cx));
            ui.field(label, div().children(frame))
        };
        let body = div().px(px(10.0)).pb(px(8.0));

        let kinds: Vec<SharedString> = RuleKind::ALL.iter().map(|k| k.label().into()).collect();
        let kind_select = self.select(
            Popup::Rule(id, 0),
            kinds,
            rule.kind.index(),
            Rc::new(move |this, i, cx| this.set_rule_kind(id, RuleKind::ALL[i], cx)),
            window,
            cx,
        );
        let body = body.child(row().items_end().child(ui.field("処理", kind_select)).when(
            !matches!(rule.kind, RuleKind::Extension | RuleKind::ExtensionCase),
            |d| {
                let all = rule.scope == Scope::All;
                d.child(
                    self.rule_check(id, 0, "拡張子を含む", all, cx, |r| {
                        r.scope = match r.scope {
                            Scope::All => Scope::Stem,
                            Scope::Stem => Scope::All,
                        }
                    })
                    .h(px(ui.m.control)),
                )
            },
        ));

        match rule.kind {
            RuleKind::Replace | RuleKind::Regex => {
                let (a, b) = if rule.kind == RuleKind::Regex {
                    ("パターン", "置換（$1など）")
                } else {
                    ("検索", "置換後")
                };
                body.child(row().child(input(a, InputField::A, cx)).child(input(
                    b,
                    InputField::B,
                    cx,
                )))
                .child(
                    self.rule_check(
                        id,
                        1,
                        "大文字小文字を無視",
                        rule.ignorecase,
                        cx,
                        |r| r.ignorecase = !r.ignorecase,
                    )
                    .mt(px(6.0)),
                )
            }
            RuleKind::Prefix | RuleKind::Suffix => {
                body.child(input("追加する文字列", InputField::A, cx))
            }
            RuleKind::Insert => body.child(
                row()
                    .child(input("挿入文字列", InputField::A, cx))
                    .child(input("位置(0〜)", InputField::Position, cx)),
            ),
            RuleKind::Delete => {
                let from = self.rule_select(
                    id,
                    DeleteFrom::ALL,
                    rule.from,
                    DeleteFrom::label,
                    |r, v| r.from = v,
                    window,
                    cx,
                );
                body.child(
                    row()
                        .child(ui.field("削除する位置", from))
                        .when(rule.from == DeleteFrom::Pos, |d| {
                            d.child(input("開始位置(0〜)", InputField::Position, cx))
                        })
                        .child(input("文字数", InputField::Count, cx)),
                )
            }
            RuleKind::Paren | RuleKind::Bracket => {
                let label = if rule.kind == RuleKind::Paren {
                    "全角の（ ）も対象"
                } else {
                    "全角の［ ］も対象"
                };
                body.child(
                    self.rule_check(id, 1, label, rule.fullwidth, cx, |r| {
                        r.fullwidth = !r.fullwidth
                    })
                    .mt(px(6.0)),
                )
                .child(
                    ui.small(
                        "括弧ごとに最短一致で削除します。前後に残る空白は「先頭・末尾の空白を削除」と\
                         組み合わせてください。",
                    )
                    .mt(px(4.0)),
                )
            }
            RuleKind::Trim => {
                let side = self.rule_select(
                    id,
                    Side::ALL,
                    rule.side,
                    Side::label,
                    |r, v| r.side = v,
                    window,
                    cx,
                );
                body.child(ui.field("対象", side))
            }
            RuleKind::Number => {
                let placement = self.rule_select(
                    id,
                    Placement::ALL,
                    rule.placement,
                    Placement::label,
                    |r, v| r.placement = v,
                    window,
                    cx,
                );
                body.child(
                    row()
                        .child(input("開始", InputField::Start, cx))
                        .child(input("増分", InputField::Step, cx))
                        .child(input("桁数", InputField::Digits, cx)),
                )
                .child(row().child(ui.field("位置", placement)).child(input(
                    "区切り文字",
                    InputField::A,
                    cx,
                )))
            }
            RuleKind::Digits => body.child(input(
                "最小桁数（3なら 1→001。長い数字はそのまま）",
                InputField::Digits,
                cx,
            )),
            RuleKind::Case | RuleKind::ExtensionCase => {
                let mode = self.rule_select(
                    id,
                    CaseMode::ALL,
                    rule.case_mode(),
                    CaseMode::label,
                    |r, v| r.a = v.key().into(),
                    window,
                    cx,
                );
                body.child(ui.field("変換", mode))
            }
            RuleKind::Width => body,
            RuleKind::Extension => body.child(input(
                "新しい拡張子（空欄で削除・フォルダは対象外）",
                InputField::A,
                cx,
            )),
            RuleKind::WidthTypes => {
                let direction = self.rule_select(
                    id,
                    &[false, true],
                    rule.tofull,
                    |full| {
                        if full {
                            "半角 → 全角"
                        } else {
                            "全角 → 半角"
                        }
                    },
                    |r, v| r.tofull = v,
                    window,
                    cx,
                );
                body.child(ui.field("変換", direction)).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .mt(px(8.0))
                        .child(
                            self.rule_check(id, 1, "英数字", rule.alnum, cx, |r| {
                                r.alnum = !r.alnum
                            }),
                        )
                        .child(
                            self.rule_check(id, 2, "記号", rule.symbol, cx, |r| {
                                r.symbol = !r.symbol
                            }),
                        )
                        .child(self.rule_check(id, 3, "スペース", rule.space, cx, |r| {
                            r.space = !r.space
                        }))
                        .child(self.rule_check(id, 4, "カタカナ", rule.katakana, cx, |r| {
                            r.katakana = !r.katakana
                        })),
                )
            }
        }
    }

    /// ルールの ON/OFF 項目。
    fn rule_check(
        &self,
        id: u64,
        slot: usize,
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        toggle: fn(&mut Rule),
    ) -> gpui::Stateful<Div> {
        self.ui()
            .check_label(("rule-check", id as usize * 10 + slot), label, on)
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.edit_rule(id, toggle, cx)),
            )
    }

    /// ルールの選択項目（処理の種類以外。1 つのルールに 1 つまで）。
    #[allow(clippy::too_many_arguments)]
    fn rule_select<T: Copy + PartialEq>(
        &self,
        id: u64,
        values: &'static [T],
        current: T,
        label: fn(T) -> &'static str,
        set: fn(&mut Rule, T),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.select(
            Popup::Rule(id, 1),
            values.iter().map(|v| label(*v).into()).collect(),
            values.iter().position(|v| *v == current).unwrap_or(0),
            Rc::new(move |this, i, cx| this.edit_rule(id, |r| set(r, values[i]), cx)),
            window,
            cx,
        )
    }

    /// テキスト入力の枠（フォーカス時はアクセント色、不正値は赤）。
    pub(crate) fn input_frame(
        &self,
        input: &Entity<TextInput>,
        invalid: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = self.ui();
        let t = ui.t;
        let border = if invalid {
            t.danger
        } else if input.read(cx).focus_handle.is_focused(window) {
            t.accent
        } else {
            t.border
        };
        div()
            .w_full()
            .h(px(ui.m.control))
            .px(px(8.0))
            .flex()
            .items_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(t.field))
            .child(input.clone())
    }
}
