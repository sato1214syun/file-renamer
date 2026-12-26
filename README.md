# Flex Renamer

Rust + [GPUI](https://gpui.rs) で作る、Windows / macOS / Linux 対応の一括リネームツール（Flexible Renamer 風）。

## 機能（v0.5）

画面と機能は Scriptable（iPad）版と共通で、設定 JSON を相互に取り込めます。

| 区分 | 内容 |
|---|---|
| ① 選択 | 「場所」とパスの階層をクリックして移動し、行をクリックして選択（別フォルダの項目も同時に選択可）。選択した順が連番の順になる |
| ドラッグ＆ドロップ | ファイルは選択に追加。フォルダ 1 つだけなら開く |
| ② ルール | 文字列置換 / 正規表現置換 / 先頭・末尾に追加 / 挿入 / 文字数削除 / 括弧と中身を削除 / 空白削除 / 連番 / 桁数揃え / 大文字・小文字 / 全角→半角（NFKC） / 拡張子変更 |
| デスクトップ版のみのルール | 全角⇔半角（文字種を指定） / 拡張子の大文字・小文字（Scriptable 版では読み飛ばされる） |
| ルールの編集 | ルールごとに有効/無効と「拡張子を含む」を指定。⠿ のドラッグか ▲▼ で並べ替え（最大 50 件） |
| 正規表現 | JavaScript の書式（先読み・後読み・後方参照、置換は `$1` `$&` `$<name>` など） |
| 親フォルダ名 | 置換後・追加・挿入・連番の区切りで `\f0`〜`\f9`（`\f0` = 入っているフォルダ、`\f1` = その 1 つ上 …、`\\` = `\`） |
| ルールセット | 名前を付けて保存・上書き・読み出し・削除、全設定の JSON エクスポート / インポート |
| ③ プレビュー | 変更前後の一覧、変更なしの非表示。実行中の OS の規則で名前を検査し、エラーは行ごとに表示 |
| 実行 / 元に戻す | 一時名を経由する 2 段階リネーム、失敗時は全件ロールバック、直近 1 回分を元に戻せる |
| 表示 | ライト / ダーク / ブラック / システム、コンパクト表示、隠しファイルの表示、カラム幅の変更、狭い画面では 1 カラム |
| キー操作 | Ctrl/⌘+A（表示中の項目をすべて選択）、F5（更新）、Enter / Esc（ダイアログ） |

## 構成

```
crates/
├── renamer-core/   ルール・プラン生成・検証（OS / GUI 非依存）
│   └── src/{lib,error,model,rule,legacy,plan,platform,token,validate,width,util}.rs
├── renamer-fs/     フォルダ一覧・2 段階リネーム・Undo・ルールセット
│   └── src/{lib,browse,execute,undo,rule_sets}.rs
└── renamer-gui/    GPUI フロントエンド（バイナリ名 flex-renamer）
    └── src/{main,app,text_input,session,theme,components}.rs
        views/{header,files,rules,preview,overlay,popup,layout}.rs
```

## ビルド

Rust **1.100** 固定（`rust-toolchain.toml`）。

```sh
cargo test -p renamer-core -p renamer-fs
cargo run
```

### Windows (ARM64)

`ring` のビルドに AArch64 対応の clang が必要です。`.cargo/config.toml` に次を置いてください。

```toml
[env]
CC_aarch64_pc_windows_msvc = "C:\\Program Files\\LLVM\\bin\\clang.exe"
AR_aarch64_pc_windows_msvc = "C:\\Program Files\\LLVM\\bin\\llvm-lib.exe"
```

## 保存場所

`%APPDATA%\flex-renamer`（Windows）、`~/Library/Application Support/flex-renamer`（macOS）、
`~/.local/share/flex-renamer`（Linux）に `rule-sets.json`、`folders.json`、`session.json`、`last-undo.json`。
v0.4 以前の `presets/*.json` と `session.json` は初回起動時に変換して読み込みます（`presets` フォルダは残ります）。
