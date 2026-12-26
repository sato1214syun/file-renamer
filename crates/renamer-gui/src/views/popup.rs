//! ボタンの下に開くメニューとドロップダウンリスト。

use std::rc::Rc;

use gpui::{
    ClickEvent, Context, Corner, Div, ElementId, MouseDownEvent, SharedString, Stateful, Window,
    anchored, deferred, div, prelude::*, px, relative, rgb,
};

use crate::app::{Popup, RenamerView};
use crate::components::Ui;

/// 項目が選ばれたときの処理
pub(crate) type OnSelect = Rc<dyn Fn(&mut RenamerView, usize, &mut Context<RenamerView>)>;

impl Ui {
    /// メニューの 1 項目。
    pub(crate) fn menu_item(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
    ) -> Stateful<Div> {
        let hover = self.t.hover;
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .min_h(px(36.0))
            .px(px(12.0))
            .rounded(px(6.0))
            .child(div().min_w(px(0.0)).child(label.into()))
            .map(|d| {
                if enabled {
                    d.cursor_pointer().hover(move |s| s.bg(rgb(hover)))
                } else {
                    d.opacity(0.4)
                }
            })
    }

    pub(crate) fn menu_section(self, label: &'static str) -> Div {
        self.small(label)
            .flex_none()
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(2.0))
    }

    pub(crate) fn menu_line(self) -> Div {
        div()
            .flex_none()
            .h(px(1.0))
            .my(px(4.0))
            .bg(rgb(self.t.border))
    }
}

impl RenamerView {
    /// `button` の下に開くメニュー。閉じているときはボタンだけを返す。
    pub(crate) fn with_menu(
        &self,
        popup: Popup,
        button: impl IntoElement,
        anchor: Corner,
        window: &Window,
        content: impl FnOnce(Div) -> Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = self.ui();
        let root = div().relative().child(button);
        if !self.is_open(popup) {
            return root;
        }
        if popup == Popup::Theme {
            // メニューの中では重ねて表示できないため、その場に展開する
            return root.child(
                content(div().flex().flex_col())
                    .mt(px(4.0))
                    .p(px(4.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(rgb(ui.t.border)),
            );
        }
        let max_height = window.viewport_size().height * 0.6;
        let menu = div()
            .id(("menu", popup.id()))
            .occlude()
            .min_w(px(180.0))
            .max_w(px(360.0))
            .max_h(max_height)
            .overflow_y_scroll()
            .p(px(4.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(ui.t.border))
            .bg(rgb(ui.t.card))
            .text_color(rgb(ui.t.ink))
            .text_size(px(ui.m.font))
            .shadow_lg()
            .child(content(div().flex().flex_col()))
            .on_mouse_down_out(
                cx.listener(move |this, _: &MouseDownEvent, _, cx| this.close_popup(popup, cx)),
            );
        // ボタンの真下に、ほかの要素より手前に表示する
        root.child(
            div()
                .absolute()
                .top(relative(1.0))
                .map(|d| match anchor {
                    Corner::TopRight => d.right_0(),
                    _ => d.left_0(),
                })
                .pt(px(4.0))
                .child(
                    deferred(anchored().anchor(anchor).snap_to_window().child(menu))
                        .with_priority(1),
                ),
        )
    }

    /// ドロップダウンリスト。幅は親要素に合わせる。
    pub(crate) fn select(
        &self,
        popup: Popup,
        options: Vec<SharedString>,
        selected: usize,
        on_select: OnSelect,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = self.ui();
        let t = ui.t;
        let label = options.get(selected).cloned().unwrap_or_default();
        let button = div()
            .id(("select", popup.id()))
            .w_full()
            .h(px(ui.m.control))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(if self.is_open(popup) {
                t.accent
            } else {
                t.border
            }))
            .bg(rgb(t.field))
            .cursor_pointer()
            .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
            .child(ui.small("▼").flex_none().text_size(px(9.0)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_popup(popup, cx)));
        // 閉じているときは項目を作らない
        let count = if self.is_open(popup) {
            options.len()
        } else {
            0
        };
        let items: Vec<_> = options
            .into_iter()
            .take(count)
            .enumerate()
            .map(|(i, option)| {
                let on_select = on_select.clone();
                ui.menu_item(("select-item", popup.id() * 100 + i), option, true)
                    .when(i == selected, |d| d.bg(rgb(t.sel)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.close_popup(popup, cx);
                        on_select(this, i, cx);
                        cx.notify();
                    }))
            })
            .collect();
        self.with_menu(
            popup,
            button,
            Corner::TopLeft,
            window,
            |menu| menu.children(items),
            cx,
        )
        .w_full()
    }
}
