//! ③ 変更プレビューと、画面下の操作ボタン。

use std::ops::Range;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, div, prelude::*, px, rgb, uniform_list};
use renamer_core::CandidateStatus;

use crate::app::{RenamerView, ScrollTarget};
use crate::components::ButtonStyle;
use crate::views::layout::SCROLLBAR;

const HEAD_HEIGHT: f32 = 26.0;
const ICON_WIDTH: f32 = 28.0;
const ARROW_WIDTH: f32 = 18.0;

impl RenamerView {
    pub(crate) fn render_preview_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ui = self.ui();
        let t = ui.t;
        let s = self.plan.summary();
        let summary = if s.total == 0 {
            "① でファイル/フォルダを選択してください".to_string()
        } else {
            let rest: Vec<String> = [("変更なし", s.unchanged), ("エラー", s.errors)]
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|(label, n)| format!("{label} {n}件"))
                .collect();
            let rest = if rest.is_empty() {
                String::new()
            } else {
                format!("（{}）", rest.join("・"))
            };
            format!("{}件中 {}件を変更{rest}", s.total, s.ready)
        };
        let has_selection = !self.selected.is_empty();
        let cell = |text: &'static str| div().flex_1().px(px(6.0)).child(text);

        ui.card()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .mb(px(6.0))
                    .child(ui.card_title("③ 変更プレビュー"))
                    .child(
                        ui.button("clear", "クリア", ButtonStyle::Normal, has_selection)
                            .h(px(34.0))
                            .text_size(px(13.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.confirm_clear_selection(cx)
                            })),
                    )
                    .child(
                        ui.check_label("hide-same", "変更なしを隠す", self.hide_same)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.hide_same = !this.hide_same;
                                this.update_visible();
                                this.persist(cx);
                            })),
                    ),
            )
            .child(ui.small(summary).flex_none().mb(px(6.0)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(t.border))
                    .rounded(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(HEAD_HEIGHT))
                            .border_b_1()
                            .border_color(rgb(t.border))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t.muted))
                            .child(div().flex_none().w(px(ICON_WIDTH)))
                            .child(cell("変更前"))
                            .child(div().flex_none().w(px(ARROW_WIDTH)))
                            .child(cell("変更後"))
                            .child(div().flex_none().w(px(SCROLLBAR))),
                    )
                    .child(
                        div().flex_1().min_h(px(0.0)).child(
                            uniform_list(
                                "preview",
                                self.visible.len(),
                                cx.processor(|this, range: Range<usize>, _, _| {
                                    range
                                        .map(|i| this.render_preview_row(i))
                                        .collect::<Vec<_>>()
                                }),
                            )
                            .track_scroll(self.preview_scroll.clone())
                            .size_full(),
                        ),
                    )
                    .child(self.scrollbar(ScrollTarget::Preview, HEAD_HEIGHT, cx)),
            )
    }

    fn render_preview_row(&self, row: usize) -> AnyElement {
        let ui = self.ui();
        let t = ui.t;
        let base = div().flex().items_center().w_full().h(px(ui.m.preview_row));
        let Some(item) = self.visible.get(row).and_then(|i| self.plan.items.get(*i)) else {
            return base.into_any_element();
        };
        let new_name = match item.status.error_message() {
            Some(reason) => format!("{}（{reason}）", item.new_name),
            // 詳細はルールの欄と通知に表示
            None if item.status == CandidateStatus::RuleError => {
                "（ルールにエラーがあります）".to_string()
            }
            None => item.new_name.clone(),
        };
        let color = if item.status.is_error() {
            t.danger
        } else if item.will_rename() {
            t.accent
        } else {
            t.ink
        };
        let cell = |id: &'static str, text: String| {
            div()
                .id((id, row))
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .truncate()
                .child(text.clone())
                .tooltip(ui.tip(text))
        };
        base.border_b_1()
            .border_color(rgb(t.border))
            .text_size(px(13.0))
            .when(item.status == CandidateStatus::Unchanged, |d| {
                d.opacity(0.4)
            })
            .child(
                div()
                    .flex_none()
                    .w(px(ICON_WIDTH))
                    .flex()
                    .justify_center()
                    .child(if item.is_dir { "📁" } else { "📄" }),
            )
            .child(cell("before", item.source_name()))
            .child(
                div()
                    .flex_none()
                    .w(px(ARROW_WIDTH))
                    .text_color(rgb(t.muted))
                    .child("→"),
            )
            .child(cell("after", new_name).text_color(rgb(color)).font_weight(
                if item.status == CandidateStatus::Unchanged {
                    FontWeight::NORMAL
                } else {
                    FontWeight::SEMIBOLD
                },
            ))
            .child(div().flex_none().w(px(SCROLLBAR)))
            .into_any_element()
    }

    pub(crate) fn render_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ui = self.ui();
        let ready = self.plan.summary().ready;
        let label = if self.busy {
            "処理中…".to_string()
        } else if ready > 0 {
            format!("リネーム（{ready}件）")
        } else {
            "リネーム".to_string()
        };
        ui.card()
            .flex_none()
            .flex_row()
            .gap(px(6.0))
            .p(px(6.0))
            .child(
                ui.button("undo", "元に戻す", ButtonStyle::Normal, !self.busy)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_undo(cx))),
            )
            .child(
                ui.button("run", label, ButtonStyle::Primary, self.can_run())
                    .flex_1()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(cx))),
            )
    }
}
