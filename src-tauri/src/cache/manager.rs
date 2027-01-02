use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use tauri::{AppHandle, Emitter, Manager};

use super::job::{
    emit_library_changed, job_changed_library, resolve_job_outcome, run_job, EVENT_JOB_DONE,
};
use crate::embedding::EmbeddingJobTarget;
use crate::error::AppError;
use crate::models::{CacheSettings, RunningJob};
use crate::state::AppState;

/// 缓存维护模式：
/// - ocr / ocr-rebuild / ocr-clear：增量识别、重识别和清除文字缓存
/// - update     ：增量扫描新增/修改/删除的图片，并补齐缺失缩略图
/// - rebuild    ：忽略已有缩略图，按当前设置全部重新生成
/// - scan-cache ：扫描已有缓存缩略图并回填索引，不重新生成缩略图
/// - clean      ：移除源图已不存在的索引记录，并清理孤儿缩略图文件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheJobMode {
    Update,
    Rebuild,
    ScanCache,
    Clean,
    Ocr,
    OcrRebuild,
    OcrClear,
    Embed,
    EmbedRetry,
    EmbedRebuild,
    EmbedClear,
}

impl CacheJobMode {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "update" => Ok(Self::Update),
            "rebuild" => Ok(Self::Rebuild),
            "scan-cache" => Ok(Self::ScanCache),
            "clean" => Ok(Self::Clean),
            "ocr" => Ok(Self::Ocr),
            "ocr-rebuild" => Ok(Self::OcrRebuild),
            "ocr-clear" => Ok(Self::OcrClear),
            "embed" => Ok(Self::Embed),
            "embed-retry" => Ok(Self::EmbedRetry),
            "embed-rebuild" => Ok(Self::EmbedRebuild),
            "embed-clear" => Ok(Self::EmbedClear),
            other => Err(AppError::with_detail("unknownCacheMode", other)),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Rebuild => "rebuild",
            Self::ScanCache => "scan-cache",
            Self::Clean => "clean",
            Self::Ocr => "ocr",
            Self::OcrRebuild => "ocr-rebuild",
            Self::OcrClear => "ocr-clear",
            Self::Embed => "embed",
            Self::EmbedRetry => "embed-retry",
            Self::EmbedRebuild => "embed-rebuild",
            Self::EmbedClear => "embed-clear",
        }
    }

    fn initial_phase(self) -> &'static str {
        match self {
            Self::Ocr | Self::OcrRebuild | Self::OcrClear => "ocr",
            Self::Embed | Self::EmbedRetry | Self::EmbedRebuild | Self::EmbedClear => "embed",
            Self::ScanCache => "scan-cache",
            Self::Clean => "clean",
            _ => "scan",
        }
    }
}

struct ActiveJob {
    info: RunningJob,
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
}

#[derive(Default)]
struct JobState {
    active: Option<ActiveJob>,
    /// 正在执行移除流程的根目录 id：期间拒绝为该根目录启动新任务。
    removing: HashSet<i64>,
}

struct StartPlan {
    root: PathBuf,
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
}

/// 全局单任务管理器：同一时间只允许一个扫描/缩略图/维护任务运行。
/// 根目录移除与任务启动共用同一把状态锁，保证检查+移除/启动的原子性。
pub struct JobManager {
    state: Mutex<JobState>,
}

impl Default for JobManager {
    fn default() -> Self {
        Self::new()
    }
}

impl JobManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(JobState::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Option<RunningJob> {
        self.lock().active.as_ref().map(|a| a.info.clone())
    }

    pub fn cancel(&self) -> bool {
        let mut guard = self.lock();
        match guard.active.as_mut() {
            Some(active) => {
                active.cancel.store(true, Ordering::SeqCst);
                // Leaving the paused flag set would keep the status reporting a
                // paused job while it is actually shutting down.
                active.pause.store(false, Ordering::SeqCst);
                active.info.paused = false;
                true
            }
            None => false,
        }
    }

    /// Pause the active semantic embedding job. Other job modes are not
    /// pausable and return false.
    pub fn pause(&self) -> bool {
        let mut guard = self.lock();
        let Some(active) = guard.active.as_mut() else {
            return false;
        };
        if !active.info.mode.starts_with("embed") || active.info.mode == "embed-clear" {
            return false;
        }
        active.pause.store(true, Ordering::SeqCst);
        active.info.paused = true;
        true
    }

    pub fn resume(&self) -> bool {
        let mut guard = self.lock();
        let Some(active) = guard.active.as_mut() else {
            return false;
        };
        if !active.info.mode.starts_with("embed") {
            return false;
        }
        active.pause.store(false, Ordering::SeqCst);
        active.info.paused = false;
        true
    }

    pub fn is_paused(&self) -> bool {
        self.lock()
            .active
            .as_ref()
            .is_some_and(|active| active.info.paused)
    }

    pub fn set_phase(&self, root_id: i64, phase: &str) {
        if let Some(active) = self.lock().active.as_mut() {
            if active.info.root_id == root_id {
                active.info.phase = phase.to_string();
            }
        }
    }

    pub fn finish(&self, root_id: i64) {
        let mut guard = self.lock();
        if guard
            .active
            .as_ref()
            .is_some_and(|a| a.info.root_id == root_id)
        {
            guard.active = None;
        }
    }

    /// 在同一把锁内完成「检查活跃任务 / 解析根目录 / 登记任务」，
    /// 避免与根目录移除流程交错。
    fn reserve_job(
        &self,
        root_id: i64,
        mode: CacheJobMode,
        target: Option<&EmbeddingJobTarget>,
        resolve_root: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<StartPlan, AppError> {
        let cancel = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let mut guard = self.lock();
        if guard.removing.contains(&root_id) {
            return Err(AppError::new("folderRemoving"));
        }
        if let Some(active) = guard.active.as_ref() {
            let code = if active.info.root_id == root_id {
                "folderJobRunning"
            } else {
                "anotherJobRunning"
            };
            return Err(AppError::new(code));
        }
        let Some(root) = resolve_root() else {
            return Err(AppError::new("folderNotFound"));
        };
        guard.active = Some(ActiveJob {
            info: RunningJob {
                root_id,
                mode: mode.as_str().to_string(),
                phase: mode.initial_phase().to_string(),
                target: target.cloned(),
                paused: false,
            },
            cancel: cancel.clone(),
            pause: pause.clone(),
        });
        Ok(StartPlan {
            root,
            cancel,
            pause,
        })
    }

    /// 原子执行根目录移除：存在该根目录的活跃任务时拒绝；
    /// 移除期间阻止为该根目录启动新任务。`f` 内完成数据库删除与内存注销。
    pub fn remove_root_atomic<T>(
        &self,
        root_id: i64,
        f: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut guard = self.lock();
        if guard.removing.contains(&root_id) {
            return Err(AppError::new("folderRemoving"));
        }
        if guard
            .active
            .as_ref()
            .is_some_and(|a| a.info.root_id == root_id)
        {
            return Err(AppError::new("folderJobRunningCancel"));
        }
        guard.removing.insert(root_id);
        let result = f();
        guard.removing.remove(&root_id);
        result
    }

    pub fn start(
        &self,
        app: &AppHandle,
        root_id: i64,
        resolve_root: impl FnOnce() -> Option<PathBuf>,
        settings: CacheSettings,
        mode: CacheJobMode,
        target: Option<EmbeddingJobTarget>,
    ) -> Result<(), AppError> {
        let StartPlan {
            root,
            cancel,
            pause,
        } = self.reserve_job(root_id, mode, target.as_ref(), resolve_root)?;

        let app_handle = app.clone();
        let spawned = std::thread::Builder::new()
            .name("imagin-cache-job".to_string())
            .spawn(move || {
                let started = Instant::now();
                // 所有 profile 都为 unwind：捕获任务 panic 并转为失败结果；
                // 栈展开会触发事务回滚、预算许可释放等 Drop 清理。
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_job(
                        &app_handle,
                        root_id,
                        &root,
                        mode,
                        &settings,
                        &cancel,
                        &pause,
                        started,
                        target.as_ref(),
                    )
                }));
                let done = resolve_job_outcome(root_id, mode, outcome, started);

                app_handle.state::<AppState>().jobs.finish(root_id);
                // 先通知前端刷新图库，再发出任务完成事件：前端在关闭遮罩前等待列表刷新完成，
                // 避免遮罩关闭瞬间新条目仍以旧状态（无缩略图）请求原图。
                if done.mode.starts_with("ocr") {
                    let _ = app_handle.emit("ocr-index-changed", root_id);
                } else if done.mode.starts_with("embed") {
                    // embedding job emits its own embedding-index-changed event.
                } else if job_changed_library(&done) {
                    app_handle
                        .state::<AppState>()
                        .embedding
                        .invalidate_root(root_id);
                    emit_library_changed(&app_handle, root_id);
                }
                let _ = app_handle.emit(EVENT_JOB_DONE, &done);
            });

        if let Err(err) = spawned {
            self.finish(root_id);
            return Err(AppError::with_detail("startJobFailed", err));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn parses_all_maintenance_modes() {
        for (raw, mode) in [
            ("update", CacheJobMode::Update),
            ("rebuild", CacheJobMode::Rebuild),
            ("scan-cache", CacheJobMode::ScanCache),
            ("clean", CacheJobMode::Clean),
            ("ocr", CacheJobMode::Ocr),
            ("ocr-rebuild", CacheJobMode::OcrRebuild),
            ("ocr-clear", CacheJobMode::OcrClear),
            ("embed", CacheJobMode::Embed),
            ("embed-retry", CacheJobMode::EmbedRetry),
            ("embed-rebuild", CacheJobMode::EmbedRebuild),
            ("embed-clear", CacheJobMode::EmbedClear),
        ] {
            assert_eq!(CacheJobMode::parse(raw).unwrap(), mode);
            assert_eq!(mode.as_str(), raw);
        }
        assert!(CacheJobMode::parse("unknown").is_err());
    }

    #[test]
    fn root_removal_refuses_active_job() {
        let jobs = JobManager::new();
        let _plan = jobs
            .reserve_job(1, CacheJobMode::Update, None, || {
                Some(PathBuf::from("/tmp/a"))
            })
            .unwrap();

        let called = Arc::new(AtomicBool::new(false));
        let called_clone = called.clone();
        let err = jobs
            .remove_root_atomic(1, || {
                called_clone.store(true, Ordering::SeqCst);
                Ok::<(), AppError>(())
            })
            .unwrap_err();
        assert_eq!(err.code, "folderJobRunningCancel");
        assert!(!called.load(Ordering::SeqCst));

        // 其他根目录不受影响
        jobs.remove_root_atomic(2, || Ok::<(), AppError>(()))
            .unwrap();
        jobs.finish(1);
    }

    #[test]
    fn pause_and_resume_only_apply_to_semantic_embedding_jobs() {
        let jobs = JobManager::new();
        assert!(!jobs.pause());
        assert!(!jobs.resume());
        assert!(!jobs.is_paused());

        // Browsing/cache tasks cannot be paused.
        let _cache = jobs
            .reserve_job(1, CacheJobMode::Update, None, || {
                Some(PathBuf::from("/tmp/a"))
            })
            .unwrap();
        assert!(!jobs.pause());
        assert!(!jobs.is_paused());
        jobs.finish(1);

        // Clearing a space removes indexed state; pausing mid-teardown would
        // leave partial vectors, so it stays non-pausable.
        let _clear = jobs
            .reserve_job(1, CacheJobMode::EmbedClear, None, || {
                Some(PathBuf::from("/tmp/a"))
            })
            .unwrap();
        assert!(!jobs.pause());
        jobs.finish(1);

        for mode in [
            CacheJobMode::Embed,
            CacheJobMode::EmbedRetry,
            CacheJobMode::EmbedRebuild,
        ] {
            let plan = jobs
                .reserve_job(1, mode, None, || Some(PathBuf::from("/tmp/a")))
                .unwrap();
            assert!(jobs.pause());
            assert!(jobs.is_paused());
            assert!(plan.pause.load(Ordering::SeqCst));
            assert!(jobs.status().unwrap().paused);
            assert!(jobs.resume());
            assert!(!jobs.is_paused());
            assert!(!plan.pause.load(Ordering::SeqCst));
            assert!(!jobs.status().unwrap().paused);
            jobs.finish(1);
        }
    }

    #[test]
    fn cancel_clears_paused_state_and_is_idempotent() {
        let jobs = JobManager::new();
        let plan = jobs
            .reserve_job(1, CacheJobMode::Embed, None, || {
                Some(PathBuf::from("/tmp/a"))
            })
            .unwrap();
        assert!(jobs.pause());
        assert!(jobs.cancel());
        assert!(plan.cancel.load(Ordering::SeqCst));
        assert!(!plan.pause.load(Ordering::SeqCst));
        assert!(!jobs.is_paused());
        assert!(jobs.status().is_some_and(|job| !job.paused));

        jobs.finish(1);
        assert!(jobs.status().is_none());
        assert!(!jobs.pause());
        assert!(!jobs.resume());
        assert!(!jobs.cancel());
    }

    #[test]
    fn root_removal_blocks_concurrent_start_until_root_is_gone() {
        let jobs = Arc::new(JobManager::new());
        let removed = Arc::new(AtomicBool::new(false));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();

        let jobs_remove = jobs.clone();
        let removed_remove = removed.clone();
        let remove_handle = std::thread::spawn(move || {
            jobs_remove.remove_root_atomic(1, || {
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                removed_remove.store(true, Ordering::SeqCst);
                Ok::<(), AppError>(())
            })
        });
        entered_rx.recv().unwrap();

        let jobs_start = jobs.clone();
        let removed_start = removed.clone();
        let (start_tx, start_rx) = mpsc::channel();
        let start_handle = std::thread::spawn(move || {
            let ok = jobs_start
                .reserve_job(1, CacheJobMode::Update, None, || {
                    if removed_start.load(Ordering::SeqCst) {
                        None
                    } else {
                        Some(PathBuf::from("/tmp/a"))
                    }
                })
                .is_ok();
            start_tx.send(ok).unwrap();
        });

        // 移除流程尚未完成时，新任务启动必须被阻塞，不能与移除交错
        assert!(start_rx.recv_timeout(Duration::from_millis(80)).is_err());
        release_tx.send(()).unwrap();
        remove_handle.join().unwrap().unwrap();
        assert!(!start_rx.recv_timeout(Duration::from_secs(2)).unwrap());
        start_handle.join().unwrap();
        assert!(jobs.status().is_none());
    }
}
