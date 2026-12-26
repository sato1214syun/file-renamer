//! 配色と寸法。4 つの配色（システム設定に従うモードを含む）と、通常 / コンパクトの 2 サイズ。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    /// OS の外観設定に従う
    #[default]
    System,
    Light,
    Dark,
    Black,
}

impl ThemeMode {
    pub const ALL: [Self; 4] = [Self::System, Self::Light, Self::Dark, Self::Black];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "システムに合わせる",
            Self::Light => "ライト",
            Self::Dark => "ダーク",
            Self::Black => "ブラック",
        }
    }

    pub fn theme(self, system_is_dark: bool) -> &'static Theme {
        match self {
            Self::System if system_is_dark => &DARK,
            Self::System | Self::Light => &LIGHT,
            Self::Dark => &DARK,
            Self::Black => &BLACK,
        }
    }
}

pub struct Theme {
    pub bg: u32,
    pub card: u32,
    pub ink: u32,
    pub border: u32,
    pub accent: u32,
    pub muted: u32,
    /// 入力欄の背景
    pub field: u32,
    pub hover: u32,
    /// 選択中の行
    pub sel: u32,
    /// 上部バー
    pub head: u32,
    pub danger: u32,
    /// 並べ替えの挿入位置
    pub drop: u32,
}

pub const WHITE: u32 = 0xffffff;

static LIGHT: Theme = Theme {
    bg: 0xeef2f7,
    card: 0xffffff,
    ink: 0x172a44,
    border: 0xcfd8e4,
    accent: 0x1769ca,
    muted: 0x5d6e82,
    field: 0xffffff,
    hover: 0xe6effb,
    sel: 0xdceaff,
    head: 0x172a44,
    danger: 0xd43c3c,
    drop: 0xff8a00,
};

static DARK: Theme = Theme {
    bg: 0x101925,
    card: 0x1b2838,
    ink: 0xe6eef9,
    border: 0x3c4c61,
    accent: 0x3d8ce8,
    muted: 0xa3b4c8,
    field: 0x22344a,
    hover: 0x263b53,
    sel: 0x21406a,
    head: 0x0a121c,
    danger: 0xff7a7a,
    drop: 0xff8a00,
};

static BLACK: Theme = Theme {
    bg: 0x000000,
    card: 0x0c0c0c,
    ink: 0xececec,
    border: 0x2b2b2b,
    accent: 0x3d8ce8,
    muted: 0x9a9a9a,
    field: 0x141414,
    hover: 0x1a1f27,
    sel: 0x14294a,
    head: 0x000000,
    danger: 0xff7a7a,
    drop: 0xff8a00,
};

/// 部品の寸法（px）。
pub struct Metrics {
    pub font: f32,
    /// ボタン・入力欄の高さ
    pub control: f32,
    /// 一覧の行の高さ
    pub row: f32,
    pub card_x: f32,
    pub card_y: f32,
    pub card_gap: f32,
    /// ルールの見出し行の高さ
    pub summary: f32,
    pub crumb: f32,
    pub preview_row: f32,
    pub label_top: f32,
}

pub static NORMAL: Metrics = Metrics {
    font: 15.0,
    control: 40.0,
    row: 40.0,
    card_x: 12.0,
    card_y: 10.0,
    card_gap: 8.0,
    summary: 44.0,
    crumb: 34.0,
    preview_row: 28.0,
    label_top: 6.0,
};

pub static COMPACT: Metrics = Metrics {
    font: 14.0,
    control: 36.0,
    row: 36.0,
    card_x: 10.0,
    card_y: 8.0,
    card_gap: 6.0,
    summary: 38.0,
    crumb: 30.0,
    preview_row: 24.0,
    label_top: 4.0,
};
