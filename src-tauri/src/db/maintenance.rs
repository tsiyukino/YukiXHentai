//! Housekeeping queries used by the startup cache maintenance pass
//! (see `crate::maintenance`). The browse database is kept between launches,
//! so these keep it from growing without bound.

use rusqlite::params;

use super::DbState;

impl DbState {
    /// Delete browse galleries last seen before `cutoff` (unix seconds) that the
    /// user has no tie to: never read, not in history, not a cloud favorite and
    /// not a local gallery. Tags and page lists go with them (FK cascade), and
    /// their FTS rows are removed explicitly (the FTS table is contentless).
    /// Returns the gids removed so their thumbnails can be deleted too.
    pub fn prune_stale_galleries(&self, cutoff: i64) -> Result<Vec<i64>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let gids: Vec<i64> = {
            let mut stmt = conn
                .prepare(
                    "SELECT gid FROM galleries
                     WHERE updated_at < ?1
                       AND is_local = 0
                       AND gid NOT IN (SELECT gid FROM reading_progress)
                       AND gid NOT IN (SELECT gid FROM reading_sessions)
                       AND gid NOT IN (SELECT gid FROM cloud_favorites)",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff], |row| row.get::<_, i64>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            rows
        };
        if gids.is_empty() {
            return Ok(gids);
        }
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut del_fts = tx
                .prepare_cached("DELETE FROM galleries_fts WHERE rowid = ?1")
                .map_err(|e| e.to_string())?;
            let mut del_gal = tx
                .prepare_cached("DELETE FROM galleries WHERE gid = ?1")
                .map_err(|e| e.to_string())?;
            let mut del_idx = tx
                .prepare_cached("DELETE FROM read_cache_index WHERE cache_key LIKE ?1")
                .map_err(|e| e.to_string())?;
            for gid in &gids {
                del_fts.execute(params![gid]).map_err(|e| e.to_string())?;
                del_gal.execute(params![gid]).map_err(|e| e.to_string())?;
                del_idx
                    .execute(params![format!("{}\\_%", gid)])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(gids)
    }

    /// All (gid, thumb_path) pairs that point at a cached thumbnail file.
    pub fn thumb_paths(&self) -> Result<Vec<(i64, String)>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT gid, thumb_path FROM galleries WHERE thumb_path IS NOT NULL AND is_local = 0")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    /// Forget the cached thumbnail path of these galleries (the file is gone),
    /// so the grid asks for a fresh download instead of showing a broken image.
    pub fn clear_thumb_paths(&self, gids: &[i64]) -> Result<(), String> {
        if gids.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare_cached("UPDATE galleries SET thumb_path = NULL WHERE gid = ?1")
                .map_err(|e| e.to_string())?;
            for gid in gids {
                stmt.execute(params![gid]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Drop read-cache index rows (and the matching `gallery_pages.image_path`)
    /// whose file no longer exists on disk, e.g. because the OS cleared the
    /// cache folder. Returns how many rows were removed.
    pub fn read_cache_reconcile(&self) -> Result<usize, String> {
        let entries: Vec<(String, String)> = {
            let conn = self.reader.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn
                .prepare("SELECT cache_key, file_path FROM read_cache_index")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            rows
        };
        let missing: Vec<String> = entries
            .into_iter()
            .filter(|(_, path)| !std::path::Path::new(path).exists())
            .map(|(key, _)| key)
            .collect();
        if missing.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for key in &missing {
            tx.execute("DELETE FROM read_cache_index WHERE cache_key = ?1", params![key])
                .map_err(|e| e.to_string())?;
            if let Some((gid, pidx)) = key.split_once('_') {
                if let (Ok(gid), Ok(pidx)) = (gid.parse::<i64>(), pidx.parse::<i32>()) {
                    tx.execute(
                        "UPDATE gallery_pages SET image_path = NULL WHERE gid = ?1 AND page_index = ?2",
                        params![gid, pidx],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(missing.len())
    }

    /// Distinct folders of legacy local galleries stored in this database
    /// (new installs keep local galleries in library.db). Used to extend the
    /// asset protocol scope so their pages keep loading.
    pub fn legacy_local_folders(&self) -> Result<Vec<String>, String> {
        let conn = self.reader.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT DISTINCT local_folder FROM galleries WHERE is_local = 1 AND local_folder IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    /// Fold the WAL back into the main file. Cheap, unlike VACUUM.
    pub fn checkpoint(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Gallery;

    fn gallery(gid: i64) -> Gallery {
        Gallery {
            gid,
            token: format!("tok{}", gid),
            title: format!("Gallery {}", gid),
            title_jpn: None,
            category: "Manga".into(),
            thumb_url: "https://example.invalid/t.jpg".into(),
            thumb_path: None,
            uploader: None,
            posted: 0,
            rating: 4.0,
            file_count: 10,
            file_size: None,
            tags: vec![],
            is_local: None,
            description: None,
            origin: None,
            remote_gid: None,
        }
    }

    #[test]
    fn prune_keeps_read_and_recent_galleries() {
        let dir = std::env::temp_dir().join(format!("yx-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = DbState::open(dir.clone()).unwrap();
        db.upsert_galleries_browse(&[gallery(1), gallery(2), gallery(3)]).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            // 1 and 2 are old; 3 is fresh.
            conn.execute("UPDATE galleries SET updated_at = 100 WHERE gid IN (1, 2)", []).unwrap();
            // 2 has reading progress, so it must survive.
            conn.execute(
                "INSERT INTO reading_progress (gid, last_page_read, total_pages, last_read_at, is_completed) VALUES (2, 1, 10, 100, 0)",
                [],
            )
            .unwrap();
        }
        let removed = db.prune_stale_galleries(1000).unwrap();
        assert_eq!(removed, vec![1]);
        let left: Vec<i64> = db.get_galleries_by_gids(&[1, 2, 3]).unwrap().iter().map(|g| g.gid).collect();
        assert_eq!(left, vec![2, 3]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
