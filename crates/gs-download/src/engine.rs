use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use gs_domain::{DomainError, DomainResult, DownloadState, DownloadTaskInfo};
use gs_forge::{HttpContext, MirrorService};
use gs_store::Database;
use reqwest::StatusCode;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{broadcast, mpsc, watch, Mutex, Notify, RwLock};

use crate::parts::{
    manifest_file_path, part_file_path, sanitize_filename, ChunkRange, PartsManifest,
};
use crate::sha::{find_in_checksums, normalize_expected_sha256, sha256_file};

#[derive(Debug, Clone)]
pub struct NewDownloadRequest {
    pub repo_id: i64,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub full_name: String,
    pub asset_id: i64,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub expected_sha256: Option<String>,
    pub checksum_urls: Vec<String>,
    pub dest_dir: Option<String>,
    pub install_on_complete: bool,
    pub silent_install: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadProgressEvent {
    pub task_id: String,
    pub info: DownloadTaskInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlCmd {
    Resume,
    Pause,
    Cancel,
}

#[derive(Debug, Clone)]
struct DownloadRuntimeConfig {
    connections_per_download: usize,
    concurrent_downloads: u32,
    mirror_id: String,
    verify_sha256: bool,
}

struct TaskHandle {
    info: Mutex<DownloadTaskInfo>,
    cmd_tx: watch::Sender<ControlCmd>,
    running: std::sync::atomic::AtomicBool,
}

struct ConcurrencyGate {
    limit: AtomicU32,
    running: std::sync::Mutex<u32>,
    notify: Notify,
}

struct GatePermit<'a> {
    gate: &'a ConcurrencyGate,
}

impl Drop for GatePermit<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.gate.running.lock() {
            *guard = guard.saturating_sub(1);
        }
        self.gate.notify.notify_waiters();
    }
}

impl ConcurrencyGate {
    fn new(limit: u32) -> Self {
        Self {
            limit: AtomicU32::new(limit.max(1)),
            running: std::sync::Mutex::new(0),
            notify: Notify::new(),
        }
    }

    fn set_limit(&self, limit: u32) {
        self.limit.store(limit.max(1), Ordering::Relaxed);
        self.notify.notify_waiters();
    }

    async fn acquire<'a>(
        &'a self,
        control: &mut watch::Receiver<ControlCmd>,
    ) -> Result<GatePermit<'a>, ControlCmd> {
        loop {
            {
                let mut g = self.running.lock().unwrap_or_else(|p| p.into_inner());
                if *g < self.limit.load(Ordering::Relaxed) {
                    *g += 1;
                    return Ok(GatePermit { gate: self });
                }
            }
            tokio::select! {
                _ = self.notify.notified() => {}
                r = control.changed() => {
                    if r.is_err() {
                        return Err(ControlCmd::Cancel);
                    }
                    let cmd = *control.borrow();
                    if cmd != ControlCmd::Resume {
                        return Err(cmd);
                    }
                }
            }
        }
    }
}

pub struct DownloadManager {
    http: Arc<HttpContext>,
    mirrors: Arc<MirrorService>,
    db: Database,
    handles: RwLock<HashMap<String, Arc<TaskHandle>>>,
    events_tx: broadcast::Sender<DownloadProgressEvent>,
    completed_tx: mpsc::UnboundedSender<String>,
    pub completed_rx: Mutex<mpsc::UnboundedReceiver<String>>,
    config: RwLock<DownloadRuntimeConfig>,
    gate: Arc<ConcurrencyGate>,
}

#[derive(Debug, Clone)]
enum WorkerStop {
    Pause,
    Cancel,
    Error(DomainError),
}

impl DownloadManager {
    pub fn new(
        http: Arc<HttpContext>,
        mirrors: Arc<MirrorService>,
        db: Database,
        concurrent_downloads: u32,
        connections_per_download: u32,
        mirror_id: String,
        verify_sha256: bool,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(2048);
        let (completed_tx, completed_rx) = mpsc::unbounded_channel();
        Self {
            http,
            mirrors,
            db,
            handles: RwLock::new(HashMap::new()),
            events_tx,
            completed_tx,
            completed_rx: Mutex::new(completed_rx),
            config: RwLock::new(DownloadRuntimeConfig {
                connections_per_download: connections_per_download.clamp(1, 256) as usize,
                concurrent_downloads: concurrent_downloads.max(1),
                mirror_id,
                verify_sha256,
            }),
            gate: Arc::new(ConcurrencyGate::new(concurrent_downloads.max(1))),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DownloadProgressEvent> {
        self.events_tx.subscribe()
    }

    pub async fn update_config(
        &self,
        concurrent_downloads: u32,
        connections_per_download: u32,
        mirror_id: &str,
        verify_sha256: bool,
    ) {
        self.gate.set_limit(concurrent_downloads.max(1));
        let mut cfg = self.config.write().await;
        cfg.concurrent_downloads = concurrent_downloads.max(1);
        cfg.connections_per_download = connections_per_download.clamp(1, 256) as usize;
        cfg.mirror_id = mirror_id.to_string();
        cfg.verify_sha256 = verify_sha256;
    }

    pub async fn init_restore(&self) {
        if let Ok(tasks) = self.db.list_download_tasks().await {
            let mut map = self.handles.write().await;
            for mut t in tasks {
                if t.status.is_active() {
                    // Interrupted by previous shutdown -> resumable Paused
                    t.status = DownloadState::Paused;
                    t.speed_bps = 0.0;
                    let _ = self.db.upsert_download_task(&t).await;
                }
                let (cmd_tx, _) = watch::channel(ControlCmd::Pause);
                map.insert(
                    t.id.clone(),
                    Arc::new(TaskHandle {
                        info: Mutex::new(t),
                        cmd_tx,
                        running: std::sync::atomic::AtomicBool::new(false),
                    }),
                );
            }
        }
    }

    pub async fn list_tasks(&self) -> Vec<DownloadTaskInfo> {
        let map = self.handles.read().await;
        let mut out = Vec::with_capacity(map.len());
        for h in map.values() {
            out.push(h.info.lock().await.clone());
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        out
    }

    pub async fn get_task(&self, id: &str) -> Option<DownloadTaskInfo> {
        let handle = {
            let guard = self.handles.read().await;
            guard.get(id).cloned()
        }?;
        let cloned = handle.info.lock().await.clone();
        Some(cloned)
    }

    pub async fn active_count(&self) -> usize {
        let map = self.handles.read().await;
        let mut n = 0;
        for h in map.values() {
            if h.info.lock().await.status.is_active() {
                n += 1;
            }
        }
        n
    }

    pub async fn enqueue(
        self: Arc<Self>,
        req: NewDownloadRequest,
        auto_start: bool,
    ) -> DomainResult<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let dir = match req.dest_dir.filter(|d| !d.trim().is_empty()) {
            Some(d) => PathBuf::from(d),
            None => {
                let tweaks = self.db.get_tweaks().await.unwrap_or_default();
                PathBuf::from(tweaks.download_dir)
            }
        };
        let _ = tokio::fs::create_dir_all(&dir).await;
        let filename = sanitize_filename(&req.asset_name);
        let file_path = dir.join(&filename);

        // Avoid clobbering an unrelated existing file from an older different-size download
        let final_path = if file_path.exists() {
            let existing_size = tokio::fs::metadata(&file_path)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            if req.asset_size > 0 && existing_size != req.asset_size {
                let stem = file_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".into());
                let ext = file_path
                    .extension()
                    .map(|s| format!(".{}", s.to_string_lossy()))
                    .unwrap_or_default();
                dir.join(format!("{stem} ({}){ext}", &id[..4]))
            } else {
                file_path
            }
        } else {
            file_path
        };

        let now = Utc::now().to_rfc3339();
        let info = DownloadTaskInfo {
            id: id.clone(),
            repo_id: req.repo_id,
            host: req.host,
            owner: req.owner,
            repo: req.repo,
            full_name: req.full_name,
            asset_id: req.asset_id,
            asset_name: filename,
            asset_url: req.asset_url,
            asset_size: req.asset_size,
            downloaded_bytes: 0,
            status: if auto_start {
                DownloadState::Queued
            } else {
                DownloadState::Paused
            },
            speed_bps: 0.0,
            file_path: final_path.to_string_lossy().to_string(),
            expected_sha256: req
                .expected_sha256
                .as_deref()
                .and_then(normalize_expected_sha256),
            install_on_complete: req.install_on_complete,
            silent_install: req.silent_install,
            created_at: now.clone(),
            updated_at: now,
            error: None,
            mirror_used: String::new(),
        };

        let (cmd_tx, _cmd_rx) = watch::channel(if auto_start {
            ControlCmd::Resume
        } else {
            ControlCmd::Pause
        });
        let handle = Arc::new(TaskHandle {
            info: Mutex::new(info.clone()),
            cmd_tx,
            running: std::sync::atomic::AtomicBool::new(false),
        });
        self.handles.write().await.insert(id.clone(), handle);
        self.db.upsert_download_task(&info).await?;
        self.emit(&info).await;

        // Stash checksum URLs in kv for checksum lookup during verification
        if !req.checksum_urls.is_empty() {
            let key = format!("checksum_urls_{id}");
            if let Ok(val) = serde_json::to_string(&req.checksum_urls) {
                let _ = self.db.set_kv(&key, &val).await;
            }
        }

        if auto_start {
            self.spawn_worker(id.clone());
        }
        Ok(id)
    }

    fn spawn_worker(self: &Arc<Self>, id: String) {
        let this = self.clone();
        tokio::spawn(async move {
            this.start_worker_guarded(id).await;
        });
    }

    async fn start_worker_guarded(self: Arc<Self>, id: String) {
        let handle = {
            let map = self.handles.read().await;
            map.get(&id).cloned()
        };
        let Some(handle) = handle else { return };
        if handle.running.swap(true, Ordering::SeqCst) {
            return;
        }

        let cmd_rx = handle.cmd_tx.subscribe();
        self.run_task(&id, handle.clone(), cmd_rx).await;
        handle.running.store(false, Ordering::SeqCst);

        let final_info = handle.info.lock().await.clone();
        let _ = self.db.upsert_download_task(&final_info).await;
        self.emit(&final_info).await;

        if final_info.status == DownloadState::Completed && final_info.install_on_complete {
            let _ = self.completed_tx.send(id);
        }
    }

    pub async fn pause(&self, id: &str) {
        if let Some(h) = self.handles.read().await.get(id).cloned() {
            let _ = h.cmd_tx.send_replace(ControlCmd::Pause);
            if !h.running.load(Ordering::SeqCst) {
                let mut info = h.info.lock().await;
                info.status = DownloadState::Paused;
                info.speed_bps = 0.0;
                info.updated_at = Utc::now().to_rfc3339();
                let snap = info.clone();
                drop(info);
                let _ = self.db.upsert_download_task(&snap).await;
                self.emit(&snap).await;
            }
        }
    }

    pub async fn resume(self: Arc<Self>, id: &str) {
        let h = self.handles.read().await.get(id).cloned();
        if let Some(h) = h {
            let _ = h.cmd_tx.send_replace(ControlCmd::Resume);
            {
                let mut info = h.info.lock().await;
                if !h.running.load(Ordering::SeqCst) {
                    info.status = DownloadState::Queued;
                    info.error = None;
                    let snap = info.clone();
                    drop(info);
                    let _ = self.db.upsert_download_task(&snap).await;
                    self.emit(&snap).await;
                }
            }
            self.spawn_worker(id.to_string());
        }
    }

    pub async fn cancel(&self, id: &str) {
        if let Some(h) = self.handles.read().await.get(id).cloned() {
            let _ = h.cmd_tx.send_replace(ControlCmd::Cancel);
            if !h.running.load(Ordering::SeqCst) {
                let mut info = h.info.lock().await;
                info.status = DownloadState::Cancelled;
                info.speed_bps = 0.0;
                let snap = info.clone();
                drop(info);
                let _ = self.db.upsert_download_task(&snap).await;
                self.emit(&snap).await;
            }
        }
    }

    pub async fn remove(&self, id: &str, delete_files: bool) {
        self.cancel(id).await;
        let removed = self.handles.write().await.remove(id);
        if let Some(h) = removed {
            let info = h.info.lock().await.clone();
            if delete_files {
                let _ = tokio::fs::remove_file(&info.file_path).await;
                let p = PathBuf::from(&info.file_path);
                let _ = tokio::fs::remove_file(part_file_path(&p)).await;
                let _ = tokio::fs::remove_file(manifest_file_path(&p)).await;
            }
        }
        let _ = self.db.remove_download_task(id).await;
        let _ = self.db.set_kv(&format!("checksum_urls_{id}"), "[]").await;
    }

    pub async fn clear_finished(&self) {
        let ids: Vec<String> = {
            let map = self.handles.read().await;
            let mut v = Vec::new();
            for (id, h) in map.iter() {
                let s = h.info.lock().await.status;
                if matches!(s, DownloadState::Completed | DownloadState::Cancelled) {
                    v.push(id.clone());
                }
            }
            v
        };
        for id in ids {
            self.handles.write().await.remove(&id);
        }
        let _ = self.db.clear_finished_downloads().await;
    }

    async fn emit(&self, info: &DownloadTaskInfo) {
        let _ = self.events_tx.send(DownloadProgressEvent {
            task_id: info.id.clone(),
            info: info.clone(),
        });
    }

    async fn run_task(
        &self,
        id: &str,
        handle: Arc<TaskHandle>,
        mut cmd_rx: watch::Receiver<ControlCmd>,
    ) {
        // Mark Running after passing concurrency gate
        let permit = self.gate.acquire(&mut cmd_rx).await;
        let _permit = match permit {
            Ok(p) => p,
            Err(cmd) => {
                let mut info = handle.info.lock().await;
                info.status = match cmd {
                    ControlCmd::Cancel => DownloadState::Cancelled,
                    _ => DownloadState::Paused,
                };
                self.emit(&info).await;
                return;
            }
        };

        {
            let mut info = handle.info.lock().await;
            info.status = DownloadState::Running;
            info.error = None;
            info.updated_at = Utc::now().to_rfc3339();
            let snap = info.clone();
            drop(info);
            let _ = self.db.upsert_download_task(&snap).await;
            self.emit(&snap).await;
        }

        let result = self.download_inner(id, &handle, &mut cmd_rx).await;

        let mut info = handle.info.lock().await;
        info.speed_bps = 0.0;
        info.updated_at = Utc::now().to_rfc3339();
        match result {
            Ok(final_path) => {
                info.status = DownloadState::Completed;
                info.file_path = final_path.to_string_lossy().to_string();
                if info.asset_size > 0 {
                    info.downloaded_bytes = info.asset_size;
                }
            }
            Err(WorkerStop::Pause) => {
                info.status = DownloadState::Paused;
            }
            Err(WorkerStop::Cancel) => {
                info.status = DownloadState::Cancelled;
            }
            Err(WorkerStop::Error(e)) => {
                info.status = DownloadState::Failed;
                info.error = Some(e.kind_key().to_string());
            }
        }
        let snap = info.clone();
        drop(info);
        let _ = self.db.upsert_download_task(&snap).await;
        self.emit(&snap).await;
    }

    async fn download_inner(
        &self,
        task_id: &str,
        handle: &Arc<TaskHandle>,
        cmd_rx: &mut watch::Receiver<ControlCmd>,
    ) -> Result<PathBuf, WorkerStop> {
        let (asset_url, expected_name, asset_size, mut expected_sha) = {
            let info = handle.info.lock().await;
            (
                info.asset_url.clone(),
                info.asset_name.clone(),
                info.asset_size,
                info.expected_sha256.clone(),
            )
        };
        let cfg = self.config.read().await.clone();

        let candidates = self
            .mirrors
            .candidate_urls(&asset_url, &cfg.mirror_id)
            .await;
        let client = HttpContext::build_download_client(&self.http.proxy.read().unwrap())
            .map_err(WorkerStop::Error)?;

        // Probe candidates until one answers
        let mut probed: Option<ProbeResult> = None;
        let mut last_err = DomainError::MirrorUnavailable;
        for (mirror_id, url, is_direct) in &candidates {
            if check_control(cmd_rx).is_err() {
                return Err(WorkerStop::Pause);
            }
            let mut probe_rx = cmd_rx.clone();
            match probe_url(&client, url, &mut probe_rx).await {
                Ok(p) => {
                    let mut p = p;
                    p.mirror_id = mirror_id.clone();
                    p.is_direct = *is_direct;
                    probed = Some(p);
                    break;
                }
                Err(e) => {
                    last_err = e;
                }
            }
        }
        let Some(probe) = probed else {
            return Err(WorkerStop::Error(
                if matches!(last_err, DomainError::Cancelled) {
                    DomainError::Cancelled
                } else {
                    DomainError::MirrorUnavailable
                },
            ));
        };

        {
            let mut info = handle.info.lock().await;
            info.mirror_used = probe.mirror_id.clone();
            if probe.total_size > 0 {
                info.asset_size = probe.total_size;
            }
            drop(info);
        }

        let final_path = PathBuf::from(handle.info.lock().await.file_path.clone());
        let part_path = part_file_path(&final_path);
        let manifest_path = manifest_file_path(&final_path);
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| WorkerStop::Error(DomainError::Storage(e.to_string())))?;
        }

        let total_size = if probe.total_size > 0 {
            probe.total_size
        } else {
            asset_size
        };
        let use_ranges = probe.ranges_supported && total_size > 0;

        // Build or restore manifest
        let mut manifest = if use_ranges {
            if let Some(existing) = PartsManifest::load(&manifest_path) {
                if existing.total_size == total_size
                    && tokio::fs::metadata(&part_path)
                        .await
                        .map(|m| m.len())
                        .unwrap_or(0)
                        >= total_size
                {
                    existing
                } else {
                    PartsManifest::from_size(total_size, cfg.connections_per_download)
                }
            } else {
                PartsManifest::from_size(total_size, cfg.connections_per_download)
            }
        } else {
            let existing_bytes = tokio::fs::metadata(&part_path)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            let mut m = PartsManifest::from_size(total_size, 1);
            m.chunks = vec![ChunkRange {
                start: 0,
                end: total_size.saturating_sub(1).max(0),
                downloaded: if total_size > 0 {
                    existing_bytes.min(total_size)
                } else {
                    existing_bytes
                },
            }];
            m
        };
        manifest.total_size = total_size;
        manifest.url = asset_url.clone();
        manifest.file_name = expected_name.clone();

        // Preallocate partial file
        if use_ranges {
            match std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&part_path)
            {
                Ok(f) => {
                    let cur_len = f.metadata().map(|m| m.len()).unwrap_or(0);
                    if cur_len < total_size {
                        let _ = f.set_len(total_size);
                    }
                }
                Err(e) => return Err(WorkerStop::Error(DomainError::Storage(e.to_string()))),
            }
        }

        // If everything is already done on disk (e.g. resume right before verify), skip to verification
        let already_done = manifest.chunks.iter().all(|c| c.is_done()) && total_size > 0;
        if !already_done {
            let downloaded_atomics: Arc<Vec<AtomicU64>> = Arc::new(
                manifest
                    .chunks
                    .iter()
                    .map(|c| AtomicU64::new(c.downloaded))
                    .collect(),
            );
            let total_progress = Arc::new(AtomicU64::new(manifest.downloaded_total()));
            let pause_flag = Arc::new(std::sync::atomic::AtomicU8::new(0)); // 0 run, 1 pause, 2 cancel
            let chunk_indices: Arc<Vec<AtomicU64>> = Arc::new(
                (0..manifest.chunks.len())
                    .map(|_| AtomicU64::new(0))
                    .collect(),
            );

            let mut join_set = tokio::task::JoinSet::new();
            for (idx, chunk) in manifest.chunks.iter().cloned().enumerate() {
                let worker_part = part_path.clone();
                let worker_dl = downloaded_atomics.clone();
                let worker_total = total_progress.clone();
                let worker_flag = pause_flag.clone();
                let worker_chunk_idx = chunk_indices.clone();
                let worker_client = client.clone();
                let worker_cmd = cmd_rx.clone();
                let worker_urls = build_worker_urls(&probe, &asset_url, &candidates, use_ranges);
                let worker_ranges = use_ranges;
                let worker_total_size = total_size;

                join_set.spawn(async move {
                    worker_download_chunk(
                        idx,
                        chunk,
                        worker_total_size,
                        worker_ranges,
                        worker_part,
                        worker_dl,
                        worker_total,
                        worker_flag,
                        worker_chunk_idx,
                        worker_urls,
                        worker_client,
                        worker_cmd,
                    )
                    .await
                });
            }

            // Progress ticker + DB persistence + pause/cancel propagation to workers
            let mut ticker = tokio::time::interval(Duration::from_millis(600));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut last_bytes = handle
                .info
                .lock()
                .await
                .downloaded_bytes
                .max(manifest.downloaded_total());
            let mut last_time = Instant::now();
            let mut last_manifest_save = Instant::now();
            let mut last_db_save = Instant::now();
            let mut smoothed_speed = 0.0f64;
            let mut workers_alive = manifest.chunks.len();
            let mut first_error: Option<WorkerStop> = None;

            loop {
                tokio::select! {
                    maybe = join_set.join_next(), if workers_alive > 0 => {
                        workers_alive = workers_alive.saturating_sub(1);
                        match maybe {
                            Some(Ok(Ok(()))) => {}
                            Some(Ok(Err(stop))) => {
                                if first_error.is_none() {
                                    first_error = Some(stop);
                                }
                            }
                            Some(Err(join_err)) => {
                                if first_error.is_none() {
                                    first_error = Some(WorkerStop::Error(DomainError::Network(join_err.to_string())));
                                }
                            }
                            None => { workers_alive = 0; }
                        }
                        if first_error.is_some() {
                            // Tell remaining workers to abort promptly
                            pause_flag.store(2, Ordering::SeqCst);
                            let _ = first_error;
                        }
                    }
                    _ = ticker.tick() => {
                        // Check control signal from UI
                        let cur_cmd = *cmd_rx.borrow();
                        if cur_cmd == ControlCmd::Pause {
                            pause_flag.store(1, Ordering::SeqCst);
                        } else if cur_cmd == ControlCmd::Cancel {
                            pause_flag.store(2, Ordering::SeqCst);
                        }

                        let cur_total = total_progress.load(Ordering::Relaxed);
                        let now = Instant::now();
                        let dt = now.duration_since(last_time).as_secs_f64().max(0.001);
                        let inst_speed = cur_total.saturating_sub(last_bytes) as f64 / dt;
                        smoothed_speed = if last_bytes > cur_total {
                            0.0
                        } else {
                            smoothed_speed * 0.4 + inst_speed * 0.6
                        };
                        last_bytes = cur_total;
                        last_time = now;

                        {
                            let mut info = handle.info.lock().await;
                            info.downloaded_bytes = cur_total;
                            info.speed_bps = smoothed_speed.max(0.0);
                            info.updated_at = Utc::now().to_rfc3339();
                            self.emit(&info).await;
                        }

                        if last_manifest_save.elapsed() >= Duration::from_millis(1800) {
                            last_manifest_save = Instant::now();
                            for (i, atom) in downloaded_atomics.iter().enumerate() {
                                manifest.chunks[i].downloaded = atom.load(Ordering::Relaxed);
                            }
                            let m_clone = manifest.clone();
                            let mp = manifest_path.clone();
                            tokio::task::spawn_blocking(move || m_clone.save(&mp)).await.ok();
                        }

                        if last_db_save.elapsed() >= Duration::from_secs(5) {
                            last_db_save = Instant::now();
                            let snap = handle.info.lock().await.clone();
                            let _ = self.db.upsert_download_task(&snap).await;
                        }

                        if workers_alive == 0 {
                            break;
                        }
                    }
                }

                if workers_alive == 0 {
                    break;
                }
            }

            // Drain remaining join_set items quickly
            while join_set.join_next().await.is_some() {}

            // Persist exact final chunk offsets to manifest
            for (i, atom) in downloaded_atomics.iter().enumerate() {
                manifest.chunks[i].downloaded = atom.load(Ordering::Relaxed);
            }
            manifest.save(&manifest_path);

            let cmd_now = *cmd_rx.borrow();
            let flag_now = pause_flag.load(Ordering::SeqCst);
            if cmd_now == ControlCmd::Cancel || flag_now == 2 && first_error.is_none() {
                return Err(WorkerStop::Cancel);
            }
            if cmd_now == ControlCmd::Pause || flag_now == 1 {
                // Return Paused only if error wasn't a real failure
                if first_error.is_none() || matches!(first_error, Some(WorkerStop::Pause)) {
                    return Err(WorkerStop::Pause);
                }
            }
            if let Some(err) = first_error {
                return match err {
                    WorkerStop::Pause => Err(WorkerStop::Pause),
                    WorkerStop::Cancel => Err(WorkerStop::Cancel),
                    WorkerStop::Error(e) => Err(WorkerStop::Error(e)),
                };
            }
        }

        // Flush file writes before hashing/moving
        {
            if let Ok(f) = tokio::fs::OpenOptions::new()
                .write(true)
                .open(&part_path)
                .await
            {
                let _ = f.sync_all().await;
            }
        }

        // SHA-256 verification
        {
            let mut info = handle.info.lock().await;
            info.status = DownloadState::Verifying;
            self.emit(&info).await;
        }

        // Resolve expected sha256 (from asset digest, or remote checksum files)
        if expected_sha.is_none() && cfg.verify_sha256 {
            let checksum_urls: Vec<String> = self
                .db
                .get_kv(&format!("checksum_urls_{task_id}"))
                .await
                .ok()
                .flatten()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            for cu in checksum_urls {
                if let Some(hash) =
                    fetch_checksum_for(&client, &self.mirrors, &cu, &cfg.mirror_id, &expected_name)
                        .await
                {
                    expected_sha = Some(hash);
                    break;
                }
            }
        }

        if let Some(exp) = &expected_sha {
            let part_clone = part_path.clone();
            let actual = sha256_file(&part_clone).await.map_err(WorkerStop::Error)?;
            if !actual.eq_ignore_ascii_case(exp) {
                let _ = tokio::fs::remove_file(&part_path).await;
                PartsManifest::remove(&manifest_path);
                return Err(WorkerStop::Error(DomainError::ChecksumMismatch {
                    expected: exp.clone(),
                    actual,
                }));
            }
            handle.info.lock().await.expected_sha256 = Some(exp.clone());
        }

        // Atomic move to final destination
        if tokio::fs::metadata(&final_path).await.is_ok() {
            let _ = tokio::fs::remove_file(&final_path).await;
        }
        if let Err(e) = tokio::fs::rename(&part_path, &final_path).await {
            // Cross-device or rename fallback
            tokio::fs::copy(&part_path, &final_path)
                .await
                .map_err(|ce| WorkerStop::Error(DomainError::Storage(ce.to_string())))?;
            let _ = tokio::fs::remove_file(&part_path).await;
            let _ = e;
        }
        PartsManifest::remove(&manifest_path);
        let _ = self
            .db
            .set_kv(&format!("checksum_urls_{task_id}"), "[]")
            .await;

        Ok(final_path)
    }
}

fn check_control(cmd_rx: &watch::Receiver<ControlCmd>) -> Result<(), WorkerStop> {
    let cmd = *cmd_rx.borrow();
    match cmd {
        ControlCmd::Resume => Ok(()),
        ControlCmd::Pause => Err(WorkerStop::Pause),
        ControlCmd::Cancel => Err(WorkerStop::Cancel),
    }
}

struct ProbeResult {
    mirror_id: String,
    url: String,
    resolved_url: String,
    total_size: u64,
    ranges_supported: bool,
    is_direct: bool,
}

fn parse_content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let raw = headers.get("content-range")?.to_str().ok()?;
    let (_, total) = raw.split_once('/')?;
    if total.trim() == "*" {
        return None;
    }
    total.trim().parse::<u64>().ok()
}

async fn probe_url(
    client: &reqwest::Client,
    url: &str,
    cmd_rx: &mut watch::Receiver<ControlCmd>,
) -> DomainResult<ProbeResult> {
    let req = client.get(url).header("Range", "bytes=0-0");
    let fut = req.send();
    let res = tokio::select! {
        r = fut => r,
        _ = cmd_rx.changed() => return Err(DomainError::Cancelled),
    };
    let resp = res.map_err(|e| {
        if e.is_timeout() {
            DomainError::Timeout
        } else {
            DomainError::Network(e.to_string())
        }
    })?;
    let status = resp.status();
    if !status.is_success() {
        return Err(DomainError::Api {
            code: format!("http_{}", status.as_u16()),
            message: None,
        });
    }
    let resolved_url = resp.url().to_string();
    let ranges_supported = status == StatusCode::PARTIAL_CONTENT
        || resp
            .headers()
            .get("accept-ranges")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.contains("bytes"))
            .unwrap_or(false);
    let total_size = parse_content_range_total(resp.headers())
        .or_else(|| {
            if status == StatusCode::OK {
                resp.content_length()
            } else {
                None
            }
        })
        .unwrap_or(0);
    drop(resp);
    Ok(ProbeResult {
        mirror_id: String::new(),
        url: url.to_string(),
        resolved_url,
        total_size,
        ranges_supported: ranges_supported && total_size > 0,
        is_direct: true,
    })
}

fn build_worker_urls(
    probe: &ProbeResult,
    original_url: &str,
    candidates: &[(String, String, bool)],
    use_ranges: bool,
) -> Vec<String> {
    let mut urls = Vec::new();
    if probe.is_direct {
        urls.push(probe.url.clone());
    } else {
        // Prefer resolved CDN URL first for speed, mirror URL as fallback
        if !probe.resolved_url.is_empty() {
            urls.push(probe.resolved_url.clone());
        }
        urls.push(probe.url.clone());
    }
    for (_, u, is_direct) in candidates {
        if *is_direct || !use_ranges {
            urls.push(u.clone());
        } else {
            urls.push(u.clone());
        }
    }
    urls.push(original_url.to_string());
    urls.dedup();
    urls
}

#[allow(clippy::too_many_arguments)]
async fn worker_download_chunk(
    idx: usize,
    chunk: ChunkRange,
    total_size: u64,
    use_ranges: bool,
    part_path: PathBuf,
    downloaded_atomics: Arc<Vec<AtomicU64>>,
    total_progress: Arc<AtomicU64>,
    pause_flag: Arc<std::sync::atomic::AtomicU8>,
    _chunk_indices: Arc<Vec<AtomicU64>>,
    urls: Vec<String>,
    client: reqwest::Client,
    mut cmd_rx: watch::Receiver<ControlCmd>,
) -> Result<(), WorkerStop> {
    let mut retries = 0u32;
    let mut url_idx = 0usize;

    if chunk.is_done() {
        return Ok(());
    }

    loop {
        let flag = pause_flag.load(Ordering::SeqCst);
        if flag == 2 || *cmd_rx.borrow() == ControlCmd::Cancel {
            return Err(WorkerStop::Cancel);
        }
        if flag == 1 || *cmd_rx.borrow() == ControlCmd::Pause {
            return Err(WorkerStop::Pause);
        }

        let cur_dl = downloaded_atomics[idx].load(Ordering::Relaxed);
        let mut write_offset = chunk.start + cur_dl;
        if (use_ranges && write_offset > chunk.end)
            || (!use_ranges && total_size > 0 && cur_dl >= total_size)
        {
            return Ok(());
        }

        let url = urls[url_idx % urls.len()].clone();
        url_idx += 1;

        let mut req = client.get(&url);
        if use_ranges {
            req = req.header("Range", format!("bytes={write_offset}-{}", chunk.end));
        } else if write_offset > 0 {
            req = req.header("Range", format!("bytes={write_offset}-"));
        }

        let mut file = match tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&part_path)
            .await
        {
            Ok(f) => f,
            Err(e) => return Err(WorkerStop::Error(DomainError::Storage(e.to_string()))),
        };

        let send_res = tokio::select! {
            r = req.send() => r,
            _ = cmd_rx.changed() => {
                let c = *cmd_rx.borrow();
                return Err(if c == ControlCmd::Pause { WorkerStop::Pause } else { WorkerStop::Cancel });
            }
        };

        let resp = match send_res {
            Ok(r) => r,
            Err(e) => {
                retries += 1;
                if retries > 6 {
                    return Err(WorkerStop::Error(if e.is_timeout() {
                        DomainError::Timeout
                    } else {
                        DomainError::Network(e.to_string())
                    }));
                }
                sleep_with_control(
                    Duration::from_millis(600 * retries as u64),
                    &mut cmd_rx,
                    &pause_flag,
                )
                .await?;
                continue;
            }
        };

        let status = resp.status();
        if status.as_u16() == 416 {
            if use_ranges && cur_dl >= chunk.length() {
                return Ok(());
            }
            downloaded_atomics[idx].store(0, Ordering::Relaxed);
            total_progress.fetch_sub(cur_dl, Ordering::Relaxed);
            continue;
        }

        if !status.is_success() {
            retries += 1;
            if retries > 6 {
                return Err(WorkerStop::Error(DomainError::Api {
                    code: format!("http_{}", status.as_u16()),
                    message: None,
                }));
            }
            sleep_with_control(
                Duration::from_millis(700 * retries as u64),
                &mut cmd_rx,
                &pause_flag,
            )
            .await?;
            continue;
        }

        let restart_chunk = status == StatusCode::OK && write_offset > chunk.start;
        if restart_chunk {
            if !use_ranges {
                if let Ok(std_file) = std::fs::OpenOptions::new().write(true).open(&part_path) {
                    let _ = std_file.set_len(0);
                }
            }
            total_progress.fetch_sub(cur_dl, Ordering::Relaxed);
            downloaded_atomics[idx].store(0, Ordering::Relaxed);
            write_offset = chunk.start;
        }
        if file
            .seek(std::io::SeekFrom::Start(write_offset))
            .await
            .is_err()
        {
            return Err(WorkerStop::Error(DomainError::Storage(
                "seek failed".into(),
            )));
        }

        let mut stream = resp.bytes_stream();
        let mut stream_failed = false;
        loop {
            let flag_now = pause_flag.load(Ordering::SeqCst);
            if flag_now != 0 {
                let cmd_now = *cmd_rx.borrow();
                let is_pause = flag_now == 1 || cmd_now == ControlCmd::Pause;
                drop(stream);
                return Err(if is_pause {
                    WorkerStop::Pause
                } else {
                    WorkerStop::Cancel
                });
            }

            let next = tokio::select! {
                n = tokio::time::timeout(Duration::from_secs(45), futures::StreamExt::next(&mut stream)) => n,
                _ = cmd_rx.changed() => {
                    let c = *cmd_rx.borrow();
                    return Err(if c == ControlCmd::Pause { WorkerStop::Pause } else { WorkerStop::Cancel });
                }
            };

            match next {
                Ok(Some(Ok(bytes))) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    if file.write_all(&bytes).await.is_err() {
                        return Err(WorkerStop::Error(DomainError::Storage(
                            "write failed".into(),
                        )));
                    }
                    write_offset += bytes.len() as u64;
                    downloaded_atomics[idx].fetch_add(bytes.len() as u64, Ordering::Relaxed);
                    total_progress.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                    if use_ranges && write_offset > chunk.end {
                        break;
                    }
                }
                Ok(Some(Err(_))) => {
                    stream_failed = true;
                    break;
                }
                Ok(None) => {
                    let done = downloaded_atomics[idx].load(Ordering::Relaxed);
                    if use_ranges {
                        if chunk.start + done <= chunk.end {
                            stream_failed = true;
                        }
                    } else if total_size > 0 && done < total_size {
                        stream_failed = true;
                    }
                    break;
                }
                Err(_) => {
                    stream_failed = true;
                    break;
                }
            }
        }

        drop(file);
        if !stream_failed {
            return Ok(());
        }

        retries += 1;
        if retries > 8 {
            return Err(WorkerStop::Error(DomainError::Network(format!(
                "chunk {idx} failed repeatedly"
            ))));
        }
        sleep_with_control(
            Duration::from_millis(500 * retries as u64),
            &mut cmd_rx,
            &pause_flag,
        )
        .await?;
    }
}

async fn sleep_with_control(
    dur: Duration,
    cmd_rx: &mut watch::Receiver<ControlCmd>,
    pause_flag: &Arc<std::sync::atomic::AtomicU8>,
) -> Result<(), WorkerStop> {
    tokio::select! {
        _ = tokio::time::sleep(dur) => {}
        _ = cmd_rx.changed() => {}
    }
    let flag = pause_flag.load(Ordering::SeqCst);
    let cmd = *cmd_rx.borrow();
    if flag == 2 || cmd == ControlCmd::Cancel {
        return Err(WorkerStop::Cancel);
    }
    if flag == 1 || cmd == ControlCmd::Pause {
        return Err(WorkerStop::Pause);
    }
    Ok(())
}

async fn fetch_checksum_for(
    client: &reqwest::Client,
    mirrors: &MirrorService,
    checksum_url: &str,
    mirror_id: &str,
    asset_name: &str,
) -> Option<String> {
    let candidates = mirrors.candidate_urls(checksum_url, mirror_id).await;
    for (_, url, _) in candidates {
        let res = tokio::time::timeout(Duration::from_secs(10), client.get(&url).send()).await;
        if let Ok(Ok(resp)) = res {
            if resp.status().is_success() {
                if let Ok(text) = tokio::time::timeout(Duration::from_secs(10), resp.text()).await {
                    if let Ok(text) = text {
                        if checksum_url.to_lowercase().ends_with(".sha256") {
                            if let Some(h) = normalize_expected_sha256(&text) {
                                return Some(h);
                            }
                        }
                        if let Some(h) = find_in_checksums(&text, asset_name) {
                            return Some(h);
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use gs_domain::ProxyConfig;
    use std::io::Write;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn downloads_from_local_server_multichunk_and_resumes() {
        // Minimal in-process HTTP server supporting Range requests
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload: Vec<u8> = (0..(3 * 1024 * 1024 + 12345))
            .map(|i| (i % 251) as u8)
            .collect();
        let expected_sha = {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(&payload))
        };

        let srv_payload = Arc::new(payload.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let body_data = srv_payload.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = vec![0u8; 4096];
                    let mut head = Vec::new();
                    loop {
                        let Ok(n) = stream.read(&mut buf).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        head.extend_from_slice(&buf[..n]);
                        if head.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req_text = String::from_utf8_lossy(&head);
                    let mut range: Option<(u64, u64)> = None;
                    for line in req_text.lines() {
                        let l = line.to_lowercase();
                        if l.starts_with("range:") {
                            if let Some(v) = l.split_once("bytes=") {
                                let parts: Vec<&str> = v.1.split('-').collect();
                                let s = parts
                                    .first()
                                    .and_then(|s| s.trim().parse::<u64>().ok())
                                    .unwrap_or(0);
                                let e = parts
                                    .get(1)
                                    .and_then(|s| s.trim().parse::<u64>().ok())
                                    .unwrap_or(body_data.len() as u64 - 1);
                                range = Some((s, e.min(body_data.len() as u64 - 1)));
                            }
                        }
                    }
                    let total = body_data.len();
                    let body_slice: &[u8] = match range {
                        Some((s, e)) => &body_data[s as usize..=(e as usize).min(total - 1)],
                        None => &body_data[..],
                    };
                    let header = if let Some((s, e)) = range {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{total}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            body_slice.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n"
                        )
                    };
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(body_slice).await;
                    let _ = stream.flush().await;
                });
            }
        });

        let tmp_dir = std::env::temp_dir().join(format!("gs-dl-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let db = Database::open(tmp_dir.join("test.db")).unwrap();
        let http = HttpContext::new(ProxyConfig::default(), None, vec![], false);
        let mirrors = Arc::new(MirrorService::new(http.clone()));
        let manager = Arc::new(DownloadManager::new(
            http,
            mirrors,
            db,
            2,
            4,
            "direct".into(),
            true,
        ));

        let req = NewDownloadRequest {
            repo_id: 1,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            full_name: "o/r".into(),
            asset_id: 10,
            asset_name: "sample.bin".into(),
            asset_url: format!("http://{addr}/sample.bin"),
            asset_size: expected_payload_len(),
            expected_sha256: Some(expected_sha.clone()),
            checksum_urls: vec![],
            dest_dir: Some(tmp_dir.to_string_lossy().to_string()),
            install_on_complete: false,
            silent_install: false,
        };
        let id = manager.clone().enqueue(req, false).await.unwrap();
        manager.clone().resume(&id).await;

        let start = Instant::now();
        loop {
            let t = manager.get_task(&id).await.unwrap();
            if t.status == DownloadState::Completed {
                assert_eq!(t.downloaded_bytes as usize, expected_payload_len() as usize);
                break;
            }
            assert_ne!(
                t.status,
                DownloadState::Failed,
                "download failed: {:?}",
                t.error
            );
            assert!(start.elapsed().as_secs() < 30, "timed out");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let got = std::fs::read(tmp_dir.join("sample.bin")).unwrap();
        assert_eq!(got.len(), expected_payload_len() as usize);
        assert_eq!(got, payload);

        // Clean temp files
        let _ = std::fs::remove_file(tmp_dir.join("sample.bin"));
        let _ = std::fs::remove_file(tmp_dir.join("test.db"));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::io::stdout().flush();
    }

    fn expected_payload_len() -> u64 {
        (3 * 1024 * 1024 + 12345) as u64
    }
}
