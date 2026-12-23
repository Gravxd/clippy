use crate::subtitles::SubtitleExportPayload;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioTrackKind {
    Mix,
    Game,
    Comms,
    Mic,
    App,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrackMeta {
    pub id: String,
    pub stream_index: usize,
    pub label: String,
    pub kind: AudioTrackKind,
    pub process_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyBoxStyle {
    #[default]
    Frosted,
    Solid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrivacyBox {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub style: PrivacyBoxStyle,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BookmarkEntry {
    pub time_secs: f64,
    #[serde(default = "default_bookmark_kind")]
    pub kind: String,
    #[serde(default)]
    pub note: String,
}

fn default_bookmark_kind() -> String {
    "highlight".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClipEdits {
    pub trim_start: f64,
    pub trim_end: Option<f64>,
    pub track_volumes: HashMap<String, f32>,
    pub track_mutes: HashMap<String, bool>,
    #[serde(default)]
    pub cut_ranges: Vec<CutRange>,
    #[serde(default)]
    pub subtitles: Option<SubtitleExportPayload>,
    #[serde(default)]
    pub privacy_boxes: Vec<PrivacyBox>,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub crop_x: Option<f32>,
    #[serde(default)]
    pub split_cam_x: Option<f32>,
    #[serde(default)]
    pub split_cam_y: Option<f32>,
    #[serde(default)]
    pub speed: Option<f32>,
    #[serde(default)]
    pub fade_in_secs: Option<f32>,
    #[serde(default)]
    pub fade_out_secs: Option<f32>,
    #[serde(default)]
    pub split_points: Vec<f64>,
    #[serde(default)]
    pub bookmark_entries: Vec<BookmarkEntry>,
}

/// Trims tags and drops empties and case-insensitive duplicates, keeping first-seen order.
pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for t in tags {
        let trimmed = t.trim();
        if !trimmed.is_empty() && !clean.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
            clean.push(trimmed.to_string());
        }
    }
    clean
}

fn default_clip_type() -> String {
    "clip".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipRecord {
    pub id: String,
    pub title: String,
    pub game_name: String,
    pub process_name: String,
    pub file_path: String,
    pub thumbnail_path: Option<String>,
    pub created_at: String,
    pub duration_secs: f64,
    pub file_size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: String,
    pub favorite: bool,
    #[serde(default = "default_clip_type")]
    pub clip_type: String,
    pub tags: Vec<String>,
    pub tracks: Vec<AudioTrackMeta>,
    pub edits: ClipEdits,
    pub bookmarks: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotRecord {
    pub id: String,
    pub title: String,
    pub game_name: String,
    pub process_name: String,
    pub file_path: String,
    pub created_at: String,
    pub file_size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub favorite: bool,
}

pub struct ClippyDb {
    conn: Connection,
}

fn safe_remove_media_file(raw: &str, allowed_exts: &[&str]) -> bool {
    let p = Path::new(raw);
    let ext_ok = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| allowed_exts.iter().any(|a| e.eq_ignore_ascii_case(a)))
        .unwrap_or(false);
    if !ext_ok {
        return false;
    }
    match fs::symlink_metadata(p) {
        Ok(meta) if meta.file_type().is_file() => fs::remove_file(p).is_ok(),
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

impl ClippyDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed opening sqlite db at {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS clips (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                game_name TEXT NOT NULL,
                process_name TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                thumbnail_path TEXT,
                created_at TEXT NOT NULL,
                duration_secs REAL NOT NULL,
                file_size_bytes INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                fps INTEGER NOT NULL,
                codec TEXT NOT NULL,
                favorite INTEGER NOT NULL DEFAULT 0,
                tags_json TEXT NOT NULL DEFAULT '[]',
                tracks_json TEXT NOT NULL DEFAULT '[]',
                edits_json TEXT NOT NULL DEFAULT '{}',
                bookmarks_json TEXT NOT NULL DEFAULT '[]'
            );
            CREATE INDEX IF NOT EXISTS idx_clips_created_at ON clips(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_clips_game_name ON clips(game_name);
            CREATE TABLE IF NOT EXISTS screenshots (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                game_name TEXT NOT NULL,
                process_name TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL,
                file_size_bytes INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                favorite INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_screenshots_created_at ON screenshots(created_at DESC);
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                document_json TEXT NOT NULL DEFAULT '{}'
            );
            CREATE INDEX IF NOT EXISTS idx_projects_updated_at ON projects(updated_at DESC);",
        )?;
        let _ = self.conn.execute(
            "ALTER TABLE clips ADD COLUMN clip_type TEXT NOT NULL DEFAULT 'clip'",
            [],
        );
        Ok(())
    }

    pub fn insert_clip(&self, clip: &ClipRecord) -> Result<()> {
        let ctype = if clip.clip_type.is_empty() {
            "clip"
        } else {
            clip.clip_type.as_str()
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO clips (
                id, title, game_name, process_name, file_path, thumbnail_path,
                created_at, duration_secs, file_size_bytes, width, height, fps,
                codec, favorite, tags_json, tracks_json, edits_json, bookmarks_json, clip_type
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            params![
                clip.id,
                clip.title,
                clip.game_name,
                clip.process_name,
                clip.file_path,
                clip.thumbnail_path,
                clip.created_at,
                clip.duration_secs,
                clip.file_size_bytes as i64,
                clip.width,
                clip.height,
                clip.fps,
                clip.codec,
                if clip.favorite { 1 } else { 0 },
                serde_json::to_string(&clip.tags)?,
                serde_json::to_string(&clip.tracks)?,
                serde_json::to_string(&clip.edits)?,
                serde_json::to_string(&clip.bookmarks)?,
                ctype,
            ],
        )?;
        Ok(())
    }

    pub fn list_clips(&self) -> Result<Vec<ClipRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, game_name, process_name, file_path, thumbnail_path,
                    created_at, duration_secs, file_size_bytes, width, height, fps,
                    codec, favorite, tags_json, tracks_json, edits_json, bookmarks_json, clip_type
             FROM clips
             ORDER BY created_at DESC",
        )?;

        let rows = stmt.query_map([], Self::row_to_clip)?;
        let mut clips = Vec::new();
        for row in rows {
            clips.push(row?);
        }
        Ok(clips)
    }

    pub fn get_clip(&self, id: &str) -> Result<Option<ClipRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, game_name, process_name, file_path, thumbnail_path,
                    created_at, duration_secs, file_size_bytes, width, height, fps,
                    codec, favorite, tags_json, tracks_json, edits_json, bookmarks_json, clip_type
             FROM clips
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], Self::row_to_clip)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn save_clip_edits(&self, id: &str, edits: &ClipEdits) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET edits_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(edits)?, id],
        )?;
        Ok(())
    }

    pub fn update_clip_title(&self, id: &str, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET title = ?1 WHERE id = ?2",
            params![title, id],
        )?;
        Ok(())
    }

    pub fn update_clip_thumbnail(&self, id: &str, thumbnail_path: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET thumbnail_path = ?1 WHERE id = ?2",
            params![thumbnail_path, id],
        )?;
        Ok(())
    }

    pub fn set_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET favorite = ?1 WHERE id = ?2",
            params![if favorite { 1 } else { 0 }, id],
        )?;
        Ok(())
    }

    pub fn delete_clip(&self, id: &str, delete_file: bool) -> Result<bool> {
        let Some(clip) = self.get_clip(id)? else {
            return Ok(false);
        };
        if delete_file && !safe_remove_media_file(&clip.file_path, &["mp4", "mkv", "webm"]) {
            return Ok(false);
        }
        self.conn
            .execute("DELETE FROM clips WHERE id = ?1", params![id])?;
        if delete_file {
            if let Some(thumb) = clip.thumbnail_path {
                let _ = safe_remove_media_file(&thumb, &["jpg", "jpeg", "png"]);
            }
        }
        Ok(true)
    }

    /// Removes oldest non-favorite clips until total clip size is under `max_bytes`.
    pub fn prune_to_limit(&self, max_bytes: u64) -> Result<usize> {
        self.prune_to_limit_excluding(max_bytes, None)
    }

    /// Removes oldest non-favorite clips (never deleting `keep_id`) until total size is under `max_bytes`.
    pub fn prune_to_limit_excluding(
        &self,
        max_bytes: u64,
        keep_id: Option<&str>,
    ) -> Result<usize> {
        let clips = self.list_clips()?;
        let mut total: u64 = clips.iter().map(|c| c.file_size_bytes).sum();
        if total <= max_bytes {
            return Ok(0);
        }

        let mut removed = 0usize;
        // list_clips is newest-first; iterate from oldest to newest
        for clip in clips.iter().rev() {
            if total <= max_bytes {
                break;
            }
            if clip.favorite || keep_id == Some(clip.id.as_str()) {
                continue;
            }
            if self.delete_clip(&clip.id, true)? {
                total = total.saturating_sub(clip.file_size_bytes);
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Manually deletes clips matching an optional game filter and minimum age in days,
    /// returning `(deleted_count, freed_bytes)`. Uses `safe_remove_media_file` on every file.
    pub fn cleanup_clips(
        &self,
        game_name: Option<&str>,
        older_than_days: Option<u32>,
        keep_favorites: bool,
    ) -> Result<(usize, u64)> {
        let clips = self.list_clips()?;
        let cutoff = older_than_days
            .map(|days| chrono::Utc::now() - chrono::Duration::days(days as i64));

        let mut deleted = 0usize;
        let mut freed = 0u64;

        for clip in clips {
            if keep_favorites && clip.favorite {
                continue;
            }
            if let Some(target_game) = game_name.filter(|g| !g.is_empty() && *g != "All") {
                if !clip.game_name.eq_ignore_ascii_case(target_game) {
                    continue;
                }
            }
            if let Some(cutoff_utc) = cutoff {
                let parsed = chrono::DateTime::parse_from_rfc3339(&clip.created_at)
                    .map(|dt| dt.with_timezone(&chrono::Utc));
                match parsed {
                    Ok(created) if created <= cutoff_utc => {}
                    _ => continue,
                }
            }
            if self.delete_clip(&clip.id, true)? {
                deleted += 1;
                freed = freed.saturating_add(clip.file_size_bytes);
            }
        }

        Ok((deleted, freed))
    }

    pub fn insert_screenshot(&self, shot: &ScreenshotRecord) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO screenshots (
                id, title, game_name, process_name, file_path,
                created_at, file_size_bytes, width, height, favorite
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                shot.id,
                shot.title,
                shot.game_name,
                shot.process_name,
                shot.file_path,
                shot.created_at,
                shot.file_size_bytes as i64,
                shot.width,
                shot.height,
                if shot.favorite { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    pub fn update_clip_tags(&self, id: &str, tags: &[String]) -> Result<()> {
        let json = serde_json::to_string(&normalize_tags(tags))?;
        self.conn.execute(
            "UPDATE clips SET tags_json = ?1 WHERE id = ?2",
            params![json, id],
        )?;
        Ok(())
    }

    pub fn update_clip_bookmarks(&self, id: &str, bookmarks: &[f64]) -> Result<()> {
        let mut sorted: Vec<f64> = bookmarks
            .iter()
            .copied()
            .filter(|b| b.is_finite() && *b >= 0.0)
            .collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let json = serde_json::to_string(&sorted)?;
        self.conn.execute(
            "UPDATE clips SET bookmarks_json = ?1 WHERE id = ?2",
            params![json, id],
        )?;
        Ok(())
    }

    pub fn delete_clips_bulk(&self, ids: &[String]) -> Result<(usize, u64)> {
        let mut deleted = 0usize;
        let mut freed = 0u64;
        for id in ids {
            if let Some(clip) = self.get_clip(id)? {
                if self.delete_clip(id, true)? {
                    deleted += 1;
                    freed = freed.saturating_add(clip.file_size_bytes);
                }
            }
        }
        Ok((deleted, freed))
    }

    pub fn set_favorites_bulk(&self, ids: &[String], favorite: bool) -> Result<()> {
        for id in ids {
            self.set_favorite(id, favorite)?;
        }
        Ok(())
    }

    pub fn list_screenshots(&self) -> Result<Vec<ScreenshotRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, game_name, process_name, file_path,
                    created_at, file_size_bytes, width, height, favorite
             FROM screenshots
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ScreenshotRecord {
                id: row.get(0)?,
                title: row.get(1)?,
                game_name: row.get(2)?,
                process_name: row.get(3)?,
                file_path: row.get(4)?,
                created_at: row.get(5)?,
                file_size_bytes: row.get::<_, i64>(6)?.max(0) as u64,
                width: row.get(7)?,
                height: row.get(8)?,
                favorite: row.get::<_, i64>(9)? != 0,
            })
        })?;
        let mut shots = Vec::new();
        for r in rows {
            shots.push(r?);
        }
        Ok(shots)
    }

    pub fn update_screenshot_title(&self, id: &str, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE screenshots SET title = ?1 WHERE id = ?2",
            params![title, id],
        )?;
        Ok(())
    }

    pub fn set_screenshot_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE screenshots SET favorite = ?1 WHERE id = ?2",
            params![if favorite { 1 } else { 0 }, id],
        )?;
        Ok(())
    }

    pub fn delete_screenshot(&self, id: &str, delete_file: bool) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare("SELECT file_path FROM screenshots WHERE id = ?1")?;
        let path: Option<String> = stmt.query_row(params![id], |r| r.get(0)).ok();
        let Some(file_path) = path else {
            return Ok(false);
        };
        self.conn
            .execute("DELETE FROM screenshots WHERE id = ?1", params![id])?;
        if delete_file {
            safe_remove_media_file(&file_path, &["png", "jpg", "jpeg"]);
        }
        Ok(true)
    }

    fn row_to_clip(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClipRecord> {
        let tags_json: String = row.get(14)?;
        let tracks_json: String = row.get(15)?;
        let edits_json: String = row.get(16)?;
        let bookmarks_json: String = row.get(17)?;

        Ok(ClipRecord {
            id: row.get(0)?,
            title: row.get(1)?,
            game_name: row.get(2)?,
            process_name: row.get(3)?,
            file_path: row.get(4)?,
            thumbnail_path: row.get(5)?,
            created_at: row.get(6)?,
            duration_secs: row.get(7)?,
            file_size_bytes: row.get::<_, i64>(8)?.max(0) as u64,
            width: row.get(9)?,
            height: row.get(10)?,
            fps: row.get(11)?,
            codec: row.get(12)?,
            favorite: row.get::<_, i64>(13)? != 0,
            clip_type: row
                .get::<_, String>(18)
                .unwrap_or_else(|_| "clip".to_string()),
            tags: serde_json::from_str(&tags_json).unwrap_or_default(),
            tracks: serde_json::from_str(&tracks_json).unwrap_or_default(),
            edits: serde_json::from_str(&edits_json).unwrap_or_default(),
            bookmarks: serde_json::from_str(&bookmarks_json).unwrap_or_default(),
        })
    }

    pub fn list_projects(&self) -> Result<Vec<crate::project::ProjectRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, created_at, updated_at, document_json
             FROM projects
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let doc_json: String = row.get(4)?;
            let document = serde_json::from_str(&doc_json).unwrap_or_default();
            Ok(crate::project::ProjectRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                document,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<crate::project::ProjectRecord>> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, created_at, updated_at, document_json
                 FROM projects WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        match row {
            Some((id, name, created_at, updated_at, doc_json)) => {
                let document = serde_json::from_str(&doc_json).with_context(|| {
                    format!("project '{name}' ({id}) contains corrupted document JSON")
                })?;
                Ok(Some(crate::project::ProjectRecord {
                    id,
                    name,
                    created_at,
                    updated_at,
                    document,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn save_project(&self, project: &crate::project::ProjectRecord) -> Result<()> {
        let doc_json = serde_json::to_string(&project.document)?;
        self.conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at, document_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 updated_at = excluded.updated_at,
                 document_json = excluded.document_json",
            params![
                project.id,
                project.name,
                project.created_at,
                project.updated_at,
                doc_json,
            ],
        )?;
        Ok(())
    }

    pub fn delete_project(&self, id: &str) -> Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtitles::{SubtitleExportPayload, SubtitleStyle, SubtitleWord};

    #[test]
    fn clip_edits_and_subtitles_roundtrip() {
        let dir = std::env::temp_dir().join(format!("clippy-db-test-{}", uuid::Uuid::new_v4()));
        let db = ClippyDb::open(&dir.join("test.db")).expect("open test db");
        let clip = ClipRecord {
            id: "clip-1".to_string(),
            title: "Test Clip".to_string(),
            game_name: "Rocket League".to_string(),
            process_name: "RocketLeague.exe".to_string(),
            file_path: "C:\\fake\\clip.mp4".to_string(),
            thumbnail_path: None,
            created_at: "2026-12-16T00:00:00Z".to_string(),
            duration_secs: 30.0,
            file_size_bytes: 1024,
            width: 2560,
            height: 1440,
            fps: 120,
            codec: "h264".to_string(),
            favorite: false,
            clip_type: "clip".to_string(),
            tags: vec![],
            tracks: vec![],
            edits: ClipEdits::default(),
            bookmarks: vec![],
        };
        db.insert_clip(&clip).expect("insert clip");

        let mut volumes = HashMap::new();
        volumes.insert("comms".to_string(), 0.5);
        let mut mutes = HashMap::new();
        mutes.insert("mic".to_string(), true);

        let edits = ClipEdits {
            trim_start: 2.5,
            trim_end: Some(25.0),
            track_volumes: volumes,
            track_mutes: mutes,
            cut_ranges: vec![CutRange {
                start: 10.0,
                end: 12.5,
            }],
            subtitles: Some(SubtitleExportPayload {
                words: vec![SubtitleWord {
                    text: "Nice".to_string(),
                    start_secs: 1.0,
                    end_secs: 1.4,
                }],
                style: SubtitleStyle {
                    enabled: true,
                    ..SubtitleStyle::default()
                },
            }),
            privacy_boxes: vec![PrivacyBox {
                id: "box-1".to_string(),
                x: 0.72,
                y: 0.05,
                w: 0.24,
                h: 0.18,
                style: PrivacyBoxStyle::Frosted,
            }],
            ..ClipEdits::default()
        };
        db.save_clip_edits("clip-1", &edits).expect("save edits");

        let loaded = db.get_clip("clip-1").expect("get").expect("exists");
        assert_eq!(loaded.edits.trim_start, 2.5);
        assert_eq!(loaded.edits.trim_end, Some(25.0));
        assert_eq!(loaded.edits.cut_ranges.len(), 1);
        assert_eq!(loaded.edits.track_mutes.get("mic"), Some(&true));
        let subs = loaded.edits.subtitles.expect("subtitles persisted");
        assert!(subs.style.enabled);
        assert_eq!(subs.words.len(), 1);
        assert_eq!(subs.words[0].text, "Nice");
        assert_eq!(loaded.edits.privacy_boxes.len(), 1);
        assert_eq!(loaded.edits.privacy_boxes[0].style, PrivacyBoxStyle::Frosted);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_edits_json_without_subtitles_loads_cleanly() {
        let raw = r#"{"trim_start":1.0,"trim_end":20.0,"track_volumes":{},"track_mutes":{}}"#;
        let parsed: ClipEdits = serde_json::from_str(raw).expect("deserialize legacy edits");
        assert_eq!(parsed.trim_start, 1.0);
        assert!(parsed.cut_ranges.is_empty());
        assert!(parsed.subtitles.is_none());
        assert!(parsed.privacy_boxes.is_empty());
    }
}
