use serde::{Deserialize, Serialize};

use crate::embedding::EmbeddingJobTarget;
use crate::error::AppError;

/// 旧版把缓存设置整体存成一个 JSON 字符串；启动时会迁移为下面三个独立键。
pub const LEGACY_CACHE_SETTINGS_KEY: &str = "cache_settings";
pub const CACHE_THUMB_WIDTH_KEY: &str = "thumbWidth";
pub const CACHE_THUMB_QUALITY_KEY: &str = "thumbQuality";
pub const CACHE_DECODE_MEMORY_BUDGET_MB_KEY: &str = "decodeMemoryBudgetMb";
pub const CACHE_THUMB_FILTER_KEY: &str = "thumbFilter";
pub const CACHE_THUMB_SKIP_MAX_BYTES_KEY: &str = "thumbSkipMaxBytes";
pub const SCAN_EXCLUDE_HIDDEN_KEY: &str = "scanExcludeHidden";

/// 缩略图缩小使用的重采样算法（质量/速度权衡）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThumbFilter {
    #[default]
    Triangle,
    CatmullRom,
    Lanczos3,
}

impl ThumbFilter {
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "triangle" => Some(Self::Triangle),
            "catmullrom" => Some(Self::CatmullRom),
            "lanczos3" => Some(Self::Lanczos3),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Triangle => "triangle",
            Self::CatmullRom => "catmullrom",
            Self::Lanczos3 => "lanczos3",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub protocol_base: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootInfo {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub image_count: u64,
    pub thumb_count: u64,
    pub added_at: i64,
    /// 文件夹路径当前是否可访问（移动硬盘 / 网络盘断开、目录被移动时为 false）
    pub available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageItem {
    pub root_id: i64,
    pub rel: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub mtime: i64,
    /// 修改时间在毫秒内的纳秒余数，与 mtime、size 一起构成原图缓存版本。
    pub mtime_rem_ns: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_thumb: bool,
    /// 缩略图版本（缩略图生成/重建时间），用于在重建后刷新前端图片缓存
    pub thumb_version: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    /// 相对根目录的文件夹路径，'/' 分隔（不含首尾斜杠）
    pub rel: String,
    /// 最后一级文件夹名
    pub name: String,
    /// 该文件夹（含子文件夹）下的图片总数
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub id: i64,
    pub name: String,
    pub count: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CacheSettings {
    /// 缩略图最大宽度（px）；原图更宽时才等比缩小
    pub thumb_width: u32,
    /// WebP 编码质量 1-100
    pub thumb_quality: u8,
    /// 图片解码内存预算（MB）：并行解码按估算峰值内存占用许用，超出后排队等待
    pub decode_memory_budget_mb: u32,
    /// 缩略图重采样算法
    pub thumb_filter: ThumbFilter,
    /// 小图跳过上限（字节）：原图宽度 <= thumb_width 且文件大小 <= 该值时跳过压缩（0 = 不跳过）
    pub thumb_skip_max_bytes: u64,
    /// 扫描时排除以 `.` 开头或带隐藏属性的文件夹（默认 true）
    pub scan_exclude_hidden: bool,
}

pub const MIN_DECODE_MEMORY_BUDGET_MB: u32 = 64;
pub const MAX_DECODE_MEMORY_BUDGET_MB: u32 = 16384;
pub const MAX_THUMB_SKIP_MAX_BYTES: u64 = 16 * 1024 * 1024;

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            thumb_width: 512,
            thumb_quality: 80,
            decode_memory_budget_mb: 1024,
            thumb_filter: ThumbFilter::Triangle,
            thumb_skip_max_bytes: 0,
            scan_exclude_hidden: true,
        }
    }
}

/// Final outcome of a finished job. Running state is represented by
/// `RunningJob` (with `paused`), finished jobs carry this outcome on `JobDone`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum JobOutcome {
    #[default]
    Completed,
    PartialFailure,
    Failed,
    Cancelled,
}

impl JobOutcome {
    /// Derive the final outcome from counters. Cancellation takes precedence;
    /// otherwise any failures turn a completed job into partial/overall failure.
    pub fn for_counts(cancelled: bool, succeeded: u64, failed: u64) -> Self {
        if cancelled {
            Self::Cancelled
        } else if failed == 0 {
            Self::Completed
        } else if succeeded > 0 {
            Self::PartialFailure
        } else {
            Self::Failed
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningJob {
    pub root_id: i64,
    /// 维护模式：update / rebuild / scan-cache / clean / ocr / embed
    pub mode: String,
    pub phase: String,
    /// 语义嵌入任务入队时绑定的不可变目标。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<EmbeddingJobTarget>,
    /// A running embedding job is currently paused (waiting to resume/cancel).
    pub paused: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub root_id: i64,
    pub phase: String,
    pub mode: String,
    pub total: u64,
    pub processed: u64,
    pub succeeded: u64,
    pub failed: u64,
    /// Items skipped without a stored result (stale/changed file or cancellation).
    pub skipped: u64,
    /// 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分）
    pub thumb_skipped: u64,
    /// 增量扫描中未变化的源文件数（未进入缩略图任务队列，不计入 total/processed）
    pub unchanged: u64,
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    /// 清理掉的孤儿缩略图数量
    pub cleaned_thumbs: u64,
    /// 扫描/维护过程中遇到的非致命错误数量（无权限目录、无法确认状态的源文件等）
    pub scan_errors: u64,
    /// Whether the job is currently paused.
    pub paused: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDone {
    pub root_id: i64,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<EmbeddingJobTarget>,
    /// Update job incremental change manifest id (only for complete updates with changes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_id: Option<String>,
    pub cancelled: bool,
    pub error: Option<AppError>,
    /// Final outcome (completed / partialFailure / failed / cancelled).
    #[serde(default)]
    pub outcome: JobOutcome,
    pub total: u64,
    pub processed: u64,
    pub succeeded: u64,
    pub failed: u64,
    /// Items skipped without a stored result (stale/changed file or cancellation).
    pub skipped: u64,
    /// 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分）
    pub thumb_skipped: u64,
    /// 增量扫描中未变化的源文件数（未进入缩略图任务队列，不计入 total/processed）
    pub unchanged: u64,
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    pub cleaned_thumbs: u64,
    pub scan_errors: u64,
    /// 目录扫描是否完整完成（未取消且无错误）；不完整扫描不会推断删除索引
    pub scan_complete: bool,
    /// 部分错误路径与原因（带路径上下文，数量受限）
    pub scan_error_samples: Vec<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryChanged {
    pub root_id: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    /// 当前应用版本（来自 Cargo.toml）
    pub current_version: String,
    /// 远端最新版本（tag 去掉前缀 v）；远端暂无 Release 时为 None
    pub latest_version: Option<String>,
    /// 远端 Release 的原始 tag（如 v0.2.0）
    pub latest_tag: Option<String>,
    /// 远端版本是否高于当前版本
    pub update_available: bool,
    pub release_name: Option<String>,
    /// Release 页面链接；暂无 Release 时指向仓库 Releases 列表页
    pub release_url: String,
    pub published_at: Option<String>,
}
