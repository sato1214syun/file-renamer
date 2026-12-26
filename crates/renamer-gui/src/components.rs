//! 小さな共通 UI 部品。クリック処理は呼び出し側で `.on_click(...)` を付ける。

use gpui::{
    AnyView, App, Context, Div, ElementId, FontWeight, SharedString, Stateful, Window, div,
    prelude::*, px, rgb,
};

use crate::theme::{Metrics, Theme, WHITE};

/// 現在の配色と寸法。
#[derive(Clone, Copy)]
pub struct Ui {
    pub t: &'static Theme,
    pub m: &'static Metrics,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Normal,
    Primary,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    /// 一部だけ選択
    Mixed,
}

impl From<bool> for Check {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

impl Ui {
    pub fn button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        style: ButtonStyle,
        enabled: bool,
    ) -> Stateful<Div> {
        let t = self.t;
        let (bg, fg, border) = match style {
            ButtonStyle::Normal => (t.card, t.ink, t.border),
            ButtonStyle::Primary => (t.accent, WHITE, t.accent),
            ButtonStyle::Danger => (t.danger, WHITE, t.danger),
        };
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(self.m.control))
            .px(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .whitespace_nowrap()
            .map(|d| match (enabled, style) {
                (false, _) => d.opacity(0.4),
                (true, ButtonStyle::Normal) => {
                    d.cursor_pointer().hover(move |s| s.bg(rgb(t.hover)))
                }
                (true, _) => d.cursor_pointer().hover(|s| s.opacity(0.88)),
            })
            .child(label.into())
    }

    /// 記号だけの正方形のボタン。
    pub fn icon_button(self, id: impl Into<ElementId>, icon: &'static str) -> Stateful<Div> {
        self.button(id, icon, ButtonStyle::Normal, true)
            .w(px(self.m.control))
            .px(px(0.0))
            .text_size(px(17.0))
    }

    /// ルールの見出し行に並べる小さなボタン。
    pub fn mini_button(
        self,
        id: impl Into<ElementId>,
        icon: &'static str,
        enabled: bool,
    ) -> Stateful<Div> {
        self.button(id, icon, ButtonStyle::Normal, enabled)
            .size(px(34.0))
            .px(px(0.0))
    }

    /// 表示専用のチェックボックス。
    pub fn checkbox(self, state: Check) -> Div {
        let t = self.t;
        let on = state != Check::Off;
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(20.0))
            .rounded(px(6.0))
            .border_2()
            .border_color(rgb(if on { t.accent } else { t.muted }))
            .bg(rgb(if on { t.accent } else { t.field }))
            .text_color(rgb(WHITE))
            .text_size(px(13.0))
            .line_height(px(16.0))
            .font_weight(FontWeight::BOLD)
            .map(|d| match state {
                Check::Off => d,
                Check::On => d.child("✓"),
                Check::Mixed => d.child(div().w(px(10.0)).h(px(2.5)).bg(rgb(WHITE))),
            })
    }

    /// チェックボックス＋ラベル（クリック全体で切り替え）。
    pub fn check_label(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .text_size(px(13.0))
            .whitespace_nowrap()
            .child(self.checkbox(on.into()))
            .child(label.into())
    }

    pub fn card(self) -> Div {
        div()
            .flex()
            .flex_col()
            .min_w(px(0.0))
            .bg(rgb(self.t.card))
            .border_1()
            .border_color(rgb(self.t.border))
            .rounded(px(12.0))
            .px(px(self.m.card_x))
            .py(px(self.m.card_y))
    }

    pub fn card_title(self, title: &'static str) -> Div {
        div()
            .flex_1()
            .min_w(px(0.0))
            .text_size(px(16.0))
            .font_weight(FontWeight::BOLD)
            .child(title)
    }

    pub fn small(self, text: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(12.0))
            .text_color(rgb(self.t.muted))
            .child(text.into())
    }

    /// 項目名付きの入力欄。
    pub fn field(self, label: &'static str, control: impl IntoElement) -> Div {
        div()
            .flex_1()
            .min_w(px(70.0))
            .child(self.small(label).pt(px(self.m.label_top)).pb(px(3.0)))
            .child(control)
    }

    /// 省略された文字列の全体を表示するツールチップ。
    pub fn tip(
        self,
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        move |_, cx| {
            let text = text.clone();
            cx.new(|_| Tip { ui: self, text }).into()
        }
    }
}

struct Tip {
    ui: Ui,
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.ui.t;
        div()
            .max_w(px(720.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(t.border))
            .bg(rgb(t.card))
            .text_color(rgb(t.ink))
            .text_size(px(12.0))
            .child(self.text.clone())
    }
}
