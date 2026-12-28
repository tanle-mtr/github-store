//! SQLite persistence for privacy-controlled discovery data.

use std::collections::HashMap;

use chrono::Utc;
use gs_domain::utils::discovery::{ActivityEvent, CustomBoardRule};
use gs_domain::{DomainError, DomainResult};
use rusqlite::params;

use crate::Database;

fn to_err(e: impl std::fmt::Display) -> DomainError {
    DomainError::Storage(e.to_string())
}

impl Database {
    pub async fn record_activity(
        &self,
        repo_key: &str,
        event_type: &str,
        tags: &[String],
        seconds: u64,
    ) -> DomainResult<()> {
        let key = repo_key.to_string();
        let kind = event_type.to_string();
        let tags_json = serde_json::to_string(tags).map_err(to_err)?;
        let at_ms = Utc::now().timestamp_millis();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO activity_events (repo_key, event_type, tags_json, seconds, at_ms) VALUES (?1,?2,?3,?4,?5)",
                params![key, kind, tags_json, seconds as i64, at_ms],
            )?;
            // Keep only the most recent 2000 events to bound disk usage.
            c.execute(
                "DELETE FROM activity_events WHERE id NOT IN (SELECT id FROM activity_events ORDER BY id DESC LIMIT 2000)",
                [],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn recent_activity(&self, limit: u32) -> DomainResult<Vec<ActivityEvent>> {
        self.exec(move |c| {
            let mut stmt = c.prepare(
                "SELECT id, repo_key, event_type, tags_json, seconds, at_ms FROM activity_events ORDER BY id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit], |r| {
                let tags_json: String = r.get(3)?;
                let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
                Ok(ActivityEvent {
                    id: r.get(0)?,
                    repo_key: r.get(1)?,
                    event_type: r.get(2)?,
                    tags,
                    seconds: r.get::<_, i64>(4)?.max(0) as u64,
                    at_ms: r.get(5)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn add_pinned_tag(&self, tag: &str) -> DomainResult<()> {
        let tag = tag.to_string();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO pinned_tags (tag, at_ms) VALUES (?1, ?2) ON CONFLICT(tag) DO NOTHING",
                params![tag, Utc::now().timestamp_millis()],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn remove_pinned_tag(&self, tag: &str) -> DomainResult<()> {
        let tag = tag.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM pinned_tags WHERE tag=?1", params![tag])?;
            Ok(())
        })
        .await
    }

    pub async fn pinned_tags(&self) -> DomainResult<Vec<String>> {
        self.exec(|c| {
            let mut stmt = c.prepare("SELECT tag FROM pinned_tags ORDER BY at_ms DESC")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn remove_interest(&self, tag: &str) -> DomainResult<()> {
        let tag = tag.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM pinned_tags WHERE tag=?1", params![tag])?;
            c.execute(
                "INSERT INTO removed_interests (tag, at_ms) VALUES (?1, ?2) ON CONFLICT(tag) DO UPDATE SET at_ms=excluded.at_ms",
                params![tag, Utc::now().timestamp_millis()],
            )?;
            c.execute("DELETE FROM ai_rules WHERE tag=?1", params![tag])?;
            Ok(())
        })
        .await
    }

    pub async fn restore_interest(&self, tag: &str) -> DomainResult<()> {
        let tag = tag.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM removed_interests WHERE tag=?1", params![tag])?;
            Ok(())
        })
        .await
    }

    pub async fn removed_interests(&self) -> DomainResult<Vec<String>> {
        self.exec(|c| {
            let mut stmt = c.prepare("SELECT tag FROM removed_interests")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn save_ai_rules(&self, rules: &HashMap<String, f64>) -> DomainResult<()> {
        let items: Vec<(String, f64)> = rules.iter().map(|(k, v)| (k.clone(), *v)).collect();
        self.exec(move |c| {
            c.execute_batch("DELETE FROM ai_rules")?;
            for (tag, weight) in items {
                c.execute(
                    "INSERT INTO ai_rules (tag, weight) VALUES (?1, ?2)",
                    params![tag, weight],
                )?;
            }
            Ok(())
        })
        .await
    }

    pub async fn ai_rules(&self) -> DomainResult<HashMap<String, f64>> {
        self.exec(|c| {
            let mut stmt = c.prepare("SELECT tag, weight FROM ai_rules")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
            let mut out = HashMap::new();
            for row in rows {
                let (k, v) = row?;
                out.insert(k, v);
            }
            Ok(out)
        })
        .await
    }

    pub async fn log_ai_usage(&self, task: &str, model: &str, tokens: u32) -> DomainResult<()> {
        let day = Utc::now().format("%Y-%m-%d").to_string();
        let task = task.to_string();
        let model = model.to_string();
        self.exec(move |c| {
            c.execute(
                "INSERT INTO ai_usage (day, task, model, tokens, at_ms) VALUES (?1,?2,?3,?4,?5)",
                params![
                    day,
                    task,
                    model,
                    tokens as i64,
                    Utc::now().timestamp_millis()
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn ai_tokens_today(&self) -> DomainResult<u64> {
        let day = Utc::now().format("%Y-%m-%d").to_string();
        self.exec(move |c| {
            c.query_row(
                "SELECT COALESCE(SUM(tokens), 0) FROM ai_usage WHERE day=?1",
                params![day],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v.max(0) as u64)
        })
        .await
    }

    pub async fn save_custom_board(&self, id: &str, rule: &CustomBoardRule) -> DomainResult<()> {
        let id = id.to_string();
        let name = rule.name.clone();
        let json = serde_json::to_string(rule).map_err(to_err)?;
        self.exec(move |c| {
            c.execute(
                "INSERT INTO custom_boards (id, name, rule_json, created_ms) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, rule_json=excluded.rule_json",
                params![id, name, json, Utc::now().timestamp_millis()],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_custom_boards(&self) -> DomainResult<Vec<(String, CustomBoardRule)>> {
        self.exec(|c| {
            let mut stmt =
                c.prepare("SELECT id, rule_json FROM custom_boards ORDER BY created_ms ASC")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, json) = row?;
                if let Ok(rule) = serde_json::from_str::<CustomBoardRule>(&json) {
                    out.push((id, rule));
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn delete_custom_board(&self, id: &str) -> DomainResult<()> {
        let id = id.to_string();
        self.exec(move |c| {
            c.execute("DELETE FROM custom_boards WHERE id=?1", params![id])?;
            Ok(())
        })
        .await
    }

    /// Clears all personal discovery data (activity, interests, boards, AI rules and usage).
    /// Explicit favourites, collections, installed apps and download history are preserved.
    pub async fn clear_personal_data(&self) -> DomainResult<()> {
        self.exec(|c| {
            c.execute_batch(
                "DELETE FROM activity_events;
                 DELETE FROM pinned_tags;
                 DELETE FROM removed_interests;
                 DELETE FROM custom_boards;
                 DELETE FROM ai_rules;
                 DELETE FROM ai_usage;",
            )?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn discovery_tables_roundtrip_and_clear() {
        let path =
            std::env::temp_dir().join(format!("gs-discovery-test-{}.db", uuid::Uuid::new_v4()));
        let db = Database::open(&path).unwrap();
        db.record_activity("org/repo", "read", &["rust".into()], 30)
            .await
            .unwrap();
        assert_eq!(db.recent_activity(10).await.unwrap().len(), 1);
        db.add_pinned_tag("cli").await.unwrap();
        assert_eq!(db.pinned_tags().await.unwrap(), vec!["cli".to_string()]);
        db.remove_interest("cli").await.unwrap();
        assert!(db.pinned_tags().await.unwrap().is_empty());
        assert_eq!(
            db.removed_interests().await.unwrap(),
            vec!["cli".to_string()]
        );

        let board = CustomBoardRule {
            name: "Rust CLI".into(),
            query: "cli".into(),
            lang: "rust".into(),
            days: 30,
            stars: 100,
            popularity: 60,
            boost: vec!["terminal".into()],
        };
        db.save_custom_board("b1", &board).await.unwrap();
        let boards = db.list_custom_boards().await.unwrap();
        assert_eq!(boards.len(), 1);
        assert_eq!(boards[0].1.name, "Rust CLI");

        db.log_ai_usage("explore", "deepseek-flash", 120)
            .await
            .unwrap();
        assert!(db.ai_tokens_today().await.unwrap() >= 120);
        let mut rules = HashMap::new();
        rules.insert("rust".into(), 3.5);
        db.save_ai_rules(&rules).await.unwrap();
        assert_eq!(db.ai_rules().await.unwrap()["rust"], 3.5);

        db.clear_personal_data().await.unwrap();
        assert!(db.recent_activity(10).await.unwrap().is_empty());
        assert!(db.list_custom_boards().await.unwrap().is_empty());
        assert_eq!(db.ai_tokens_today().await.unwrap(), 0);
        let _ = std::fs::remove_file(&path);
    }
}
