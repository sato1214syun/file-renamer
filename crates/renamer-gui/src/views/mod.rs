//! 画面の各領域。いずれも `RenamerView` の描画メソッドとして実装する。

mod files;
mod header;
mod layout;
mod overlay;
mod popup;
mod preview;
mod rules;

pub(crate) use layout::SCROLLBAR;
pub(crate) use rules::DraggedRule;
