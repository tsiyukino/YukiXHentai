//! Startup cache maintenance.
//!
//! The browse database and the image caches are kept between launches so the
//! app opens warm (the last feed and its thumbnails show instantly). This pass
//! keeps them bounded instead: it runs once, on a background thread, a few
//! seconds after launch so it never competes with the first screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::db::DbState;
use crate::images::ThumbCache;

pub struct MaintenancePlan {
    pub cache_dir: PathBuf,
    /// Cap for thumbs/ + page-thumbs/ together.
    pub thumb_cache_max_bytes: u64,
    /// Cap for originals/ (the reader cache).
    pub read_cache_max_bytes: i64,
    /// Browse galleries not seen for this many days are forgotten unless the
    /// user read or favourited them.
    pub gallery_retention_days: i64,
}

pub fn spawn(db: Arc<DbState>, plan: MaintenancePlan) {
    let _ = std::thread::Builder::new()
        .name("cache-maintenance".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let started = std::time::Instant::now();
            run(&db, &plan);
            tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "cache maintenance done");
        });
}

pub fn run(db: &DbState, plan: &MaintenancePlan) {
    let thumbs = ThumbCache::new(plan.cache_dir.clone());

    // 1. Forget stale browse galleries and their thumbnails.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let cutoff = now - plan.gallery_retention_days.max(1) * 86_400;
    match db.prune_stale_galleries(cutoff) {
        Ok(gids) => {
            for gid in &gids {
                let _ = std::fs::remove_file(thumbs.path_for_gid(*gid));
                let _ = std::fs::remove_dir_all(plan.cache_dir.join("page-thumbs").join(gid.to_string()));
            }
            if !gids.is_empty() {
                tracing::info!(count = gids.len(), "pruned stale galleries");
            }
        }
        Err(e) => tracing::warn!(error = %e, "gallery prune failed"),
    }

    // 2. Reader cache: drop index rows whose files vanished, then enforce the cap.
    if let Err(e) = db.read_cache_reconcile() {
        tracing::warn!(error = %e, "read cache reconcile failed");
    }
    match db.read_cache_evict_lru(plan.read_cache_max_bytes) {
        Ok(evicted) => {
            for (_, path) in evicted {
                let _ = std::fs::remove_file(path);
            }
        }
        Err(e) => tracing::warn!(error = %e, "read cache eviction failed"),
    }

    // 3. Thumbnail caches: oldest files go first once over the cap.
    let removed = trim_dirs_to_size(
        &[plan.cache_dir.join("thumbs"), plan.cache_dir.join("page-thumbs")],
        plan.thumb_cache_max_bytes,
    );
    if removed > 0 {
        tracing::info!(count = removed, "trimmed thumbnail cache");
    }

    // 4. Any thumb_path whose file is gone (trimmed above, or cleared by the OS)
    //    is reset so the grid re-downloads it instead of showing a broken image.
    match db.thumb_paths() {
        Ok(rows) => {
            let missing: Vec<i64> = rows
                .into_iter()
                .filter(|(_, p)| !Path::new(p).exists())
                .map(|(gid, _)| gid)
                .collect();
            if let Err(e) = db.clear_thumb_paths(&missing) {
                tracing::warn!(error = %e, "clearing missing thumb paths failed");
            }
        }
        Err(e) => tracing::warn!(error = %e, "listing thumb paths failed"),
    }

    let _ = db.checkpoint();
}

/// Delete the least recently modified files under `dirs` until their combined
/// size is at most 90% of `max_bytes`. Returns the number of files removed.
pub fn trim_dirs_to_size(dirs: &[PathBuf], max_bytes: u64) -> usize {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for dir in dirs {
        collect_files(dir, &mut files);
    }
    let total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max_bytes {
        return 0;
    }
    let target = max_bytes / 10 * 9;
    files.sort_by_key(|f| f.0);
    let mut running = total;
    let mut removed = 0;
    for (_, size, path) in files {
        if running <= target {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            running = running.saturating_sub(size);
            removed += 1;
        }
    }
    // Remove now-empty shard folders (best effort; non-empty ones fail harmlessly).
    for dir in dirs {
        remove_empty_dirs(dir);
    }
    removed
}

fn collect_files(dir: &Path, out: &mut Vec<(SystemTime, u64, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_files(&entry.path(), out);
        } else if meta.is_file() {
            let when = meta.accessed().or_else(|_| meta.modified()).unwrap_or(UNIX_EPOCH);
            out.push((when, meta.len(), entry.path()));
        }
    }
}

fn remove_empty_dirs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            remove_empty_dirs(&p);
            let _ = std::fs::remove_dir(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_removes_oldest_until_under_cap() {
        let dir = std::env::temp_dir().join(format!("yx-trim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("ab");
        std::fs::create_dir_all(&sub).unwrap();
        for i in 0..10 {
            let p = sub.join(format!("{}.jpg", i));
            std::fs::write(&p, vec![0u8; 1000]).unwrap();
            let t = UNIX_EPOCH + Duration::from_secs(1_000_000 + i * 10);
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_times(std::fs::FileTimes::new().set_accessed(t).set_modified(t)).unwrap();
        }
        // 10 KB on disk, cap 5 KB -> trims to <= 4.5 KB, oldest first.
        let removed = trim_dirs_to_size(&[dir.clone()], 5000);
        assert_eq!(removed, 6);
        for i in 0..6 {
            assert!(!sub.join(format!("{}.jpg", i)).exists());
        }
        for i in 6..10 {
            assert!(sub.join(format!("{}.jpg", i)).exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
