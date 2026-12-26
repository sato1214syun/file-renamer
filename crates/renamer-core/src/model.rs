use std::path::PathBuf;

/// リネーム対象の 1 項目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateStatus {
    /// リネーム可能。
    Ready,
    /// 名前が変わらない。
    Unchanged,
    /// 変更後の名前が無効、または元の項目がない。
    Invalid(String),
    /// 重複・既存ファイルと衝突。
    Conflict(String),
    /// ルール自体のエラー（詳細は `RenamePlan::rule_error`）。
    RuleError,
}

impl CandidateStatus {
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Invalid(_) | Self::Conflict(_) | Self::RuleError)
    }

    /// 行ごとのエラー理由（ルールエラーは行には表示しない）。
    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Invalid(msg) | Self::Conflict(msg) => Some(msg),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameCandidate {
    pub source: PathBuf,
    pub destination: PathBuf,
    /// 変更後の名前（無効な名前でも表示できるよう文字列で保持）。
    pub new_name: String,
    pub is_dir: bool,
    pub status: CandidateStatus,
}

impl RenameCandidate {
    pub fn source_name(&self) -> String {
        self.source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn will_rename(&self) -> bool {
        self.status == CandidateStatus::Ready
    }

    /// 実行後にこの項目が占有するパス。
    pub fn final_path(&self) -> &PathBuf {
        if self.will_rename() {
            &self.destination
        } else {
            &self.source
        }
    }
}
