# Configuration
> Last updated: 2026-03-21 (storage section) | Affects: src-tauri/src/config/

Config file: `{platform_config_dir}/yukixhentai/config.toml`
- Windows: `%APPDATA%/yukixhentai/config.toml`
- Linux: `~/.config/yukixhentai/config.toml`
- macOS: `~/Library/Application Support/yukixhentai/config.toml`
- iOS: `<app-sandbox>/Library/Application Support/yukixhentai/config.toml` (dirs crate applies macOS convention; directory is created by lib.rs on startup)

## [auth] section

### auth.ipb_member_id
- **Type:** `Option<String>`
- **Default:** `None`
- **Used by:** `config/`, `commands/login`, `commands/get_auth_status`
- **Notes:** ExHentai session cookie. Cleared on logout.

### auth.ipb_pass_hash
- **Type:** `Option<String>`
- **Default:** `None`
- **Used by:** `config/`, `commands/login`, `commands/get_auth_status`
- **Notes:** ExHentai session cookie. Cleared on logout.

### auth.igneous
- **Type:** `Option<String>`
- **Default:** `None`
- **Used by:** `config/`, `commands/login`, `commands/get_auth_status`
- **Notes:** ExHentai session cookie. Cleared on logout.

## ConfigState (Tauri managed state)
- **Signature:** `struct ConfigState { config: Mutex<AppConfig>, path: PathBuf }`
- **Used by:** all IPC commands via `State<'_, ConfigState>`
- **Notes:** Loaded once at app startup from disk. Written on every mutation (login/logout, UI settings).

## [ui] section

### ui.detail_preview_size
- **Type:** `u32`
- **Default:** `120`
- **Range:** 80–200
- **Used by:** `commands/get_detail_preview_size`, `commands/set_detail_preview_size`
- **Notes:** Detail panel page preview thumbnail size in px. Persisted via `set_detail_preview_size` IPC.

### ui.theme
- **Type:** `String`
- **Default:** `"light"`
- **Values:** `"light"` | `"dark"`
- **Used by:** `commands/get_theme`, `commands/set_theme`
- **Notes:** Color theme. Applied via `data-theme` attribute on `<html>`. Persisted via `set_theme` IPC. Invalid values fall back to `"light"`.

## [storage] section

### storage.cache_dir
- **Type:** `Option<String>`
- **Default:** `None` (uses platform default: `{cache_dir}/yukixhentai/cache/`)
- **Used by:** `commands/get_cache_dir`, `commands/set_cache_dir`
- **Notes:** Custom cache directory for thumbnails, page thumbnails, and originals. None = platform default. The app caches inside an app-owned subfolder `{cache_dir}/YukiXHentai Cache/` (`config::CUSTOM_CACHE_SUBDIR`, resolved by `StorageConfig::effective_cache_dir`), so clearing the cache never touches the user's own files. Read at startup; Settings offers a restart (`relaunch_app`). Set via `set_cache_dir` IPC.
- **Windows note:** On Windows `dirs::cache_dir() == dirs::data_local_dir()`, so the extra `/cache/` suffix ensures cache files (`thumbs/`, `page-thumbs/`, `originals/`) never share a directory with permanent data (`library/`). Clearing the cache can never delete library files.
- **iOS note:** Custom path is ignored — iOS sandbox restricts all writes to the app container. Default resolves to `<app-sandbox>/Library/Caches/yukixhentai/cache/`.
- **Lifetime:** Kept between launches on every platform (no exit wipe). Bounded at startup by `maintenance` (see `storage.thumb_cache_max_mb`, `storage.read_cache_max_mb`, `storage.gallery_retention_days`).

### storage.read_cache_max_mb
- **Type:** `u64`
- **Default:** `512`
- **Range:** 128–4096
- **Used by:** `commands/get_read_cache_stats`, `commands/set_read_cache_max_mb`
- **Notes:** Maximum size of the originals (full-size images) read cache in megabytes. LRU eviction runs after each new save. Set via `set_read_cache_max_mb` IPC.

### storage.library_dir
- **Type:** `Option<String>`
- **Default:** `None` (uses `{data_local_dir}/yukixhentai/library/`)
- **Used by:** `library::library_dir`, `commands/confirm_import_local_folder`, `commands/get_library_dir`, `commands/set_library_dir`, `download::local_queue` worker
- **Notes:** Root directory for locally-imported galleries. Each gallery gets a subfolder `{gid}_{sanitized_title}/`. None = default location. Set via `set_library_dir` IPC. Read at startup (library.db and the download queue open it once); Settings offers a restart (`relaunch_app`).
- **iOS note:** Custom path not supported — iOS sandbox prevents access to arbitrary filesystem paths. Default resolves to `<app-sandbox>/Library/Application Support/yukixhentai/library/`.

### storage.thumb_cache_max_mb
- **Type:** `u64`
- **Default:** `1024`
- **Range:** 128–8192
- **Used by:** `lib.rs` → `maintenance::run`
- **Notes:** Cap for `thumbs/` + `page-thumbs/` together. At startup, least recently used files are deleted until the total is under 90% of the cap; DB `thumb_path`s pointing at deleted files are reset. Set from Settings → Storage via `get_storage_limits` / `set_thumb_cache_max_mb`.

### storage.gallery_retention_days
- **Type:** `i64`
- **Default:** `30`
- **Range:** 1–365
- **Used by:** `lib.rs` → `maintenance::run` (`db::prune_stale_galleries`)
- **Notes:** Browse galleries whose `updated_at` is older than this are deleted at startup, unless they have reading progress, reading sessions or a cloud favorite, or are local. Set from Settings → Storage via `get_storage_limits` / `set_gallery_retention_days`.

## [history] section

### history.retention_days
- **Type:** `i64`
- **Default:** `7`
- **Used by:** `lib.rs` exit handler (`db::clean_old_reading_history`)
- **Notes:** Reading sessions and orphaned reading_progress older than this many days are deleted on app exit. `0` = keep forever. Search history is never auto-cleaned by this setting.
