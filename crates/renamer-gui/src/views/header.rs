use std::rc::Rc;

use gpui::{ClickEvent, Context, Corner, FontWeight, Window, div, prelude::*, px, rgb, rgba};

use crate::app::{Popup, RenamerView};
use crate::theme::{ThemeMode, WHITE};

impl RenamerView {
    pub(crate) fn render_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ui = self.ui();
        let button = div()
            .id("settings")
            .size(px(ui.m.control))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(rgba(0xffffff40))
            .text_size(px(17.0))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xffffff20)))
            .child("⚙")
            .on_click(
                cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_popup(Popup::Settings, cx)),
            );

        let theme_index = ThemeMode::ALL
            .iter()
            .position(|m| *m == self.theme_mode)
            .unwrap_or(0);
        let theme_select = self.is_open(Popup::Settings).then(|| {
            self.select(
                Popup::Theme,
                ThemeMode::ALL.iter().map(|m| m.label().into()).collect(),
                theme_index,
                Rc::new(|this, i, cx| {
                    this.theme_mode = ThemeMode::ALL[i];
                    this.persist(cx);
                }),
                window,
                cx,
            )
        });
        let compact = ui
            .check_label("compact", "コンパクト表示", self.compact)
            .h(px(36.0))
            .px(px(8.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.compact = !this.compact;
                this.persist(cx);
            }));
        let hidden = ui
            .check_label("show-hidden", "隠しファイルを表示", self.show_hidden)
            .h(px(36.0))
            .px(px(8.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.show_hidden = !this.show_hidden;
                this.persist(cx);
                this.browse(this.current.clone(), cx);
            }));
        let export = ui
            .menu_item("export", "⤓ エクスポート（JSON）", true)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.close_popups(cx);
                this.export_settings(cx);
            }));
        let import = ui
            .menu_item("import", "⤒ インポート（JSON）", true)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.close_popups(cx);
                this.import_settings(cx);
            }));
        let quit = ui
            .menu_item("quit", "✕ アプリを閉じる", true)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.persist(cx);
                cx.quit();
            }));

        div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(12.0))
            .py(px(6.0))
            .bg(rgb(ui.t.head))
            .text_color(rgb(WHITE))
            .border_b_1()
            .border_color(rgb(ui.t.border))
            .child(
                div()
                    .flex_1()
                    .text_size(px(17.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Flex Renamer"),
            )
            .child(self.with_menu(
                Popup::Settings,
                button,
                Corner::TopRight,
                window,
                |menu| {
                    menu.child(ui.menu_section("テーマ"))
                        .child(
                            div()
                                .w(px(232.0))
                                .px(px(8.0))
                                .pt(px(4.0))
                                .pb(px(8.0))
                                .children(theme_select),
                        )
                        .child(compact)
                        .child(hidden)
                        .child(ui.menu_line())
                        .child(ui.menu_section("設定（全ルールセット＋編集中のルール）"))
                        .child(export)
                        .child(import)
                        .child(ui.menu_line())
                        .child(quit)
                },
                cx,
            ))
    }
}
