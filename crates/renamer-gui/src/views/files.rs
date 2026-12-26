//! ① ファイル/フォルダ選択。

use std::ops::Range;
use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Local};
use gpui::{
    AnyElement, ClickEvent, Context, Corner, Window, div, prelude::*, px, rgb, uniform_list,
};

use crate::app::{Popup, RenamerView, ScrollTarget};
use crate::components::Check;
use crate::views::layout::SCROLLBAR;

const HEAD_HEIGHT: f32 = 34.0;
const SIDE_CELL: f32 = 44.0;

/// 更新日時の表示。幅が足りないときは短くし、さらに狭ければ表示しない。
#[derive(Clone, Copy, PartialEq)]
enum DateColumn {
    Long,
    Short,
    Hidden,
}

impl DateColumn {
    fn for_width(width: f32) -> Self {
        if width > 440.0 {
            Self::Long
        } else if width > 310.0 {
            Self::Short
        } else {
            Self::Hidden
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Long => 124.0,
            Self::Short => 66.0,
            Self::Hidden => 0.0,
        }
    }

    fn format(self, time: Option<SystemTime>) -> String {
        let Some(time) = time.map(DateTime::<Local>::from) else {
            return String::new();
        };
        if self == Self::Long {
            time.format("%Y/%m/%d %H:%M").to_string()
        } else if time.year() == Local::now().year() {
            format!("{}/{}", time.month(), time.day())
        } else {
            format!("{:02}/{}/{}", time.year() % 100, time.month(), time.day())
        }
    }
}

impl RenamerView {
    /// `width` はカードの幅。
    pub(crate) fn render_files_card(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = self.ui();
        let t = ui.t;
        let date = DateColumn::for_width(width - ui.m.card_x * 2.0 - 2.0);

        let checked = self
            .items
            .iter()
            .filter(|x| self.is_selected(&x.path))
            .count();
        let state = match checked {
            0 => Check::Off,
            n if n == self.items.len() => Check::On,
            _ => Check::Mixed,
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(HEAD_HEIGHT))
            .border_b_1()
            .border_color(rgb(t.border))
            .text_size(px(12.0))
            .text_color(rgb(t.muted))
            .child(
                div()
                    .flex_none()
                    .w(px(SIDE_CELL))
                    .h_full()
                    .border_r_1()
                    .border_color(rgb(t.border)),
            )
            .child(
                div()
                    .id("check-all")
                    .flex_none()
                    .w(px(SIDE_CELL))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(ui.checkbox(state))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select_all(state != Check::On, cx)
                    })),
            )
            .child(div().flex_1().px(px(6.0)).child("ファイル名"))
            .when(date != DateColumn::Hidden, |d| {
                d.child(div().flex_none().w(px(date.width())).child("更新日時"))
            })
            .child(div().flex_none().w(px(SCROLLBAR)));

        // 行数に合わせて伸び、画面の約半分を超えたらスクロールする
        let max = (f32::from(window.viewport_size().height) * 0.52).min(560.0);
        let height = (self.items.len().max(1) as f32 * ui.m.row + HEAD_HEIGHT + 2.0).min(max);
        let body = if self.items.is_empty() {
            ui.small(if self.loading {
                "読み込み中…"
            } else {
                "（空のフォルダ）"
            })
            .p(px(10.0))
            .into_any_element()
        } else {
            uniform_list(
                "files",
                self.items.len(),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    range
                        .map(|i| this.render_file_row(i, date, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.file_scroll.clone())
            .size_full()
            .into_any_element()
        };

        ui.card()
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .mb(px(6.0))
                    .child(ui.card_title("① ファイル/フォルダ選択"))
                    .child(self.info_button(0, cx)),
            )
            .children(self.hint(
                0,
                "🔖 をクリックして場所を切り替え、パスの各階層をクリックして移動します。行のどこを\
                 クリックしても選択／解除。フォルダの中へは左端の › で移動します。別フォルダの項目も\
                 同時に選択できます。＋ はよく使うフォルダを場所の一覧に追加します。ファイルを\
                 ウィンドウにドロップして選択に追加することもできます（フォルダを 1 つだけドロップすると開きます）。",
            ))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .mb(px(6.0))
                    .child(self.render_crumbs(window, cx))
                    .child(ui.icon_button("refresh", "⟳").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| this.refresh(cx),
                    )))
                    .child(ui.icon_button("pick", "＋").on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.pick_folder(cx)),
                    )),
            )
            .child(
                div()
                    .relative()
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(t.border))
                    .rounded(px(8.0))
                    .child(head)
                    .child(div().flex_1().min_h(px(0.0)).child(body))
                    .child(self.scrollbar(ScrollTarget::Files, HEAD_HEIGHT, cx)),
            )
            .into_any_element()
    }

    fn render_file_row(&self, i: usize, date: DateColumn, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui();
        let t = ui.t;
        let Some(item) = self.items.get(i) else {
            return div().h(px(ui.m.row)).into_any_element();
        };
        let selected = self.is_selected(&item.path);
        let (path, folder) = (item.path.clone(), item.path.clone());
        let icon = if item.is_dir { "📁" } else { "📄" };

        div()
            .id(("file", i))
            .flex()
            .items_center()
            .w_full()
            .h(px(ui.m.row))
            .border_b_1()
            .border_color(rgb(t.border))
            .cursor_pointer()
            .map(|d| {
                if selected {
                    d.bg(rgb(t.sel))
                } else {
                    d.hover(move |s| s.bg(rgb(t.hover)))
                }
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(&path, cx)))
            .child(
                div()
                    .id(("open", i))
                    .flex_none()
                    .w(px(SIDE_CELL))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_r_1()
                    .border_color(rgb(t.border))
                    .when(item.is_dir, |d| {
                        d.text_size(px(24.0))
                            .text_color(rgb(t.accent))
                            .hover(move |s| s.bg(rgb(t.sel)))
                            .child("›")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.browse(folder.clone(), cx);
                            }))
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(SIDE_CELL))
                    .flex()
                    .justify_center()
                    .child(ui.checkbox(selected.into())),
            )
            .child(
                div()
                    .id(("file-name", i))
                    .flex_1()
                    .min_w(px(0.0))
                    .px(px(6.0))
                    .truncate()
                    .child(format!("{icon} {}", item.name))
                    .tooltip(ui.tip(item.name.clone())),
            )
            .when(date != DateColumn::Hidden, |d| {
                d.child(
                    ui.small(date.format(item.modified))
                        .flex_none()
                        .w(px(date.width()))
                        .whitespace_nowrap(),
                )
            })
            .child(div().flex_none().w(px(SCROLLBAR)))
            .into_any_element()
    }

    /// 「🔖 場所 ▾ › フォルダ › フォルダ」。
    fn render_crumbs(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui();
        let t = ui.t;
        let base = move |id: usize| {
            div()
                .id(("crumb", id))
                .min_h(px(ui.m.crumb))
                .px(px(5.0))
                .flex()
                .items_center()
                .rounded(px(6.0))
        };
        let link = move |id: usize| {
            base(id)
                .text_color(rgb(t.accent))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(t.hover)))
        };

        let place = self.current_place();
        let root = link(0)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(match place {
                Some(p) => format!("🔖 {} ▾", p.name),
                None => "🔖 場所 ▾".to_string(),
            })
            .on_click(
                cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_popup(Popup::Places, cx)),
            );
        let menu_items: Vec<_> = self
            .places
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mark = if Some(p) == place { "✓ " } else { "　" };
                let path = p.path.clone();
                ui.menu_item(("place", i), format!("{mark}{}", p.name), true)
                    .tooltip(ui.tip(p.path.display().to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.close_popups(cx);
                        this.browse(path.clone(), cx);
                    }))
            })
            .collect();
        let add = ui
            .menu_item("place-add", "＋ フォルダを追加…", true)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.close_popups(cx);
                this.pick_folder(cx);
            }));

        // 場所からの相対パス（場所が見つからなければパス全体）を階層ごとに分ける
        let (mut path, rest) = match place.and_then(|p| {
            let rest = self.current.strip_prefix(&p.path).ok()?;
            Some((p.path.clone(), rest))
        }) {
            Some(found) => found,
            None => (PathBuf::new(), self.current.as_path()),
        };
        let parts: Vec<(String, PathBuf)> = rest
            .components()
            .map(|c| {
                path.push(c);
                (c.as_os_str().to_string_lossy().into_owned(), path.clone())
            })
            .collect();
        let last = parts.len();
        let crumbs: Vec<_> = parts
            .into_iter()
            .enumerate()
            .map(|(i, (name, path))| {
                let id = i + 1;
                let crumb =
                    if id == last {
                        base(id).font_weight(gpui::FontWeight::SEMIBOLD).child(name)
                    } else {
                        link(id).child(name).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| this.browse(path.clone(), cx),
                        ))
                    };
                div()
                    .flex()
                    .items_center()
                    .max_w_full()
                    .child(div().flex_none().text_color(rgb(t.muted)).child("›"))
                    .child(crumb.min_w(px(0.0)))
            })
            .collect();

        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_wrap()
            .items_center()
            .text_size(px(14.0))
            .child(self.with_menu(
                Popup::Places,
                root,
                Corner::TopLeft,
                window,
                |menu| {
                    menu.child(ui.menu_section("場所"))
                        .children(menu_items)
                        .child(ui.menu_line())
                        .child(add)
                },
                cx,
            ))
            .children(crumbs)
            .into_any_element()
    }
}
