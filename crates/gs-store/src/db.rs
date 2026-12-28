use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use gs_domain::{DomainError, DomainResult, DownloadTaskInfo, InstalledApp, RepoSummary, Tweaks};
use rusqlite::{params, Connection, OptionalExtension};
use tokio::task;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    pub path: PathBuf,
}

fn to_db_err(e: impl std::fmt::Display) -> DomainError {
    DomainError::Storage(e.to_string())
}

impl Database {
    pub fn default_data_dir() -> PathBuf {
        if cfg!(target_os = "android") {
            if let Ok(p) = std::env::var("GS_ANDROID_FILES_DIR") {
                return PathBuf::from(p).join("github-store");
            }
        }
        let base = dirs::data_local_dir()
            .or_else(|| dirs::data_dir())
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("GitHubStore-Rust")
    }

    pub fn open_default() -> DomainResult<Self> {
        Self::open(Database::default_data_dir().join("store.db"))
    }

    pub fn open(path: impl AsRef<Path>) -> DomainResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(to_db_err)?;
        }
        let conn = Connection::open(&path).map_err(to_db_err)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS favourites (
                repo_key TEXT NOT NULL,
                collection_id TEXT NOT NULL DEFAULT '',
                added_at TEXT NOT NULL,
                repo_json TEXT NOT NULL,
                PRIMARY KEY (repo_key, collection_id)
            );

            CREATE TABLE IF NOT EXISTS collections (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS recently_viewed (
                repo_key TEXT PRIMARY KEY,
                viewed_at TEXT NOT NULL,
                repo_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS search_history (
                query TEXT PRIMARY KEY,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS installed_apps (
                id TEXT PRIMARY KEY,
                repo_key TEXT NOT NULL,
                package_name TEXT NOT NULL,
                update_available INTEGER NOT NULL DEFAULT 0,
                installed_at TEXT NOT NULL,
                app_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS download_tasks (
                id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                created_at TEXT NOT NULL,
                task_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS hidden_repos (
                repo_key TEXT PRIMARY KEY,
                hidden_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS seen_repos (
                repo_key TEXT PRIMARY KEY,
                seen_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS translation_cache (
                cache_key TEXT NOT NULL,
                target_lang TEXT NOT NULL,
                provider TEXT NOT NULL,
                translated TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (cache_key, target_lang)
            );

            CREATE TABLE IF NOT EXISTS activity_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                repo_key TEXT NOT NULL,
                event_type TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                seconds INTEGER NOT NULL DEFAULT 0,
                at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_activity_at ON activity_events(at_ms);

            CREATE TABLE IF NOT EXISTS pinned_tags (
                tag TEXT PRIMARY KEY,
                at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS removed_interests (
                tag TEXT PRIMARY KEY,
                at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS custom_boards (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                rule_json TEXT NOT NULL,
                created_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ai_rules (
                tag TEXT PRIMARY KEY,
                weight REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ai_usage (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                day TEXT NOT NULL,
                task TEXT NOT NULL,
                model TEXT NOT NULL,
                tokens INTEGER NOT NULL,
                at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ai_usage_day ON ai_usage(day);
            ",
        )
        .map_err(to_db_err)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path,
        })
    }

    pub(crate) async fn exec<F, T>(&self, f: F) -> DomainResult<T>
    where
        F: FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let conn = self.conn.clone();
        task::spawn_blocking(move || {
            let guard = conn.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
            f(&guard)
        })
        .await
        .map_err(to_db_err)?
        .map_err(to_db_err)
    }

    // ---------- Tweaks / KV ----------

    pub async fn get_tweaks(&self) -> DomainResult<Tweaks> {
        let json: Option<String> = self
            .exec(|c| {
                c.query_row(
                    "SELECT value FROM kv_settings WHERE key='tweaks'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .optional()
            })
            .await?;
        Ok(json
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub async fn save_tweaks(&self, tweaks: &Tweaks) -> DomainResult<()> {
        let json = serde_json::to_string(tweaks).map_err(to_db_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT INTO kv_settings (key, value) VALUES ('tweaks', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![json],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn get_kv(&self, key: &str) -> DomainResult<Option<String>> {
        let key = key.to_string();
        self.exec(move |c| {
            c.query_row(
                "SELECT value FROM kv_settings WHERE key=?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()
        })
        .await
    }

    // ---------- Translation cache ----------

    pub async fn get_cached_translation(
        &self,
        cache_key: &str,
        target_lang: &str,
    ) -> DomainResult<Option<String>> {
        let key = cache_key.to_string();
        let lang = target_lang.to_string();
        self.exec(move |c| {
            c.query_row(
                "SELECT translated FROM translation_cache WHERE cache_key=?1 AND target_lang=?2",
                params![key, lang],
                |r| r.get::<_, String>(0),
            )
            .optional()
        })
        .await
    }

    pub async fn put_cached_translation(
        &self,
        cache_key: &str,
        target_lang: &str,
        provider: &str,
        text: &str,
    ) -> DomainResult<()> {
        let key = cache_key.to_string();
        let lang = target_lang.to_string();
        let provider = provider.to_string();
        let text = text.to_string();
        let now = Utc::now().timestamp();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO translation_cache (cache_key, target_lang, provider, translated, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(cache_key, target_lang) DO UPDATE SET translated=excluded.translated, provider=excluded.provider, created_at=excluded.created_at",
                params![key, lang, provider, text, now],
            )?;
            // Keep cache bounded: drop entries older than 45 days.
            c.execute("DELETE FROM translation_cache WHERE created_at < ?1", params![now - 45 * 86400])?;
            Ok(())
        })
        .await
    }

    pub async fn set_kv(&self, key: &str, value: &str) -> DomainResult<()> {
        let key = key.to_string();
        let value = value.to_string();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO kv_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
        .await
    }

    // ---------- Favourites & Collections ----------

    pub async fn add_favourite(&self, repo: &RepoSummary, collection_id: &str) -> DomainResult<()> {
        let repo_key = repo.key();
        let cid = collection_id.to_string();
        let now = Utc::now().to_rfc3339();
        let json = serde_json::to_string(repo).map_err(to_db_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO favourites (repo_key, collection_id, added_at, repo_json) VALUES (?1, ?2, ?3, ?4)",
                params![repo_key, cid, now, json],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn remove_favourite(&self, repo_key: &str, collection_id: &str) -> DomainResult<()> {
        let repo_key = repo_key.to_string();
        let cid = collection_id.to_string();
        self.exec(move |c| {
            c.execute(
                "DELETE FROM favourites WHERE repo_key=?1 AND collection_id=?2",
                params![repo_key, cid],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn toggle_favourite(&self, repo: &RepoSummary) -> DomainResult<bool> {
        let existing = self.is_favourite(&repo.key()).await?;
        if existing {
            self.exec({
                let rk = repo.key();
                move |c| {
                    c.execute("DELETE FROM favourites WHERE repo_key=?1", params![rk])?;
                    Ok(())
                }
            })
            .await?;
            Ok(false)
        } else {
            self.add_favourite(repo, "").await?;
            Ok(true)
        }
    }

    pub async fn is_favourite(&self, repo_key: &str) -> DomainResult<bool> {
        let rk = repo_key.to_string();
        let count: i64 = self
            .exec(move |c| {
                c.query_row(
                    "SELECT COUNT(*) FROM favourites WHERE repo_key=?1",
                    params![rk],
                    |r| r.get(0),
                )
            })
            .await?;
        Ok(count > 0)
    }

    pub async fn favourite_keys(&self) -> DomainResult<Vec<String>> {
        self.exec(|c| {
            let mut stmt = c.prepare("SELECT DISTINCT repo_key FROM favourites")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut v = Vec::new();
            for r in rows {
                v.push(r?);
            }
            Ok(v)
        })
        .await
    }

    pub async fn list_favourites(
        &self,
        collection_id: Option<&str>,
    ) -> DomainResult<Vec<RepoSummary>> {
        let cid = collection_id.map(|s| s.to_string());
        self.exec(move |c| {
            let mut out = Vec::new();
            if let Some(cid) = cid {
                let mut stmt = c.prepare(
                    "SELECT repo_json FROM favourites WHERE collection_id=?1 ORDER BY added_at DESC",
                )?;
                let rows = stmt.query_map(params![cid], |r| r.get::<_, String>(0))?;
                for r in rows {
                    if let Ok(repo) = serde_json::from_str::<RepoSummary>(&r?) {
                        out.push(repo);
                    }
                }
            } else {
                let mut stmt = c.prepare(
                    "SELECT repo_json FROM favourites GROUP BY repo_key ORDER BY MAX(added_at) DESC",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for r in rows {
                    if let Ok(repo) = serde_json::from_str::<RepoSummary>(&r?) {
                        out.push(repo);
                    }
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn list_collections(&self) -> DomainResult<Vec<Collection>> {
        self.exec(|c| {
            let mut stmt =
                c.prepare("SELECT id, name, created_at FROM collections ORDER BY created_at ASC")?;
            let rows = stmt.query_map([], |r| {
                Ok(Collection {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn create_collection(&self, name: &str) -> DomainResult<Collection> {
        let col = Collection {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            created_at: Utc::now().to_rfc3339(),
        };
        let col2 = col.clone();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO collections (id, name, created_at) VALUES (?1, ?2, ?3)",
                params![col2.id, col2.name, col2.created_at],
            )?;
            Ok(())
        })
        .await?;
        Ok(col)
    }

    pub async fn delete_collection(&self, id: &str) -> DomainResult<()> {
        let id = id.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM collections WHERE id=?1", params![id])?;
            c.execute("DELETE FROM favourites WHERE collection_id=?1", params![id])?;
            Ok(())
        })
        .await
    }

    // ---------- Recently Viewed ----------

    pub async fn record_view(&self, repo: &RepoSummary) -> DomainResult<()> {
        let key = repo.key();
        let now = Utc::now().to_rfc3339();
        let json = serde_json::to_string(repo).map_err(to_db_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO recently_viewed (repo_key, viewed_at, repo_json) VALUES (?1, ?2, ?3)",
                params![key, now, json],
            )?;
            c.execute(
                "DELETE FROM recently_viewed WHERE repo_key NOT IN (SELECT repo_key FROM recently_viewed ORDER BY viewed_at DESC LIMIT 200)",
                [],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_recent(&self, limit: u32) -> DomainResult<Vec<RepoSummary>> {
        self.exec(move |c| {
            let mut stmt = c.prepare(
                "SELECT repo_json FROM recently_viewed ORDER BY viewed_at DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                if let Ok(repo) = serde_json::from_str::<RepoSummary>(&r?) {
                    out.push(repo);
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn clear_recent(&self) -> DomainResult<()> {
        self.exec(|c| {
            c.execute("DELETE FROM recently_viewed", [])?;
            Ok(())
        })
        .await
    }

    // ---------- Search History ----------

    pub async fn record_search(&self, query: &str) -> DomainResult<()> {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        self.exec(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO search_history (query, created_at) VALUES (?1, ?2)",
                params![q, now],
            )?;
            c.execute(
                "DELETE FROM search_history WHERE query NOT IN (SELECT query FROM search_history ORDER BY created_at DESC LIMIT 30)",
                [],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_search_history(&self) -> DomainResult<Vec<String>> {
        self.exec(|c| {
            let mut stmt =
                c.prepare("SELECT query FROM search_history ORDER BY created_at DESC LIMIT 30")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn clear_search_history(&self) -> DomainResult<()> {
        self.exec(|c| {
            c.execute("DELETE FROM search_history", [])?;
            Ok(())
        })
        .await
    }

    // ---------- Installed Apps ----------

    pub async fn upsert_installed_app(&self, app: &InstalledApp) -> DomainResult<()> {
        let id = app.id.clone();
        let repo_key = app.repo_key();
        let pkg = app.package_name.clone();
        let upd = app.update_available as i32;
        let at = app.installed_at.clone();
        let json = serde_json::to_string(app).map_err(to_db_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO installed_apps (id, repo_key, package_name, update_available, installed_at, app_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, repo_key, pkg, upd, at, json],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_installed_apps(&self) -> DomainResult<Vec<InstalledApp>> {
        self.exec(|c| {
            let mut stmt =
                c.prepare("SELECT app_json FROM installed_apps ORDER BY installed_at DESC")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                if let Ok(app) = serde_json::from_str::<InstalledApp>(&r?) {
                    out.push(app);
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn get_installed_app(&self, id: &str) -> DomainResult<Option<InstalledApp>> {
        let id = id.to_string();
        self.exec(move |c| {
            let json: Option<String> = c
                .query_row(
                    "SELECT app_json FROM installed_apps WHERE id=?1",
                    params![id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            Ok(json.and_then(|s| serde_json::from_str::<InstalledApp>(&s).ok()))
        })
        .await
    }

    pub async fn find_installed_for_repo(&self, repo_key: &str) -> DomainResult<Vec<InstalledApp>> {
        let rk = repo_key.to_string();
        self.exec(move |c| {
            let mut stmt = c.prepare("SELECT app_json FROM installed_apps WHERE repo_key=?1")?;
            let rows = stmt.query_map(params![rk], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                if let Ok(app) = serde_json::from_str::<InstalledApp>(&r?) {
                    out.push(app);
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn delete_installed_app(&self, id: &str) -> DomainResult<()> {
        let id = id.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM installed_apps WHERE id=?1", params![id])?;
            Ok(())
        })
        .await
    }

    // ---------- Download Tasks ----------

    pub async fn upsert_download_task(&self, task: &DownloadTaskInfo) -> DomainResult<()> {
        let id = task.id.clone();
        let status = task.status.key().to_string();
        let created = task.created_at.clone();
        let json = serde_json::to_string(task).map_err(to_db_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO download_tasks (id, status, created_at, task_json) VALUES (?1, ?2, ?3, ?4)",
                params![id, status, created, json],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_download_tasks(&self) -> DomainResult<Vec<DownloadTaskInfo>> {
        self.exec(|c| {
            let mut stmt = c.prepare(
                "SELECT task_json FROM download_tasks ORDER BY created_at DESC LIMIT 300",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                if let Ok(t) = serde_json::from_str::<DownloadTaskInfo>(&r?) {
                    out.push(t);
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn clear_finished_downloads(&self) -> DomainResult<()> {
        self.exec(|c| {
            c.execute(
                "DELETE FROM download_tasks WHERE status IN ('completed', 'cancelled')",
                [],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn remove_download_task(&self, id: &str) -> DomainResult<()> {
        let id = id.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM download_tasks WHERE id=?1", params![id])?;
            Ok(())
        })
        .await
    }

    // ---------- Hidden Repos & Seen Cache ----------

    pub async fn set_hidden_repo(&self, repo_key: &str, hidden: bool) -> DomainResult<()> {
        let rk = repo_key.to_string();
        self.exec(move |c| {
            if hidden {
                c.execute(
                    "INSERT OR REPLACE INTO hidden_repos (repo_key, hidden_at) VALUES (?1, ?2)",
                    params![rk, Utc::now().to_rfc3339()],
                )?;
            } else {
                c.execute("DELETE FROM hidden_repos WHERE repo_key=?1", params![rk])?;
            }
            Ok(())
        })
        .await
    }

    pub async fn hidden_repo_keys(&self) -> DomainResult<Vec<String>> {
        self.exec(|c| {
            let mut stmt = c.prepare("SELECT repo_key FROM hidden_repos")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn filter_unseen(
        &self,
        repos: Vec<RepoSummary>,
        allow_seen: bool,
    ) -> DomainResult<Vec<RepoSummary>> {
        if allow_seen {
            return Ok(repos);
        }
        self.exec(move |c| {
            let mut out = Vec::new();
            for repo in repos {
                let key = repo.key();
                let seen: Option<i64> = c
                    .query_row(
                        "SELECT 1 FROM seen_repos WHERE repo_key=?1",
                        params![key],
                        |r| r.get(0),
                    )
                    .optional()?;
                if seen.is_none() {
                    c.execute(
                        "INSERT OR REPLACE INTO seen_repos (repo_key, seen_at) VALUES (?1, ?2)",
                        params![key, Utc::now().to_rfc3339()],
                    )?;
                    out.push(repo);
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn clear_seen_cache(&self) -> DomainResult<()> {
        self.exec(|c| {
            c.execute("DELETE FROM seen_repos", [])?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gs_domain::{ForgeKind, Platform};

    fn sample_repo(owner: &str, name: &str) -> RepoSummary {
        RepoSummary {
            id: 1,
            raw_id: 1,
            host: "github.com".into(),
            forge: ForgeKind::GitHub,
            name: name.into(),
            owner: owner.into(),
            full_name: format!("{owner}/{name}"),
            description: "desc".into(),
            html_url: format!("https://github.com/{owner}/{name}"),
            avatar_url: String::new(),
            default_branch: "main".into(),
            stars: 100,
            forks: 10,
            open_issues: 1,
            language: Some("Rust".into()),
            license: Some("MIT".into()),
            topics: vec!["cli".into()],
            downloads: 0,
            daily_stars: 0,
            trending_score: 0.0,
            popularity_score: 0.0,
            updated_at: None,
            latest_release_tag: Some("v1.0".into()),
            latest_release_date: None,
            has_installers: vec![Platform::Windows],
            platform_tags: Default::default(),
            rating_avg: Some(4.5),
            rating_count: 10,
            is_favourite: false,
            is_installed: false,
        }
    }

    #[tokio::test]
    async fn favourites_collections_recent_history_and_tweaks() {
        let dir = std::env::temp_dir().join(format!("gs-db-test-{}", uuid::Uuid::new_v4()));
        let db = Database::open(dir.join("test.db")).unwrap();
        let repo = sample_repo("rust-lang", "rust");

        assert!(!db.is_favourite(&repo.key()).await.unwrap());
        assert!(db.toggle_favourite(&repo).await.unwrap());
        assert!(db.is_favourite(&repo.key()).await.unwrap());
        assert_eq!(db.list_favourites(None).await.unwrap().len(), 1);

        let col = db.create_collection("Dev Tools").await.unwrap();
        db.add_favourite(&repo, &col.id).await.unwrap();
        assert_eq!(db.list_favourites(Some(&col.id)).await.unwrap().len(), 1);
        assert_eq!(db.list_collections().await.unwrap().len(), 1);
        assert!(!db.toggle_favourite(&repo).await.unwrap());
        assert!(!db.is_favourite(&repo.key()).await.unwrap());
        db.delete_collection(&col.id).await.unwrap();
        assert!(db.list_collections().await.unwrap().is_empty());

        db.record_view(&repo).await.unwrap();
        assert_eq!(db.list_recent(10).await.unwrap().len(), 1);

        db.record_search("player").await.unwrap();
        db.record_search("editor").await.unwrap();
        assert_eq!(db.list_search_history().await.unwrap()[0], "editor");

        let mut tweaks = db.get_tweaks().await.unwrap();
        assert_eq!(tweaks.connections_per_download, 8);
        tweaks.connections_per_download = 8;
        tweaks.theme_mode = gs_domain::ThemeMode::Amoled;
        db.save_tweaks(&tweaks).await.unwrap();
        let loaded = db.get_tweaks().await.unwrap();
        assert_eq!(loaded.connections_per_download, 8);
        assert_eq!(loaded.theme_mode, gs_domain::ThemeMode::Amoled);

        // Auto-translation prefs & cache roundtrip
        assert!(loaded.auto_translate_details);
        tweaks.auto_translate_details = false;
        tweaks.mymemory_email = "tester@example.com".into();
        db.save_tweaks(&tweaks).await.unwrap();
        let loaded2 = db.get_tweaks().await.unwrap();
        assert!(!loaded2.auto_translate_details);
        assert_eq!(loaded2.mymemory_email, "tester@example.com");

        assert_eq!(
            db.get_cached_translation("ck1", "zh-Hans").await.unwrap(),
            None
        );
        db.put_cached_translation("ck1", "zh-Hans", "Bing test", "你好，开源世界")
            .await
            .unwrap();
        assert_eq!(
            db.get_cached_translation("ck1", "zh-Hans")
                .await
                .unwrap()
                .as_deref(),
            Some("你好，开源世界")
        );
        assert_eq!(db.get_cached_translation("ck1", "en").await.unwrap(), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
