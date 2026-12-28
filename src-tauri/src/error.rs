use std::fmt;

use serde::Serialize;

/// 前端可本地化的结构化错误：`code` 对应前端语言包 `errors.*`，`detail` 为可选原始细节。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: None,
        }
    }

    pub fn with_detail(code: impl Into<String>, detail: impl fmt::Display) -> Self {
        Self {
            code: code.into(),
            detail: Some(detail.to_string()),
        }
    }

    /// 通用失败：保留底层原始细节，由前端按 `errors.operationFailed` 展示。
    pub fn internal(err: impl fmt::Display) -> Self {
        Self::with_detail("operationFailed", err)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "{}: {detail}", self.code),
            None => write!(f, "{}", self.code),
        }
    }
}

impl std::error::Error for AppError {}
