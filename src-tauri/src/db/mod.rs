pub mod library;
mod maintenance;

use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{
    CloudFavorite, FavoriteFolder, FilterParams, FilterPreset, Gallery, GalleryMetadataPatch,
    GalleryPage, GalleryPageEntry, LocalPage, ReadProgress, ReadingSession, SearchHistoryEntry,
    SortDirection, SortParams, Tag, TagSuggestion,
};

const CURRENT_SCHEMA_VERSION: i32 = 13;

/// Thread-safe database handle, stored as Tauri managed state.
pub struct DbState {
    /// Read-write connection. All writes go through here.
    pub conn: Mutex<Connection>,
    /// Read-only connection for hot list queries (grid, search, reader pages,
    /// history). WAL lets it read while `conn` is writing, so scrolling the
    /// grid never waits behind a batch of thumbnail-path updates.
    reader: Mutex<Connection>,
}

impl DbState {
    /// Open (or create) the database and run migrations.
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        let db_path = data_dir.join("yukixhentai.db");
        let conn = Connection::open(&db_path).map_err(|e| e.to_string())?;

        // Enable WAL mode for better concurrent read performance.
        conn.execute_batch("PRAGMA journal_mode=WAL;")
            .map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA foreign_keys=ON;")
            .map_err(|e| e.to_string())?;
        apply_performance_pragmas(&conn)?;

        // Migrations must finish before the read connection is opened so it
        // sees the final schema.
        let mut state = Self {
            conn: Mutex::new(conn),
            reader: Mutex::new(Connection::open_in_memory().map_err(|e| e.to_string())?),
        };
        state.run_migrations()?;
        let reader = Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|e| e.to_string())?;
        apply_performance_pragmas(&reader)?;
        state.reader = Mutex::new(reader);
        Ok(state)
    }

    fn run_migrations(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER NOT NULL
            );",
        )
        .map_err(|e| e.to_string())?;

        let version: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_version",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;

        if version < 1 {
            conn.execute_batch(MIGRATION_V1).map_err(|e| e.to_string())?;
            conn.execute("INSERT INTO schema_version (version) VALUES (?1)", params![1])
                .map_err(|e| e.to_string())?;
        }

        if version < 2 {
            conn.execute_batch(MIGRATION_V2).map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE schema_version SET version = ?1",
                params![2],
            )
            .map_err(|e| e.to_string())?;
        }

        if version < 3 {
            conn.execute_batch(MIGRATION_V3).map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE schema_version SET version = ?1",
                params![3],
            )
            .map_err(|e| e.to_string())?;
        }

        if version < 4 {
            conn.execute_batch(MIGRATION_V4).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![4])
                .map_err(|e| e.to_string())?;
        }

        if version < 5 {
            conn.execute_batch(MIGRATION_V5).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![5])
                .map_err(|e| e.to_string())?;
        }

        if version < 6 {
            conn.execute_batch(MIGRATION_V6).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![6])
                .map_err(|e| e.to_string())?;
        }

        if version < 7 {
            conn.execute_batch(MIGRATION_V7).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![7])
                .map_err(|e| e.to_string())?;
        }

        if version < 8 {
            conn.execute_batch(MIGRATION_V8).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![8])
                .map_err(|e| e.to_string())?;
        }

        if version < 9 {
            conn.execute_batch(MIGRATION_V9).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![9])
                .map_err(|e| e.to_string())?;
        }

        if version < 10 {
            conn.execute_batch(MIGRATION_V10).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![10])
                .map_err(|e| e.to_string())?;
        }

        if version < 11 {
            conn.execute_batch(MIGRATION_V11).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![11])
                .map_err(|e| e.to_string())?;
        }

        if version < 12 {
            conn.execute_batch(MIGRATION_V12).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![12])
                .map_err(|e| e.to_string())?;
        }

        if version < 13 {
            conn.execute_batch(MIGRATION_V13).map_err(|e| e.to_string())?;
            conn.execute("UPDATE schema_version SET version = ?1", params![13])
                .map_err(|e| e.to_string())?;
        }

        assert!(
            CURRENT_SCHEMA_VERSION == 13,
            "Add new migration branches above when bumping CURRENT_SCHEMA_VERSION"
        );

        Ok(())
    }

    /// Delete reading sessions (and orphaned reading_progress) older than `days` days.
    /// Called on exit based on `history.retention_days` config. 0 = keep forever.
    pub fn clean_old_reading_history(&self, days: i64) -> Result<(), String> {
        if days <= 0 {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cutoff = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
            - days * 86400;
        // Delete old sessions.
        conn.execute(
            "DELETE FROM reading_sessions WHERE opened_at < ?1",
            rusqlite::params![cutoff],
        ).map_err(|e| e.to_string())?;
        // Clean up reading_progress for galleries with no remaining sessions and no recent progress.
        conn.execute(
            "DELETE FROM reading_progress WHERE gid NOT IN (SELECT DISTINCT gid FROM reading_sessions) AND last_read_at < ?1",
            rusqlite::params![cutoff],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Upsert a gallery and its tags with a specific metadata source.
    /// `metadata_source` should be "browse" or "api".
    ///
    /// All statements run in ONE transaction. Previously each statement (gallery
    /// row, tag delete, one insert per tag, FTS delete + insert) was its own
    /// implicit transaction with its own fsync — ~20 disk syncs per gallery,
    /// ~500 per listing page.
    pub fn upsert_gallery_with_source(&self, gallery: &Gallery, metadata_source: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        upsert_gallery_on(&tx, gallery, metadata_source)?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Upsert a whole listing page (browse source) in a single transaction.
    /// Same per-gallery semantics as `upsert_gallery_browse`.
    pub fn upsert_galleries_browse(&self, galleries: &[Gallery]) -> Result<(), String> {
        if galleries.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for gallery in galleries {
            upsert_gallery_browse_on(&tx, gallery)?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Upsert a gallery from browse results.
    /// Only overwrites metadata if the existing source is NOT 'api' (richer data preserved).
    pub fn upsert_gallery_browse(&self, gallery: &Gallery) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        upsert_gallery_browse_on(&tx, gallery)?;
        tx.commit().map_err(|e| e.to_string())
    }
}

/// Connection-level tuning shared by both databases.
/// WAL + synchronous=NORMAL is the standard SQLite recommendation: still
/// crash-safe for the database file, but commits no longer fsync every time.
pub(crate) fn apply_performance_pragmas(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "PRAGMA synchronous=NORMAL;
         PRAGMA temp_store=MEMORY;
         PRAGMA cache_size=-16000;",
    )
    .map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Browse upsert on an existing connection/transaction.
fn upsert_gallery_browse_on(conn: &Connection, gallery: &Gallery) -> Result<(), String> {
    // Check if we already have API-enriched data for this gallery.
    let existing_source: Option<String> = conn
        .prepare_cached("SELECT metadata_source FROM galleries WHERE gid = ?1")
        .and_then(|mut stmt| stmt.query_row(params![gallery.gid], |row| row.get::<_, String>(0)).optional())
        .map_err(|e| e.to_string())?;

    if existing_source.as_deref() == Some("api") {
        // Already enriched — only update thumb_url/thumb_path (browse may have fresher thumbnails).
        conn.prepare_cached(
            "UPDATE galleries SET thumb_url = ?1, thumb_path = COALESCE(?2, galleries.thumb_path), updated_at = ?4 WHERE gid = ?3",
        )
        .and_then(|mut stmt| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            stmt.execute(params![gallery.thumb_url, gallery.thumb_path, gallery.gid, now])
        })
        .map_err(|e| e.to_string())?;
        return Ok(());
    }

    upsert_gallery_on(conn, gallery, "browse")
}

/// Gallery + tags + FTS upsert on an existing connection/transaction.
fn upsert_gallery_on(conn: &Connection, gallery: &Gallery, metadata_source: &str) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    conn.execute(
        "INSERT INTO galleries (gid, token, title, title_jpn, category, thumb_url, thumb_path, uploader, posted, rating, file_count, file_size, metadata_source, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(gid) DO UPDATE SET
            token=excluded.token, title=excluded.title, title_jpn=excluded.title_jpn,
            category=excluded.category, thumb_url=excluded.thumb_url,
            thumb_path=COALESCE(excluded.thumb_path, galleries.thumb_path),
            uploader=COALESCE(excluded.uploader, galleries.uploader),
            posted=excluded.posted, rating=excluded.rating,
            file_count=excluded.file_count,
            file_size=COALESCE(excluded.file_size, galleries.file_size),
            metadata_source=excluded.metadata_source,
            updated_at=excluded.updated_at",
        params![
            gallery.gid,
            gallery.token,
            gallery.title,
            gallery.title_jpn,
            gallery.category,
            gallery.thumb_url,
            gallery.thumb_path,
            gallery.uploader,
            gallery.posted,
            gallery.rating,
            gallery.file_count,
            gallery.file_size,
            metadata_source,
            now,
        ],
    )
    .map_err(|e| e.to_string())?;

    // Replace tags: delete old, insert new.
    conn.execute("DELETE FROM gallery_tags WHERE gid = ?1", params![gallery.gid])
        .map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare_cached("INSERT INTO gallery_tags (gid, namespace, name) VALUES (?1, ?2, ?3)")
        .map_err(|e| e.to_string())?;
    for tag in &gallery.tags {
        stmt.execute(params![gallery.gid, tag.namespace, tag.name])
            .map_err(|e| e.to_string())?;
    }
    drop(stmt);

    // Update FTS index.
    let tags_str: String = gallery
        .tags
        .iter()
        .map(|t| format!("{}:{}", t.namespace, t.name))
        .collect::<Vec<_>>()
        .join(" ");

    // Delete old FTS entry (if any), then insert new one.
    conn.execute(
        "DELETE FROM galleries_fts WHERE rowid = ?1",
        params![gallery.gid],
    )
    .map_err(|e| e.to_string())?;

    conn.execute(
        "INSERT INTO galleries_fts(rowid, title, title_jpn, tags) VALUES (?1, ?2, ?3, ?4)",
        params![
            gallery.gid,
            gallery.title,
            gallery.title_jpn.as_deref().unwrap_or(""),
            tags_str,
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

impl DbState {

    /// Upsert a gallery and its tags. Replaces existing data for the same gid.
    /// Legacy method — uses "api" source for backward compatibility with fetch_gallery_metadata.
    pub fn upsert_gallery(&self, gallery: &Gallery) -> Result<(), String> {
        self.upsert_gallery_with_source(gallery, "api")
    }

    /// Get galleries that need enrichment (metadata_source = 'browse'), ordered by most recently updated first.
    pub fn get_galleries_needing_enrichment(&self, limit: i64) -> Result<Vec<(i64, String)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT gid, token FROM galleries WHERE metadata_source = 'browse' ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    /// Update the local thumbnail path for a gallery.
    pub fn set_thumb_path(&self, gid: i64, path: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE galleries SET thumb_path = ?1 WHERE gid = ?2",
            params![path, gid],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get a page of galleries ordered by posted date descending.
    pub fn get_galleries(&self, offset: i64, limit: i64) -> Result<GalleryPage, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;

        let total_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM galleries", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare(
                "SELECT gid, token, title, title_jpn, category, thumb_url, thumb_path,
                        uploader, posted, rating, file_count, file_size, is_local, description
                 FROM galleries
                 ORDER BY posted DESC
                 LIMIT ?1 OFFSET ?2",
            )
            .map_err(|e| e.to_string())?;

        let gallery_rows: Vec<Gallery> = stmt
            .query_map(params![limit, offset], |row| {
                Ok(Gallery {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    title: row.get(2)?,
                    title_jpn: row.get(3)?,
                    category: row.get(4)?,
                    thumb_url: row.get(5)?,
                    thumb_path: row.get(6)?,
                    uploader: row.get(7)?,
                    posted: row.get(8)?,
                    rating: row.get(9)?,
                    file_count: row.get(10)?,
                    file_size: row.get(11)?,
                    is_local: row.get(12)?,
                    description: row.get(13)?,
                    origin: None,
                    remote_gid: None,
                    tags: Vec::new(), // filled below
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // Load tags for each gallery.
        let mut tag_stmt = conn
            .prepare("SELECT namespace, name FROM gallery_tags WHERE gid = ?1")
            .map_err(|e| e.to_string())?;

        let mut galleries = gallery_rows;
        for gallery in &mut galleries {
            let tags: Vec<Tag> = tag_stmt
                .query_map(params![gallery.gid], |row| {
                    Ok(Tag {
                        namespace: row.get(0)?,
                        name: row.get(1)?,
                    })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            gallery.tags = tags;
        }

        Ok(GalleryPage {
            galleries,
            total_count,
        })
    }

    /// Get galleries by a list of gids, preserving the input order.
    pub fn get_galleries_by_gids(&self, gids: &[i64]) -> Result<Vec<Gallery>, String> {
        if gids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let placeholders: Vec<String> = gids.iter().enumerate().map(|(i, _)| format!("?{}", i + 1)).collect();
        let sql = format!(
            "SELECT gid, token, title, title_jpn, category, thumb_url, thumb_path,
                    uploader, posted, rating, file_count, file_size, is_local, description
             FROM galleries WHERE gid IN ({})",
            placeholders.join(", ")
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let param_refs: Vec<Box<dyn rusqlite::types::ToSql>> =
            gids.iter().map(|g| Box::new(*g) as Box<dyn rusqlite::types::ToSql>).collect();
        let refs: Vec<&dyn rusqlite::types::ToSql> = param_refs.iter().map(|p| p.as_ref()).collect();
        let rows: Vec<Gallery> = stmt
            .query_map(rusqlite::params_from_iter(&refs), |row| {
                Ok(Gallery {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    title: row.get(2)?,
                    title_jpn: row.get(3)?,
                    category: row.get(4)?,
                    thumb_url: row.get(5)?,
                    thumb_path: row.get(6)?,
                    uploader: row.get(7)?,
                    posted: row.get(8)?,
                    rating: row.get(9)?,
                    file_count: row.get(10)?,
                    file_size: row.get(11)?,
                    is_local: row.get(12)?,
                    description: row.get(13)?,
                    origin: None,
                    remote_gid: None,
                    tags: Vec::new(),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // Load all tags in one query (was one query per gallery).
        let tag_sql = format!(
            "SELECT gid, namespace, name FROM gallery_tags WHERE gid IN ({}) ORDER BY rowid",
            placeholders.join(", ")
        );
        let mut tag_stmt = conn.prepare(&tag_sql).map_err(|e| e.to_string())?;
        let mut tags_by_gid: std::collections::HashMap<i64, Vec<Tag>> = std::collections::HashMap::new();
        let tag_rows = tag_stmt
            .query_map(rusqlite::params_from_iter(&refs), |row| {
                Ok((row.get::<_, i64>(0)?, Tag { namespace: row.get(1)?, name: row.get(2)? }))
            })
            .map_err(|e| e.to_string())?;
        for r in tag_rows {
            let (gid, tag) = r.map_err(|e| e.to_string())?;
            tags_by_gid.entry(gid).or_default().push(tag);
        }

        let mut by_gid: std::collections::HashMap<i64, Gallery> = rows
            .into_iter()
            .map(|mut g| {
                g.tags = tags_by_gid.remove(&g.gid).unwrap_or_default();
                (g.gid, g)
            })
            .collect();

        // Re-order to match input gid order.
        let mut ordered = Vec::with_capacity(gids.len());
        for &gid in gids {
            if let Some(g) = by_gid.remove(&gid) {
                ordered.push(g);
            }
        }
        Ok(ordered)
    }

    /// Search galleries using filter params, sort params, and pagination.
    pub fn search_galleries(
        &self,
        filter: &FilterParams,
        sort: &SortParams,
        offset: i64,
        limit: i64,
    ) -> Result<GalleryPage, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;

        let mut where_clauses: Vec<String> = Vec::new();
        let mut params_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        let mut joins = String::new();
        let mut param_idx = 1u32;

        // FTS5 free text search — join on matching rowids.
        if let Some(ref q) = filter.query {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                joins.push_str(&format!(
                    " INNER JOIN galleries_fts ON galleries_fts.rowid = g.gid AND galleries_fts MATCH ?{}",
                    param_idx
                ));
                params_values.push(Box::new(trimmed.to_string()));
                param_idx += 1;
            }
        }

        // Tag include: gallery must have ALL specified tags.
        for tag in &filter.tags_include {
            where_clauses.push(format!(
                "EXISTS (SELECT 1 FROM gallery_tags gt WHERE gt.gid = g.gid AND gt.namespace = ?{} AND gt.name = ?{})",
                param_idx, param_idx + 1
            ));
            params_values.push(Box::new(tag.namespace.clone()));
            params_values.push(Box::new(tag.name.clone()));
            param_idx += 2;
        }

        // Tag exclude: gallery must NOT have any of these tags.
        for tag in &filter.tags_exclude {
            where_clauses.push(format!(
                "NOT EXISTS (SELECT 1 FROM gallery_tags gt WHERE gt.gid = g.gid AND gt.namespace = ?{} AND gt.name = ?{})",
                param_idx, param_idx + 1
            ));
            params_values.push(Box::new(tag.namespace.clone()));
            params_values.push(Box::new(tag.name.clone()));
            param_idx += 2;
        }

        // Category filter.
        if !filter.categories.is_empty() {
            let placeholders: Vec<String> = filter
                .categories
                .iter()
                .enumerate()
                .map(|(i, _)| format!("?{}", param_idx + i as u32))
                .collect();
            where_clauses.push(format!("g.category IN ({})", placeholders.join(", ")));
            for cat in &filter.categories {
                params_values.push(Box::new(cat.clone()));
                param_idx += 1;
            }
        }

        // Rating range.
        if let Some(min) = filter.rating_min {
            where_clauses.push(format!("g.rating >= ?{}", param_idx));
            params_values.push(Box::new(min));
            param_idx += 1;
        }
        if let Some(max) = filter.rating_max {
            where_clauses.push(format!("g.rating <= ?{}", param_idx));
            params_values.push(Box::new(max));
            param_idx += 1;
        }

        // Page count range.
        if let Some(min) = filter.pages_min {
            where_clauses.push(format!("g.file_count >= ?{}", param_idx));
            params_values.push(Box::new(min));
            param_idx += 1;
        }
        if let Some(max) = filter.pages_max {
            where_clauses.push(format!("g.file_count <= ?{}", param_idx));
            params_values.push(Box::new(max));
            param_idx += 1;
        }

        // Date range.
        if let Some(min) = filter.date_min {
            where_clauses.push(format!("g.posted >= ?{}", param_idx));
            params_values.push(Box::new(min));
            param_idx += 1;
        }
        if let Some(max) = filter.date_max {
            where_clauses.push(format!("g.posted <= ?{}", param_idx));
            params_values.push(Box::new(max));
            param_idx += 1;
        }

        // Language filter (tag-based: "language:<value>").
        if let Some(ref lang) = filter.language {
            where_clauses.push(format!(
                "EXISTS (SELECT 1 FROM gallery_tags gt WHERE gt.gid = g.gid AND gt.namespace = 'language' AND gt.name = ?{})",
                param_idx
            ));
            params_values.push(Box::new(lang.clone()));
            param_idx += 1;
        }

        // Uploader filter.
        if let Some(ref uploader) = filter.uploader {
            where_clauses.push(format!("g.uploader = ?{}", param_idx));
            params_values.push(Box::new(uploader.clone()));
            param_idx += 1;
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_clauses.join(" AND "))
        };

        // Sort.
        let allowed_sort_fields = ["posted", "rating", "file_count", "title", "category", "gid"];
        let order_sql = if sort.fields.is_empty() {
            "ORDER BY g.posted DESC".to_string()
        } else {
            let parts: Vec<String> = sort
                .fields
                .iter()
                .filter(|f| allowed_sort_fields.contains(&f.field.as_str()))
                .map(|f| {
                    let dir = match f.direction {
                        SortDirection::Asc => "ASC",
                        SortDirection::Desc => "DESC",
                    };
                    format!("g.{} {}", f.field, dir)
                })
                .collect();
            if parts.is_empty() {
                "ORDER BY g.posted DESC".to_string()
            } else {
                format!("ORDER BY {}", parts.join(", "))
            }
        };

        // Count query.
        let count_sql = format!(
            "SELECT COUNT(*) FROM galleries g{joins}{where_sql}",
            joins = joins,
            where_sql = where_sql
        );

        // Data query.
        let data_sql = format!(
            "SELECT g.gid, g.token, g.title, g.title_jpn, g.category, g.thumb_url, g.thumb_path,
                    g.uploader, g.posted, g.rating, g.file_count, g.file_size, g.is_local, g.description
             FROM galleries g{joins}{where_sql}
             {order_sql}
             LIMIT ?{limit_idx} OFFSET ?{offset_idx}",
            joins = joins,
            where_sql = where_sql,
            order_sql = order_sql,
            limit_idx = param_idx,
            offset_idx = param_idx + 1,
        );

        // Build rusqlite param refs.
        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            params_values.iter().map(|p| p.as_ref()).collect();

        // Count.
        let total_count: i64 = conn
            .query_row(&count_sql, rusqlite::params_from_iter(&param_refs), |row| {
                row.get(0)
            })
            .map_err(|e| format!("Count query failed: {}", e))?;

        // Data with pagination params appended.
        let mut all_params = params_values;
        all_params.push(Box::new(limit));
        all_params.push(Box::new(offset));
        let all_param_refs: Vec<&dyn rusqlite::types::ToSql> =
            all_params.iter().map(|p| p.as_ref()).collect();

        let mut stmt = conn
            .prepare(&data_sql)
            .map_err(|e| format!("Prepare failed: {}", e))?;

        let gallery_rows: Vec<Gallery> = stmt
            .query_map(rusqlite::params_from_iter(&all_param_refs), |row| {
                Ok(Gallery {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    title: row.get(2)?,
                    title_jpn: row.get(3)?,
                    category: row.get(4)?,
                    thumb_url: row.get(5)?,
                    thumb_path: row.get(6)?,
                    uploader: row.get(7)?,
                    posted: row.get(8)?,
                    rating: row.get(9)?,
                    file_count: row.get(10)?,
                    file_size: row.get(11)?,
                    is_local: row.get(12)?,
                    description: row.get(13)?,
                    origin: None,
                    remote_gid: None,
                    tags: Vec::new(),
                })
            })
            .map_err(|e| format!("Query failed: {}", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // Load tags for each gallery.
        let mut tag_stmt = conn
            .prepare("SELECT namespace, name FROM gallery_tags WHERE gid = ?1")
            .map_err(|e| e.to_string())?;

        let mut galleries = gallery_rows;
        for gallery in &mut galleries {
            let tags: Vec<Tag> = tag_stmt
                .query_map(params![gallery.gid], |row| {
                    Ok(Tag {
                        namespace: row.get(0)?,
                        name: row.get(1)?,
                    })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            gallery.tags = tags;
        }

        Ok(GalleryPage {
            galleries,
            total_count,
        })
    }

    // ── Filter presets CRUD ───────────────────────────────────────────────

    pub fn save_preset(
        &self,
        name: &str,
        filter: &FilterParams,
        sort: &SortParams,
    ) -> Result<FilterPreset, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let filter_json = serde_json::to_string(filter).map_err(|e| e.to_string())?;
        let sort_json = serde_json::to_string(sort).map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO filter_presets (name, filter_json, sort_json) VALUES (?1, ?2, ?3)",
            params![name, filter_json, sort_json],
        )
        .map_err(|e| e.to_string())?;

        let id = conn.last_insert_rowid();
        Ok(FilterPreset {
            id,
            name: name.to_string(),
            filter: filter.clone(),
            sort: sort.clone(),
        })
    }

    pub fn get_presets(&self) -> Result<Vec<FilterPreset>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, name, filter_json, sort_json FROM filter_presets ORDER BY name")
            .map_err(|e| e.to_string())?;

        let presets = stmt
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let name: String = row.get(1)?;
                let filter_json: String = row.get(2)?;
                let sort_json: String = row.get(3)?;
                Ok((id, name, filter_json, sort_json))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        presets
            .into_iter()
            .map(|(id, name, fj, sj)| {
                let filter: FilterParams =
                    serde_json::from_str(&fj).map_err(|e| e.to_string())?;
                let sort: SortParams = serde_json::from_str(&sj).map_err(|e| e.to_string())?;
                Ok(FilterPreset {
                    id,
                    name,
                    filter,
                    sort,
                })
            })
            .collect()
    }

    pub fn delete_preset(&self, id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM filter_presets WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ── Gallery pages ─────────────────────────────────────────────────────

    /// Check if we already have cached page URLs for this gallery.
    pub fn has_gallery_pages(&self, gid: i64) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM gallery_pages WHERE gid = ?1",
                params![gid],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(count > 0)
    }

    /// Store page URLs for a gallery (bulk insert, replaces existing).
    /// Each tuple: (page_index, page_url, thumb_url, imgkey).
    pub fn set_gallery_pages(
        &self,
        gid: i64,
        pages: &[(i32, String, Option<String>, Option<String>)],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM gallery_pages WHERE gid = ?1", params![gid])
            .map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "INSERT INTO gallery_pages (gid, page_index, page_url, thumb_url, imgkey) VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(|e| e.to_string())?;
        for (idx, url, thumb, imgkey) in pages {
            stmt.execute(params![gid, idx, url, thumb, imgkey])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Upsert page entries for a gallery (insert or update individual pages).
    /// Unlike set_gallery_pages which replaces all pages, this inserts/updates only the given pages.
    /// Each tuple: (page_index, page_url, thumb_url, imgkey).
    pub fn upsert_gallery_pages(
        &self,
        gid: i64,
        pages: &[(i32, String, Option<String>, Option<String>)],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "INSERT OR REPLACE INTO gallery_pages (gid, page_index, page_url, thumb_url, imgkey) VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(|e| e.to_string())?;
        for (idx, url, thumb, imgkey) in pages {
            stmt.execute(params![gid, idx, url, thumb, imgkey])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Store the showkey for a gallery (extracted from the detail page JS).
    pub fn set_gallery_showkey(&self, gid: i64, showkey: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE galleries SET showkey = ?1 WHERE gid = ?2",
            params![showkey, gid],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get the showkey for a gallery.
    pub fn get_gallery_showkey(&self, gid: i64) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT showkey FROM galleries WHERE gid = ?1",
            params![gid],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
        .map(|opt| opt.flatten())
    }

    /// Get all page entries for a gallery.
    pub fn get_gallery_pages(&self, gid: i64) -> Result<Vec<GalleryPageEntry>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT page_index, page_url, image_path, thumb_url, imgkey FROM gallery_pages WHERE gid = ?1 ORDER BY page_index",
            )
            .map_err(|e| e.to_string())?;
        let pages = stmt
            .query_map(params![gid], |row| {
                Ok(GalleryPageEntry {
                    page_index: row.get(0)?,
                    page_url: row.get(1)?,
                    image_path: row.get(2)?,
                    thumb_url: row.get(3)?,
                    imgkey: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(pages)
    }

    /// Update the cached image path for a specific page.
    pub fn set_page_image_path(&self, gid: i64, page_index: i32, path: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE gallery_pages SET image_path = ?1 WHERE gid = ?2 AND page_index = ?3",
            params![path, gid, page_index],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Clear all cached file paths from the database (thumb_path on galleries, image_path on pages).
    pub fn clear_all_cache_paths(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("UPDATE galleries SET thumb_path = NULL", [])
            .map_err(|e| e.to_string())?;
        conn.execute("UPDATE gallery_pages SET image_path = NULL", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ── Reading progress ──────────────────────────────────────────────────

    pub fn get_read_progress(&self, gid: i64) -> Result<Option<ReadProgress>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT gid, last_page_read, total_pages, last_read_at, is_completed
                 FROM reading_progress WHERE gid = ?1",
            )
            .map_err(|e| e.to_string())?;
        let result = stmt
            .query_row(params![gid], |row| {
                Ok(ReadProgress {
                    gid: row.get(0)?,
                    last_page_read: row.get(1)?,
                    total_pages: row.get(2)?,
                    last_read_at: row.get(3)?,
                    is_completed: row.get::<_, i32>(4)? != 0,
                })
            })
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(result)
    }

    pub fn update_read_progress(&self, progress: &ReadProgress) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO reading_progress (gid, last_page_read, total_pages, last_read_at, is_completed)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(gid) DO UPDATE SET
                last_page_read = excluded.last_page_read,
                total_pages = excluded.total_pages,
                last_read_at = excluded.last_read_at,
                is_completed = excluded.is_completed",
            params![
                progress.gid,
                progress.last_page_read,
                progress.total_pages,
                progress.last_read_at,
                progress.is_completed as i32,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get read progress for multiple galleries at once (for grid display).
    pub fn get_read_progress_batch(&self, gids: &[i64]) -> Result<Vec<ReadProgress>, String> {
        if gids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let placeholders: Vec<String> = gids.iter().enumerate().map(|(i, _)| format!("?{}", i + 1)).collect();
        let sql = format!(
            "SELECT gid, last_page_read, total_pages, last_read_at, is_completed
             FROM reading_progress WHERE gid IN ({})",
            placeholders.join(", ")
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let param_refs: Vec<Box<dyn rusqlite::types::ToSql>> =
            gids.iter().map(|g| Box::new(*g) as Box<dyn rusqlite::types::ToSql>).collect();
        let refs: Vec<&dyn rusqlite::types::ToSql> = param_refs.iter().map(|p| p.as_ref()).collect();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(&refs), |row| {
                Ok(ReadProgress {
                    gid: row.get(0)?,
                    last_page_read: row.get(1)?,
                    total_pages: row.get(2)?,
                    last_read_at: row.get(3)?,
                    is_completed: row.get::<_, i32>(4)? != 0,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    // ── Reading sessions ──────────────────────────────────────────────────

    pub fn start_reading_session(&self, gid: i64, opened_at: i64) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO reading_sessions (gid, opened_at, pages_read) VALUES (?1, ?2, 0)",
            params![gid, opened_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn end_reading_session(&self, session_id: i64, closed_at: i64, pages_read: i32) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE reading_sessions SET closed_at = ?1, pages_read = ?2 WHERE id = ?3",
            params![closed_at, pages_read, session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_reading_history(&self, limit: i64, offset: i64) -> Result<Vec<ReadingSession>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, gid, opened_at, closed_at, pages_read
                 FROM reading_sessions ORDER BY opened_at DESC LIMIT ?1 OFFSET ?2",
            )
            .map_err(|e| e.to_string())?;
        let sessions = stmt
            .query_map(params![limit, offset], |row| {
                Ok(ReadingSession {
                    id: row.get(0)?,
                    gid: row.get(1)?,
                    opened_at: row.get(2)?,
                    closed_at: row.get(3)?,
                    pages_read: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(sessions)
    }

    // ── Search history ───────────────────────────────────────────────────

    /// Add a search query to history. Deduplicates by updating timestamp if same query exists.
    pub fn add_search_history(&self, query: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        // Delete existing entry with same query (case-insensitive) to avoid duplicates.
        conn.execute(
            "DELETE FROM search_history WHERE LOWER(query) = LOWER(?1)",
            params![query],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO search_history (query, searched_at) VALUES (?1, ?2)",
            params![query, now],
        )
        .map_err(|e| e.to_string())?;

        // Keep only the last 20 entries.
        conn.execute(
            "DELETE FROM search_history WHERE id NOT IN (SELECT id FROM search_history ORDER BY searched_at DESC LIMIT 20)",
            [],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Get recent search history entries (most recent first).
    pub fn get_search_history(&self, limit: i64) -> Result<Vec<SearchHistoryEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, query, searched_at FROM search_history ORDER BY searched_at DESC LIMIT ?1")
            .map_err(|e| e.to_string())?;
        let entries = stmt
            .query_map(params![limit], |row| {
                Ok(SearchHistoryEntry {
                    id: row.get(0)?,
                    query: row.get(1)?,
                    searched_at: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(entries)
    }

    /// Clear all search history.
    pub fn clear_search_history(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM search_history", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ── Favorites ────────────────────────────────────────────────────────

    /// Upsert a cloud favorite entry (add or update folder/note for a gallery).
    pub fn upsert_cloud_favorite(&self, fav: &CloudFavorite) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO cloud_favorites (gid, token, favcat, favnote, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(gid) DO UPDATE SET
                token=excluded.token, favcat=excluded.favcat,
                favnote=excluded.favnote, added_at=excluded.added_at",
            params![fav.gid, fav.token, fav.favcat as i32, fav.favnote, fav.added_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Remove a cloud favorite entry.
    pub fn remove_cloud_favorite(&self, gid: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM cloud_favorites WHERE gid = ?1", params![gid])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get favorite status for a single gallery. Returns None if not favorited.
    pub fn get_cloud_favorite(&self, gid: i64) -> Result<Option<CloudFavorite>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT gid, token, favcat, favnote, added_at FROM cloud_favorites WHERE gid = ?1",
            params![gid],
            |row| {
                Ok(CloudFavorite {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    favcat: row.get::<_, i32>(2)? as u8,
                    favnote: row.get(3)?,
                    added_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// List all cloud favorites ordered by added_at DESC.
    pub fn list_cloud_favorites(&self) -> Result<Vec<CloudFavorite>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT gid, token, favcat, favnote, added_at FROM cloud_favorites ORDER BY added_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CloudFavorite {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    favcat: row.get::<_, i32>(2)? as u8,
                    favnote: row.get(3)?,
                    added_at: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    /// Upsert favorite folder info (name + count).
    pub fn upsert_favorite_folder(&self, folder: &FavoriteFolder) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO favorite_folders (idx, name, count)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(idx) DO UPDATE SET name=excluded.name, count=excluded.count",
            params![folder.index as i32, folder.name, folder.count],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get all favorite folders ordered by index.
    pub fn get_favorite_folders(&self) -> Result<Vec<FavoriteFolder>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT idx, name, count FROM favorite_folders ORDER BY idx ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(FavoriteFolder {
                    index: row.get::<_, i32>(0)? as u8,
                    name: row.get(1)?,
                    count: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    // ── Read cache index ──────────────────────────────────────────────────

    /// Upsert a read cache index entry.
    pub fn read_cache_upsert(&self, cache_key: &str, file_path: &str, size_bytes: i64, last_access: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO read_cache_index (cache_key, file_path, size_bytes, last_access)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(cache_key) DO UPDATE SET
                file_path=excluded.file_path, size_bytes=excluded.size_bytes, last_access=excluded.last_access",
            params![cache_key, file_path, size_bytes, last_access],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Bump the last_access timestamp for a cache entry.
    pub fn read_cache_touch(&self, cache_key: &str, last_access: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE read_cache_index SET last_access = ?1 WHERE cache_key = ?2",
            params![last_access, cache_key],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get total size and count of read cache.
    /// Returns (total_bytes, file_count).
    pub fn read_cache_stats(&self) -> Result<(i64, i64), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let (total_bytes, file_count): (i64, i64) = conn
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0), COUNT(*) FROM read_cache_index",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        Ok((total_bytes, file_count))
    }

    /// Evict the least-recently-used entries until total is under max_bytes.
    /// Returns list of (cache_key, file_path) pairs that were evicted.
    pub fn read_cache_evict_lru(&self, max_bytes: i64) -> Result<Vec<(String, String)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Get current total.
        let total_bytes: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM read_cache_index",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;

        if total_bytes <= max_bytes {
            return Ok(Vec::new());
        }

        // Collect entries ordered by oldest access first until we've identified enough to evict.
        let mut stmt = conn
            .prepare("SELECT cache_key, file_path, size_bytes FROM read_cache_index ORDER BY last_access ASC")
            .map_err(|e| e.to_string())?;

        let rows: Vec<(String, String, i64)> = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut evicted = Vec::new();
        let mut running_total = total_bytes;
        for (key, path, size) in rows {
            if running_total <= max_bytes {
                break;
            }
            evicted.push((key, path));
            running_total -= size;
        }

        // Delete evicted entries from DB, and forget their cached path in
        // gallery_pages so the reader re-downloads instead of showing a broken image.
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for (key, _) in &evicted {
            tx.execute("DELETE FROM read_cache_index WHERE cache_key = ?1", params![key])
                .map_err(|e| e.to_string())?;
            if let Some((gid_str, pidx_str)) = key.split_once('_') {
                if let (Ok(gid), Ok(pidx)) = (gid_str.parse::<i64>(), pidx_str.parse::<i32>()) {
                    tx.execute(
                        "UPDATE gallery_pages SET image_path = NULL WHERE gid = ?1 AND page_index = ?2",
                        params![gid, pidx],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;

        Ok(evicted)
    }

    /// Delete all entries from read_cache_index.
    /// Returns list of file_paths to delete from disk.
    pub fn read_cache_clear_all(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT file_path FROM read_cache_index")
            .map_err(|e| e.to_string())?;
        let paths: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM read_cache_index", [])
            .map_err(|e| e.to_string())?;
        Ok(paths)
    }

    /// Clear read cache index and unlink image_path in gallery_pages for tracked entries.
    /// Returns (paths_to_delete, bytes_freed).
    pub fn read_cache_clear_and_unlink(&self) -> Result<(Vec<String>, i64), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT cache_key, file_path, size_bytes FROM read_cache_index")
            .map_err(|e| e.to_string())?;
        let rows: Vec<(String, String, i64)> = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);

        let total_bytes: i64 = rows.iter().map(|(_, _, s)| s).sum();
        let paths: Vec<String> = rows.iter().map(|(_, p, _)| p.clone()).collect();

        // Unlink image_path in gallery_pages for entries we're evicting.
        // Cache key format is "{gid}_{page_index}".
        for (key, _, _) in &rows {
            if let Some((gid_str, pidx_str)) = key.split_once('_') {
                if let (Ok(gid), Ok(pidx)) = (gid_str.parse::<i64>(), pidx_str.parse::<i32>()) {
                    let _ = conn.execute(
                        "UPDATE gallery_pages SET image_path = NULL WHERE gid = ?1 AND page_index = ?2",
                        params![gid, pidx],
                    );
                }
            }
        }

        conn.execute("DELETE FROM read_cache_index", [])
            .map_err(|e| e.to_string())?;

        Ok((paths, total_bytes))
    }

    // ── Local gallery CRUD ────────────────────────────────────────────────

    /// Get a gallery by gid. Returns None if not found.
    pub fn get_gallery_by_gid(&self, gid: i64) -> Result<Option<Gallery>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let result = conn
            .query_row(
                "SELECT gid, token, title, title_jpn, category, thumb_url, thumb_path,
                        uploader, posted, rating, file_count, file_size, is_local, description,
                        origin, remote_gid
                 FROM galleries WHERE gid = ?1",
                params![gid],
                |row| {
                    Ok(Gallery {
                        gid: row.get(0)?,
                        token: row.get(1)?,
                        title: row.get(2)?,
                        title_jpn: row.get(3)?,
                        category: row.get(4)?,
                        thumb_url: row.get(5)?,
                        thumb_path: row.get(6)?,
                        uploader: row.get(7)?,
                        posted: row.get(8)?,
                        rating: row.get(9)?,
                        file_count: row.get(10)?,
                        file_size: row.get(11)?,
                        is_local: row.get(12)?,
                        description: row.get(13)?,
                        origin: row.get(14)?,
                        remote_gid: row.get(15)?,
                        tags: Vec::new(),
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        if let Some(mut g) = result {
            let mut tag_stmt = conn
                .prepare("SELECT namespace, name FROM gallery_tags WHERE gid = ?1")
                .map_err(|e| e.to_string())?;
            let tags: Vec<Tag> = tag_stmt
                .query_map(params![gid], |row| {
                    Ok(Tag { namespace: row.get(0)?, name: row.get(1)? })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            g.tags = tags;
            Ok(Some(g))
        } else {
            Ok(None)
        }
    }

    /// Mark a gallery as local (or non-local).
    pub fn set_gallery_is_local(&self, gid: i64, is_local: bool, local_folder: Option<&str>) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE galleries SET is_local = ?1, local_folder = ?2 WHERE gid = ?3",
            params![is_local as i32, local_folder, gid],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Get a page of local galleries (is_local=1) ordered by posted DESC.
    pub fn get_local_galleries(&self, offset: i64, limit: i64) -> Result<GalleryPage, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        let total_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM galleries WHERE is_local = 1", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare(
                "SELECT gid, token, title, title_jpn, category, thumb_url, thumb_path,
                        uploader, posted, rating, file_count, file_size, is_local, description,
                        origin, remote_gid
                 FROM galleries WHERE is_local = 1
                 ORDER BY posted DESC
                 LIMIT ?1 OFFSET ?2",
            )
            .map_err(|e| e.to_string())?;

        let gallery_rows: Vec<Gallery> = stmt
            .query_map(params![limit, offset], |row| {
                Ok(Gallery {
                    gid: row.get(0)?,
                    token: row.get(1)?,
                    title: row.get(2)?,
                    title_jpn: row.get(3)?,
                    category: row.get(4)?,
                    thumb_url: row.get(5)?,
                    thumb_path: row.get(6)?,
                    uploader: row.get(7)?,
                    posted: row.get(8)?,
                    rating: row.get(9)?,
                    file_count: row.get(10)?,
                    file_size: row.get(11)?,
                    is_local: row.get(12)?,
                    description: row.get(13)?,
                    origin: row.get(14)?,
                    remote_gid: row.get(15)?,
                    tags: Vec::new(),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // Load tags (gallery_tags UNION local_tags) for each gallery.
        let mut tag_stmt = conn
            .prepare(
                "SELECT namespace, name FROM gallery_tags WHERE gid = ?1
                 UNION SELECT namespace, name FROM local_tags WHERE gid = ?1",
            )
            .map_err(|e| e.to_string())?;

        let mut galleries = gallery_rows;
        for gallery in &mut galleries {
            let tags: Vec<Tag> = tag_stmt
                .query_map(params![gallery.gid], |row| {
                    Ok(Tag { namespace: row.get(0)?, name: row.get(1)? })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            gallery.tags = tags;
        }

        Ok(GalleryPage { galleries, total_count })
    }

    /// Get all local pages for a gallery from local_gallery_pages.
    pub fn get_local_gallery_pages(&self, gid: i64) -> Result<Vec<LocalPage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT gid, page_index, file_path, source_url, width, height
                 FROM local_gallery_pages WHERE gid = ?1 ORDER BY page_index",
            )
            .map_err(|e| e.to_string())?;
        let pages = stmt
            .query_map(params![gid], |row| {
                Ok(LocalPage {
                    gid: row.get(0)?,
                    page_index: row.get(1)?,
                    file_path: row.get(2)?,
                    source_url: row.get(3)?,
                    width: row.get(4)?,
                    height: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(pages)
    }

    /// Update gallery metadata fields. Only Some fields are updated.
    pub fn update_gallery_metadata(&self, gid: i64, patch: &GalleryMetadataPatch) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        if let Some(ref title) = patch.title {
            conn.execute("UPDATE galleries SET title = ?1 WHERE gid = ?2", params![title, gid])
                .map_err(|e| e.to_string())?;
        }
        if let Some(ref title_jpn) = patch.title_jpn {
            conn.execute("UPDATE galleries SET title_jpn = ?1 WHERE gid = ?2", params![title_jpn, gid])
                .map_err(|e| e.to_string())?;
        }
        if let Some(ref category) = patch.category {
            conn.execute("UPDATE galleries SET category = ?1 WHERE gid = ?2", params![category, gid])
                .map_err(|e| e.to_string())?;
        }
        if let Some(ref uploader) = patch.uploader {
            conn.execute("UPDATE galleries SET uploader = ?1 WHERE gid = ?2", params![uploader, gid])
                .map_err(|e| e.to_string())?;
        }
        if let Some(ref description) = patch.description {
            conn.execute("UPDATE galleries SET description = ?1 WHERE gid = ?2", params![description, gid])
                .map_err(|e| e.to_string())?;
        }

        // Tags: add new ones to local_tags, remove specified ones.
        if let Some(ref tags_add) = patch.tags_add {
            let mut stmt = conn
                .prepare(
                    "INSERT OR IGNORE INTO local_tags (gid, namespace, name) VALUES (?1, ?2, ?3)",
                )
                .map_err(|e| e.to_string())?;
            for tag in tags_add {
                stmt.execute(params![gid, tag.namespace, tag.name])
                    .map_err(|e| e.to_string())?;
            }
        }
        if let Some(ref tags_remove) = patch.tags_remove {
            for tag in tags_remove {
                conn.execute(
                    "DELETE FROM local_tags WHERE gid = ?1 AND namespace = ?2 AND name = ?3",
                    params![gid, tag.namespace, tag.name],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        Ok(())
    }

    /// Reorder local pages to match new_order (list of current page_index values in new order).
    pub fn reorder_local_pages(&self, gid: i64, new_order: &[i32]) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Load existing pages indexed by old page_index.
        let mut stmt = conn
            .prepare(
                "SELECT page_index, file_path, source_url, width, height
                 FROM local_gallery_pages WHERE gid = ?1 ORDER BY page_index",
            )
            .map_err(|e| e.to_string())?;
        let existing: Vec<(i32, String, Option<String>, Option<i32>, Option<i32>)> = stmt
            .query_map(params![gid], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);

        // Build a map from old page_index -> row data.
        use std::collections::HashMap;
        let by_idx: HashMap<i32, (String, Option<String>, Option<i32>, Option<i32>)> = existing
            .into_iter()
            .map(|(idx, fp, su, w, h)| (idx, (fp, su, w, h)))
            .collect();

        // Delete all and re-insert in new order.
        conn.execute("DELETE FROM local_gallery_pages WHERE gid = ?1", params![gid])
            .map_err(|e| e.to_string())?;

        let mut insert_stmt = conn
            .prepare(
                "INSERT INTO local_gallery_pages (gid, page_index, file_path, source_url, width, height)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .map_err(|e| e.to_string())?;

        for (new_idx, &old_idx) in new_order.iter().enumerate() {
            if let Some((fp, su, w, h)) = by_idx.get(&old_idx) {
                insert_stmt
                    .execute(params![gid, new_idx as i32, fp, su, w, h])
                    .map_err(|e| e.to_string())?;
            }
        }

        Ok(())
    }

    /// Insert new local pages into local_gallery_pages after insert_after_index.
    /// Pages after insert_after_index are renumbered to make room.
    /// Each tuple: (file_path, source_url, width, height).
    /// Returns the inserted LocalPage rows.
    pub fn insert_local_pages(
        &self,
        gid: i64,
        pages: &[(String, Option<String>, Option<i32>, Option<i32>)],
        insert_after_index: i32,
    ) -> Result<Vec<LocalPage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Shift existing pages that come after insert point.
        let shift_count = pages.len() as i32;
        conn.execute(
            "UPDATE local_gallery_pages SET page_index = page_index + ?1
             WHERE gid = ?2 AND page_index > ?3",
            params![shift_count, gid, insert_after_index],
        )
        .map_err(|e| e.to_string())?;

        let mut result = Vec::with_capacity(pages.len());
        let mut stmt = conn
            .prepare(
                "INSERT INTO local_gallery_pages (gid, page_index, file_path, source_url, width, height)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .map_err(|e| e.to_string())?;

        for (i, (fp, su, w, h)) in pages.iter().enumerate() {
            let new_idx = insert_after_index + 1 + i as i32;
            stmt.execute(params![gid, new_idx, fp, su, w, h])
                .map_err(|e| e.to_string())?;
            result.push(LocalPage {
                gid,
                page_index: new_idx,
                file_path: fp.clone(),
                source_url: su.clone(),
                width: *w,
                height: *h,
            });
        }

        Ok(result)
    }

    /// Remove a local page. Optionally delete the file on disk.
    /// Renumbers remaining pages to fill the gap.
    pub fn remove_local_page(&self, gid: i64, page_index: i32) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Get the file path before deleting.
        let file_path: Option<String> = conn
            .query_row(
                "SELECT file_path FROM local_gallery_pages WHERE gid = ?1 AND page_index = ?2",
                params![gid, page_index],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        conn.execute(
            "DELETE FROM local_gallery_pages WHERE gid = ?1 AND page_index = ?2",
            params![gid, page_index],
        )
        .map_err(|e| e.to_string())?;

        // Renumber pages after the deleted one.
        conn.execute(
            "UPDATE local_gallery_pages SET page_index = page_index - 1
             WHERE gid = ?1 AND page_index > ?2",
            params![gid, page_index],
        )
        .map_err(|e| e.to_string())?;

        Ok(file_path)
    }

    /// Upsert a local gallery (insert or update), setting is_local=1.
    /// Uses the gallery's gid as primary key. Also upserts local_tags.
    pub fn upsert_local_gallery(&self, gallery: &Gallery, local_folder: &str, description: Option<&str>) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        conn.execute(
            "INSERT INTO galleries (gid, token, title, title_jpn, category, thumb_url, thumb_path,
                                    uploader, posted, rating, file_count, file_size,
                                    metadata_source, updated_at, is_local, local_folder, description,
                                    origin, remote_gid)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'local', ?13, 1, ?14, ?15, ?16, ?17)
             ON CONFLICT(gid) DO UPDATE SET
                token=excluded.token, title=excluded.title, title_jpn=excluded.title_jpn,
                category=excluded.category, thumb_url=excluded.thumb_url,
                thumb_path=COALESCE(excluded.thumb_path, galleries.thumb_path),
                uploader=COALESCE(excluded.uploader, galleries.uploader),
                posted=excluded.posted, rating=excluded.rating,
                file_count=excluded.file_count,
                file_size=COALESCE(excluded.file_size, galleries.file_size),
                metadata_source='local', updated_at=excluded.updated_at,
                is_local=1, local_folder=excluded.local_folder,
                description=COALESCE(excluded.description, galleries.description),
                origin=COALESCE(excluded.origin, galleries.origin),
                remote_gid=COALESCE(excluded.remote_gid, galleries.remote_gid)",
            params![
                gallery.gid, gallery.token, gallery.title, gallery.title_jpn,
                gallery.category, gallery.thumb_url, gallery.thumb_path,
                gallery.uploader, gallery.posted, gallery.rating,
                gallery.file_count, gallery.file_size,
                now, local_folder, description,
                gallery.origin, gallery.remote_gid,
            ],
        )
        .map_err(|e| e.to_string())?;

        // Replace local_tags.
        conn.execute("DELETE FROM local_tags WHERE gid = ?1", params![gallery.gid])
            .map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare("INSERT OR IGNORE INTO local_tags (gid, namespace, name) VALUES (?1, ?2, ?3)")
            .map_err(|e| e.to_string())?;
        for tag in &gallery.tags {
            stmt.execute(params![gallery.gid, tag.namespace, tag.name])
                .map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    /// Autocomplete tag suggestions matching the given prefix/substring.
    /// Queries the gallery_tags table with LIKE matching on name and namespace:name.
    /// Returns up to `limit` distinct (namespace, name) pairs ordered by name.
    pub fn search_tags_autocomplete(&self, query: &str, limit: i64) -> Result<Vec<TagSuggestion>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let pattern = format!("%{}%", query.to_lowercase());
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT namespace, name FROM gallery_tags \
                 WHERE LOWER(name) LIKE ?1 OR LOWER(namespace || ':' || name) LIKE ?1 \
                 ORDER BY name LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let suggestions = stmt
            .query_map(params![pattern, limit], |row| {
                Ok(TagSuggestion {
                    namespace: row.get(0)?,
                    name: row.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        Ok(suggestions)
    }
}

// ---------------------------------------------------------------------------
// Migration SQL
// ---------------------------------------------------------------------------

const MIGRATION_V1: &str = "
CREATE TABLE galleries (
    gid         INTEGER PRIMARY KEY,
    token       TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    title_jpn   TEXT,
    category    TEXT    NOT NULL DEFAULT 'Unknown',
    thumb_url   TEXT    NOT NULL,
    thumb_path  TEXT,
    uploader    TEXT,
    posted      INTEGER NOT NULL DEFAULT 0,
    rating      REAL    NOT NULL DEFAULT 0.0,
    file_count  INTEGER NOT NULL DEFAULT 0,
    file_size   INTEGER
);

CREATE INDEX idx_galleries_posted ON galleries(posted DESC);
CREATE INDEX idx_galleries_category ON galleries(category);
CREATE INDEX idx_galleries_rating ON galleries(rating DESC);

CREATE TABLE gallery_tags (
    gid       INTEGER NOT NULL REFERENCES galleries(gid) ON DELETE CASCADE,
    namespace TEXT    NOT NULL,
    name      TEXT    NOT NULL,
    PRIMARY KEY (gid, namespace, name)
);

CREATE INDEX idx_gallery_tags_name ON gallery_tags(namespace, name);
";

const MIGRATION_V2: &str = "
-- FTS5 virtual table for full-text search across titles and tags.
-- content='' makes it an external-content table (we manage content ourselves).
CREATE VIRTUAL TABLE IF NOT EXISTS galleries_fts USING fts5(
    title,
    title_jpn,
    tags,
    content='',
    contentless_delete=1,
    tokenize='unicode61'
);

-- Populate FTS from existing data.
INSERT INTO galleries_fts(rowid, title, title_jpn, tags)
SELECT g.gid,
       g.title,
       COALESCE(g.title_jpn, ''),
       COALESCE((SELECT GROUP_CONCAT(gt.namespace || ':' || gt.name, ' ')
                 FROM gallery_tags gt WHERE gt.gid = g.gid), '')
FROM galleries g;

-- Additional indexes for filter queries.
CREATE INDEX IF NOT EXISTS idx_galleries_uploader ON galleries(uploader);
CREATE INDEX IF NOT EXISTS idx_galleries_file_count ON galleries(file_count);
";

const MIGRATION_V3: &str = "
CREATE TABLE filter_presets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    filter_json TEXT    NOT NULL,
    sort_json   TEXT    NOT NULL
);
";

const MIGRATION_V4: &str = "
CREATE TABLE gallery_pages (
    gid         INTEGER NOT NULL REFERENCES galleries(gid) ON DELETE CASCADE,
    page_index  INTEGER NOT NULL,
    page_url    TEXT    NOT NULL,
    image_path  TEXT,
    PRIMARY KEY (gid, page_index)
);
";

const MIGRATION_V5: &str = "
CREATE TABLE reading_progress (
    gid             INTEGER PRIMARY KEY REFERENCES galleries(gid) ON DELETE CASCADE,
    last_page_read  INTEGER NOT NULL DEFAULT 0,
    total_pages     INTEGER NOT NULL DEFAULT 0,
    last_read_at    INTEGER NOT NULL DEFAULT 0,
    is_completed    INTEGER NOT NULL DEFAULT 0
);
";

const MIGRATION_V6: &str = "
CREATE TABLE reading_sessions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    gid         INTEGER NOT NULL REFERENCES galleries(gid) ON DELETE CASCADE,
    opened_at   INTEGER NOT NULL,
    closed_at   INTEGER,
    pages_read  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_reading_sessions_gid ON reading_sessions(gid);
CREATE INDEX idx_reading_sessions_opened ON reading_sessions(opened_at DESC);
";

const MIGRATION_V7: &str = "
ALTER TABLE gallery_pages ADD COLUMN thumb_url TEXT;
";

const MIGRATION_V8: &str = "
ALTER TABLE galleries ADD COLUMN showkey TEXT;
ALTER TABLE gallery_pages ADD COLUMN imgkey TEXT;
";

const MIGRATION_V9: &str = "
ALTER TABLE galleries ADD COLUMN metadata_source TEXT NOT NULL DEFAULT 'browse';
ALTER TABLE galleries ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
CREATE INDEX idx_galleries_metadata_source ON galleries(metadata_source);
";

const MIGRATION_V10: &str = "
CREATE TABLE search_history (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    query       TEXT    NOT NULL,
    searched_at INTEGER NOT NULL
);
CREATE INDEX idx_search_history_searched_at ON search_history(searched_at DESC);
";

const MIGRATION_V11: &str = "
CREATE TABLE cloud_favorites (
    gid         INTEGER PRIMARY KEY REFERENCES galleries(gid) ON DELETE CASCADE,
    token       TEXT    NOT NULL,
    favcat      INTEGER NOT NULL DEFAULT 0,
    favnote     TEXT    NOT NULL DEFAULT '',
    added_at    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_cloud_favorites_favcat ON cloud_favorites(favcat);
CREATE INDEX idx_cloud_favorites_added ON cloud_favorites(added_at DESC);

CREATE TABLE favorite_folders (
    idx     INTEGER PRIMARY KEY,
    name    TEXT    NOT NULL,
    count   INTEGER NOT NULL DEFAULT 0
);
";

const MIGRATION_V12: &str = "
CREATE TABLE read_cache_index (
    cache_key   TEXT    PRIMARY KEY,
    file_path   TEXT    NOT NULL,
    size_bytes  INTEGER NOT NULL DEFAULT 0,
    last_access INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_read_cache_last_access ON read_cache_index(last_access);

ALTER TABLE galleries ADD COLUMN description TEXT;
ALTER TABLE galleries ADD COLUMN is_local INTEGER NOT NULL DEFAULT 0;
ALTER TABLE galleries ADD COLUMN local_folder TEXT;

CREATE TABLE local_gallery_pages (
    gid         INTEGER NOT NULL REFERENCES galleries(gid) ON DELETE CASCADE,
    page_index  INTEGER NOT NULL,
    file_path   TEXT    NOT NULL,
    source_url  TEXT,
    width       INTEGER,
    height      INTEGER,
    PRIMARY KEY (gid, page_index)
);

CREATE TABLE local_tags (
    gid         INTEGER NOT NULL REFERENCES galleries(gid) ON DELETE CASCADE,
    namespace   TEXT    NOT NULL DEFAULT '',
    name        TEXT    NOT NULL,
    PRIMARY KEY (gid, namespace, name)
);

CREATE INDEX idx_galleries_is_local ON galleries(is_local);
";

const MIGRATION_V13: &str = "
ALTER TABLE galleries ADD COLUMN origin TEXT;
ALTER TABLE galleries ADD COLUMN remote_gid INTEGER;
CREATE INDEX idx_galleries_origin ON galleries(origin);
";

#[cfg(test)]
mod perf_tests {
    use super::*;

    fn gallery(gid: i64, tags: &[(&str, &str)]) -> Gallery {
        Gallery {
            gid,
            token: format!("t{}", gid),
            title: format!("Gallery {}", gid),
            title_jpn: None,
            category: "Manga".into(),
            thumb_url: format!("https://example.invalid/{}.jpg", gid),
            thumb_path: None,
            uploader: Some("u".into()),
            posted: 1_700_000_000 + gid,
            rating: 4.5,
            file_count: 10,
            file_size: None,
            tags: tags.iter().map(|(n, v)| Tag { namespace: n.to_string(), name: v.to_string() }).collect(),
            is_local: None,
            description: None,
            origin: None,
            remote_gid: None,
        }
    }

    fn temp_db() -> (DbState, PathBuf) {
        let dir = std::env::temp_dir().join(format!("yx-db-test-{}-{}", std::process::id(), rand_suffix()));
        (DbState::open(dir.clone()).expect("open db"), dir)
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    #[test]
    fn batch_upsert_and_ordered_read_back_with_tags() {
        let (db, dir) = temp_db();
        let page = vec![
            gallery(3, &[("artist", "a"), ("language", "english")]),
            gallery(1, &[("female", "x")]),
            gallery(2, &[]),
        ];
        db.upsert_galleries_browse(&page).unwrap();
        // Upserting again must replace tags, not duplicate them.
        db.upsert_galleries_browse(&page).unwrap();

        let got = db.get_galleries_by_gids(&[2, 3, 1, 99]).unwrap();
        assert_eq!(got.iter().map(|g| g.gid).collect::<Vec<_>>(), vec![2, 3, 1]);
        assert_eq!(got[0].tags.len(), 0);
        assert_eq!(got[1].tags.len(), 2);
        assert_eq!(got[1].tags[0].namespace, "artist");
        assert_eq!(got[2].tags[0].name, "x");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn browse_upsert_keeps_api_metadata() {
        let (db, dir) = temp_db();
        let mut api = gallery(7, &[("parody", "p")]);
        api.title = "API title".into();
        db.upsert_gallery(&api).unwrap();

        let mut browse = gallery(7, &[]);
        browse.title = "Browse title".into();
        browse.thumb_url = "https://example.invalid/new.jpg".into();
        db.upsert_galleries_browse(&[browse]).unwrap();

        let g = db.get_galleries_by_gids(&[7]).unwrap().remove(0);
        assert_eq!(g.title, "API title");
        assert_eq!(g.tags.len(), 1);
        assert_eq!(g.thumb_url, "https://example.invalid/new.jpg");
        let _ = std::fs::remove_dir_all(dir);
    }
}
