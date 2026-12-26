//! カラムの境界・説明欄・スクロールバー。

use gpui::{
    AnyElement, ClickEvent, Context, CursorStyle, Div, MouseButton, MouseDownEvent, div,
    prelude::*, px, rgb,
};

use crate::app::{DragKind, RenamerView, ScrollTarget};

/// 左右のカラムの間隔
pub(crate) const DIVIDER: f32 = 14.0;
/// スクロールバーの太さ
pub(crate) const SCROLLBAR: f32 = 10.0;
const MIN_THUMB: f32 = 24.0;

impl RenamerView {
    /// 左右のカラムの境界（ドラッグして幅を変える）。
    pub(crate) fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.ui().t;
        let active = matches!(self.drag.map(|d| d.kind), Some(DragKind::Divider));
        div()
            .id("divider")
            .flex_none()
            .w(px(DIVIDER))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeColumn)
            .child(
                div()
                    .w(px(5.0))
                    .h(px(70.0))
                    .rounded(px(4.0))
                    .bg(rgb(if active { t.accent } else { t.border })),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.begin_drag(DragKind::Divider, e.position, cx);
                }),
            )
    }

    /// カードの見出しに置く説明の開閉ボタン。
    pub(crate) fn info_button(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(("info", index))
            .flex_none()
            .size(px(32.0))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(self.ui().t.muted))
            .cursor_pointer()
            .child("ⓘ")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.hints[index] = !this.hints[index];
                cx.notify();
            }))
    }

    pub(crate) fn hint(&self, index: usize, text: &'static str) -> Option<Div> {
        let ui = self.ui();
        self.hints[index].then(|| {
            ui.small(text)
                .bg(rgb(ui.t.bg))
                .rounded(px(8.0))
                .px(px(8.0))
                .py(px(6.0))
                .mb(px(8.0))
        })
    }

    /// 縦スクロールできる領域（右端にスクロールバー付き）。高さは呼び出し側で指定する。
    pub(crate) fn scroll_area(
        &self,
        target: ScrollTarget,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .id(("scroll-area", target as usize))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle(target))
                    .child(content),
            )
            .child(self.scrollbar(target, 0.0, cx))
    }

    /// 縦のスクロールバー。親は `relative()` で、スクロール領域の右端をそろえること。
    /// `top` はスクロール領域の上端のずれ（見出し行の高さなど）。
    pub(crate) fn scrollbar(
        &self,
        target: ScrollTarget,
        top: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.ui().t;
        let handle = self.scroll_handle(target);
        let view_len = f32::from(handle.bounds().size.height);
        let max = f32::from(handle.max_offset().height);
        if view_len <= MIN_THUMB || max <= 0.5 {
            return div().into_any_element();
        }

        let thumb_len = (view_len * view_len / (view_len + max)).clamp(MIN_THUMB, view_len);
        let travel = (view_len - thumb_len).max(1.0);
        let pos = -f32::from(handle.offset().y);
        let ratio = max / travel;
        let dragging = self
            .drag
            .is_some_and(|d| matches!(d.kind, DragKind::Thumb { target: tg, .. } if tg == target));

        div()
            .absolute()
            .right_0()
            .top(px(top))
            .w(px(SCROLLBAR))
            .h(px(view_len))
            .child(
                div()
                    .id(("scroll-thumb", target as usize))
                    .absolute()
                    .top(px(pos.clamp(0.0, max) / ratio))
                    .left(px(2.0))
                    .w(px(SCROLLBAR - 4.0))
                    .h(px(thumb_len))
                    .rounded_full()
                    .bg(rgb(if dragging { t.muted } else { t.border }))
                    .hover(move |s| s.bg(rgb(t.muted)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.begin_drag(DragKind::Thumb { target, ratio, max }, e.position, cx);
                        }),
                    ),
            )
            .into_any_element()
    }
}
