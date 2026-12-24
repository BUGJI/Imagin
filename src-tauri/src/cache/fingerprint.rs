use std::fs::Metadata;
use std::time::UNIX_EPOCH;

/// 文件变更指纹：文件大小 + 修改时间的最高可用精度（纳秒）。
///
/// 平台说明：
/// - Windows：`SystemTime` 来自 FILETIME，精度为 100ns；
/// - Unix：`Metadata::modified()` 通常提供纳秒精度，但具体精度取决于文件系统（如 FAT32 为 2 秒）；
/// - 默认不读取文件内容做哈希，避免大库扫描产生额外 IO；
///   若需防范「同尺寸且时间戳完全一致」的替换，可在后续加入显式内容校验。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileFingerprint {
    pub size: u64,
    /// Unix 纪元起的纳秒数（i64 可表示到 2262 年）。
    pub mtime_ns: i64,
}

impl FileFingerprint {
    pub const ZERO: Self = Self {
        size: 0,
        mtime_ns: 0,
    };

    pub fn from_parts(size: u64, mtime_ns: i64) -> Self {
        Self { size, mtime_ns }
    }

    pub fn from_metadata(meta: &Metadata) -> Self {
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        Self {
            size: meta.len(),
            mtime_ns,
        }
    }

    /// 兼容旧缓存库中仅保存毫秒时间戳的记录。
    pub fn from_legacy_ms(size: u64, mtime_ms: i64) -> Self {
        Self {
            size,
            mtime_ns: mtime_ms.saturating_mul(1_000_000),
        }
    }

    /// 供界面/API 展示与 URL 版本使用的毫秒时间戳（与旧字段语义一致）。
    pub fn mtime_ms(&self) -> i64 {
        self.mtime_ns.div_euclid(1_000_000)
    }

    pub fn changed_from(&self, other: &Self) -> bool {
        self != other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    #[test]
    fn same_size_sub_millisecond_changes_are_distinguished() {
        let a = FileFingerprint::from_parts(1024, 1_700_000_000_123_456_789);
        let same_ms = FileFingerprint::from_parts(1024, 1_700_000_000_123_456_790);
        let later_ms = FileFingerprint::from_parts(1024, 1_700_000_000_124_000_000);

        assert_eq!(a.mtime_ms(), 1_700_000_000_123);
        assert_eq!(a.mtime_ms(), same_ms.mtime_ms());
        assert!(a.changed_from(&same_ms));
        assert!(a.changed_from(&later_ms));
        assert!(!a.changed_from(&a));
    }

    #[test]
    fn legacy_millisecond_timestamps_convert_to_nanoseconds() {
        let legacy = FileFingerprint::from_legacy_ms(42, 1_700_000_000_123);
        assert_eq!(legacy.size, 42);
        assert_eq!(legacy.mtime_ns, 1_700_000_000_123_000_000);
        assert_eq!(legacy.mtime_ms(), 1_700_000_000_123);
    }

    #[test]
    fn metadata_fingerprint_tracks_size_and_modification_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        fs::write(&path, b"abc").unwrap();
        let meta = fs::metadata(&path).unwrap();
        let fp = FileFingerprint::from_metadata(&meta);
        assert_eq!(fp.size, 3);
        assert!(fp.mtime_ns > 0);

        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(2))
            .unwrap();
        let fp2 = FileFingerprint::from_metadata(&fs::metadata(&path).unwrap());
        assert_eq!(fp2.size, 3);
        assert_eq!(fp2.size, fp.size);
        assert!(fp2.changed_from(&fp));
    }
}
