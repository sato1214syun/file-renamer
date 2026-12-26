//! 画面の手前に重ねる確認ダイアログと通知。

use gpui::{ClickEvent, Context, MouseButton, Window, div, prelude::*, px, rgb, rgba};

use crate::app::RenamerView;
use crate::components::ButtonStyle;
use crate::theme::WHITE;

impl RenamerView {
    pub(crate) fn render_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let modal = self.modal.as_ref()?;
        let ui = self.ui();
        let style = if modal.danger {
            ButtonStyle::Danger
        } else {
            ButtonStyle::Primary
        };
        let input = modal
            .input
            .as_ref()
            .map(|input| self.input_frame(input, false, window, cx));
        Some(
            div()
                .id("modal-back")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.0))
                .bg(rgba(0x00000066))
                .child(
                    div()
                        .id("modal")
                        .track_focus(&self.modal_focus)
                        .w(px(420.0))
                        .p(px(16.0))
                        .rounded(px(14.0))
                        .bg(rgb(ui.t.card))
                        .shadow_lg()
                        .child(div().pb(px(12.0)).child(modal.message.clone()))
                        .children(input)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.0))
                                .mt(px(12.0))
                                .child(
                                    ui.button(
                                        "modal-cancel",
                                        "キャンセル",
                                        ButtonStyle::Normal,
                                        true,
                                    )
                                    .min_w(px(96.0))
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| this.close_modal(cx),
                                    )),
                                )
                                .child(
                                    ui.button("modal-ok", modal.ok, style, true)
                                        .min_w(px(96.0))
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.accept_modal(cx)
                                        })),
                                ),
                        ),
                ),
        )
    }

    pub(crate) fn render_toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let toast = self.toast.as_ref()?;
        let t = self.ui().t;
        let (bg, fg) = if toast.is_error {
            (t.danger, WHITE)
        } else {
            (t.ink, t.card)
        };
        Some(
            div()
                .absolute()
                .bottom(px(74.0))
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .px(px(24.0))
                .child(
                    div()
                        .occlude()
                        .max_w(px(620.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .py(px(8.0))
                        .pl(px(14.0))
                        .pr(px(8.0))
                        .rounded(px(12.0))
                        .bg(rgb(bg))
                        .text_color(rgb(fg))
                        .text_size(px(14.0))
                        .shadow_lg()
                        .child(div().min_w(px(0.0)).child(toast.message.clone()))
                        .child(
                            div()
                                .id("toast-close")
                                .flex_none()
                                .size(px(32.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .child("✕")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.close_toast(cx)),
                                ),
                        ),
                ),
        )
    }
}
