mod commands;
mod config;
mod db;
mod download;
mod http;
mod images;
mod library;
mod maintenance;
mod models;

use std::sync::Arc;

use commands::{DataLocalDir, DefaultCacheDir, DownloadCancellation, PageThumbCancellation, SpriteCache, SyncCursor};
use config::ConfigState;
use db::DbState;
use db::library::LibraryDbState;
use download::ImageDownloadQueue;
use download::local_queue::LocalDownloadQueue;
use http::{GdataRateLimiter, ImageHostLimiter, RateLimiter, SharedClient};
use images::{OriginalsCache, PageThumbCache, ThumbCache};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Structured logging. Default: warnings from dependencies, info from this
    // app. Override with RUST_LOG (e.g. RUST_LOG=yukixhentai_lib=debug).
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,yukixhentai_lib=info")),
        )
        .init();

    let config_dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("yukixhentai");

    let data_dir = dirs::data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("yukixhentai");

    // On Windows, dirs::cache_dir() == dirs::data_local_dir(), so appending "yukixhentai"
    // alone would put cache files in the same directory as permanent data (library/).
    // We add a "cache" subdirectory so that {data_dir}/cache/ and {data_dir}/library/
    // are always distinct and clearing the cache can never touch library files.
    let default_cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| data_dir.clone())
        .join("yukixhentai")
        .join("cache");

    // iOS: all paths must exist inside the app sandbox before use.
    // The dirs crate applies macOS conventions on iOS (Library/Application Support, Library/Caches)
    // but does not create the directories — we must do so explicitly.
    #[cfg(target_os = "ios")]
    {
        let _ = std::fs::create_dir_all(&config_dir);
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&default_cache_dir);
    }

    let config_state = ConfigState::load(config_dir.clone());

    // The cache folder in use: the user's choice (inside an app-owned
    // subfolder) or the platform default. Read once at startup; changing it in
    // Settings offers a restart.
    let cache_dir = {
        let config = config_state.config.lock().unwrap();
        config.storage.effective_cache_dir(&default_cache_dir)
    };
    let _ = std::fs::create_dir_all(&cache_dir);

    // One shared HTTP client (one connection pool) for the whole app, built from
    // the stored cookies if already logged in. login/logout replace it, and the
    // download queues read it per request.
    let shared_client = {
        let config = config_state.config.lock().unwrap();
        let initial = config.auth.to_cookies().and_then(|c| http::build_client(&c).ok());
        Arc::new(SharedClient::new(initial))
    };

    let db_state = DbState::open(data_dir.clone()).expect("Failed to open database");
    // library.db lives inside the library folder, not alongside yukixhentai.db.
    let library_dir_path = {
        let config = config_state.config.lock().unwrap();
        crate::library::library_dir(&config, &data_dir)
    };
    let library_db_state = LibraryDbState::open(library_dir_path).expect("Failed to open library database");
    let library_db_state_arc = Arc::new(library_db_state);
    let rate_limiter = RateLimiter::new(1000); // 1s minimum between requests
    let gdata_rate_limiter = GdataRateLimiter::new(4, 5); // 4 requests burst, then 5s cooldown
    let thumb_cache = ThumbCache::new(cache_dir.clone());
    let page_thumb_cache = PageThumbCache::new(cache_dir.clone());
    let originals_cache = OriginalsCache::new(cache_dir.clone());
    let sync_cursor = SyncCursor {
        next_url: std::sync::Mutex::new(None),
    };
    let page_thumb_cancellation = PageThumbCancellation {
        active_gid: std::sync::Mutex::new(None),
    };
    let download_cancellation = DownloadCancellation::new();
    let default_cache_dir_state = DefaultCacheDir {
        path: default_cache_dir.clone(),
    };
    let data_local_dir_state = DataLocalDir {
        path: data_dir.clone(),
    };

    // Wrap shared state in Arc for the download queue.
    let rate_limiter_arc = Arc::new(rate_limiter);
    let gdata_rate_limiter_arc = Arc::new(gdata_rate_limiter);
    let db_state_arc = Arc::new(db_state);
    let db_state_for_exit = db_state_arc.clone(); // kept for on-exit cleanup
    let (history_retention_days, maintenance_plan) = {
        let config = config_state.config.lock().unwrap();
        (
            config.history.retention_days,
            maintenance::MaintenancePlan {
                cache_dir: cache_dir.clone(),
                thumb_cache_max_bytes: config.storage.thumb_cache_max_mb.clamp(128, 8192) * 1024 * 1024,
                read_cache_max_bytes: (config.storage.read_cache_max_mb.clamp(128, 4096) * 1024 * 1024) as i64,
                gallery_retention_days: config.storage.gallery_retention_days.clamp(1, 365),
            },
        )
    };
    let image_limiter_arc = Arc::new(ImageHostLimiter::new());
    // Folders the webview may load images from (asset protocol), added at
    // runtime because the cache and library folders are user-configurable.
    let mut asset_dirs = vec![cache_dir.clone(), data_dir.clone(), library_dir_path_for_scope(&config_state, &data_dir)];
    if let Ok(folders) = db_state_arc.legacy_local_folders() {
        asset_dirs.extend(folders.into_iter().map(std::path::PathBuf::from));
    }
    let originals_cache_arc = Arc::new(originals_cache);

    tauri::Builder::default()
        .plugin(tauri_plugin_edge_to_edge::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(config_state)
        .manage(db_state_arc.clone() as Arc<DbState>)
        .manage(library_db_state_arc.clone() as Arc<LibraryDbState>)
        .manage(rate_limiter_arc.clone() as Arc<RateLimiter>)
        .manage(gdata_rate_limiter_arc.clone() as Arc<GdataRateLimiter>)
        .manage(thumb_cache)
        .manage(page_thumb_cache)
        .manage(originals_cache_arc.clone() as Arc<OriginalsCache>)
        .manage(sync_cursor)
        .manage(page_thumb_cancellation)
        .manage(download_cancellation)
        .manage(default_cache_dir_state)
        .manage(data_local_dir_state)
        .manage(shared_client.clone())
        .manage(SpriteCache::new())
        .setup(move |app| {
            use tauri::Manager;
            // Allow the webview to load images from the app's own folders only.
            let scope = app.asset_protocol_scope();
            for dir in &asset_dirs {
                if let Err(e) = scope.allow_directory(dir, true) {
                    tracing::warn!(dir = %dir.display(), error = %e, "could not add folder to asset scope");
                }
            }
            // Bound the caches that are now kept between launches.
            maintenance::spawn(db_state_arc.clone(), maintenance_plan);
            // Create the download queue now that we have an AppHandle.
            let queue = ImageDownloadQueue::new(
                app.handle().clone(),
                shared_client.clone(),
                rate_limiter_arc.clone(),
                image_limiter_arc.clone(),
                db_state_arc.clone(),
                originals_cache_arc.clone(),
            );
            app.manage(queue);
            // Create the local download queue (shares the same HTTP client).
            let config_snapshot = {
                use tauri::Manager;
                app.state::<ConfigState>().config.lock().unwrap().clone()
            };
            let local_queue = LocalDownloadQueue::new(
                app.handle().clone(),
                shared_client.clone(),
                rate_limiter_arc.clone(),
                library_db_state_arc.clone(),
                data_dir.clone(),
                config_snapshot,
            );
            app.manage(local_queue);

            Ok(())
        })
        // Mobile login: intercept E-Hentai login page loads to extract cookies
        // via a sentinel redirect, then emit them to the frontend.
        // Builder::on_page_load is the correct Tauri 2.x API — receives &Webview<R>.
        // The body is gated by cfg(not(desktop)) at runtime via early return on desktop.
        .on_page_load(|webview, payload| {
            // No-op on desktop — only active on iOS/Android.
            #[cfg(desktop)]
            {
                let _ = (webview, payload);
                return;
            }
            #[cfg(not(desktop))]
            {
                use tauri::{webview::PageLoadEvent, Emitter, Manager};
                if payload.event() != PageLoadEvent::Finished {
                    return;
                }
                let url = payload.url().to_string();
                const COOKIE_PARAM: &str = "__exh_cookies__";

                // Inject JS after login pages to extract cookies via sentinel redirect.
                if url.starts_with("https://forums.e-hentai.org/")
                    && !url.contains(COOKIE_PARAM)
                {
                    let js = r#"
                        (function() {
                            var c = encodeURIComponent(document.cookie);
                            if (c.indexOf('ipb_member_id') !== -1 && c.indexOf('ipb_pass_hash') !== -1) {
                                window.location.href = 'https://forums.e-hentai.org/?__exh_cookies__=' + c;
                            }
                        })();
                    "#;
                    let _ = webview.eval(js);
                    return;
                }

                // Intercept the sentinel URL and emit cookies to the frontend.
                if url.contains(COOKIE_PARAM) {
                    if let Ok(parsed) = url::Url::parse(&url) {
                        let cookie_str = parsed
                            .query_pairs()
                            .find(|(k, _)| k == COOKIE_PARAM)
                            .map(|(_, v)| v.into_owned())
                            .unwrap_or_default();

                        let mut ipb_member_id = String::new();
                        let mut ipb_pass_hash = String::new();
                        let mut igneous = String::new();

                        for part in cookie_str.split(';') {
                            let part = part.trim();
                            if let Some(v) = part.strip_prefix("ipb_member_id=") {
                                ipb_member_id = v.to_string();
                            } else if let Some(v) = part.strip_prefix("ipb_pass_hash=") {
                                ipb_pass_hash = v.to_string();
                            } else if let Some(v) = part.strip_prefix("igneous=") {
                                if v != "mystery" && v != "deleted" {
                                    igneous = v.to_string();
                                }
                            }
                        }

                        let _ = webview.app_handle().emit("webview-login-cookies", serde_json::json!({
                            "ipb_member_id": ipb_member_id,
                            "ipb_pass_hash": ipb_pass_hash,
                            "igneous": igneous,
                        }));

                        // Navigate back to the app.
                        let _ = webview.navigate("tauri://localhost".parse().unwrap());
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::login,
            commands::open_login_window,
            commands::logout,
            commands::get_auth_status,
            commands::sync_gallery_page,
            commands::sync_galleries,
            commands::sync_next_page,
            commands::download_thumbnails_for_gids,
            commands::reset_sync_cursor,
            commands::get_galleries,
            commands::get_galleries_by_gids,
            commands::search_galleries,
            commands::save_preset,
            commands::get_presets,
            commands::delete_preset,
            commands::fetch_gallery_metadata,
            commands::get_page_thumbnail,
            commands::set_active_detail_gallery,
            commands::get_gallery_pages,
            commands::get_gallery_pages_batch,
            commands::get_gallery_image,
            commands::cancel_image_downloads,
            commands::set_reader_focus,
            commands::relaunch_app,
            commands::register_download_session,
            commands::update_read_progress,
            commands::get_read_progress,
            commands::get_read_progress_batch,
            commands::start_reading_session,
            commands::end_reading_session,
            commands::get_reading_history,
            commands::resolve_thumb_path,
            commands::get_detail_preview_size,
            commands::set_detail_preview_size,
            commands::get_theme,
            commands::set_theme,
            commands::get_cache_dir,
            commands::set_cache_dir,
            commands::get_library_dir,
            commands::set_library_dir,
            commands::clear_image_cache,
            commands::start_enrichment,
            commands::search_exhentai,
            commands::get_search_history,
            commands::clear_search_history,
            commands::search_tags_autocomplete,
            commands::get_favorite_status,
            commands::add_favorite,
            commands::remove_favorite,
            commands::fetch_favorites,
            commands::get_favorite_folders,
            commands::get_read_cache_stats,
            commands::set_read_cache_max_mb,
            commands::clear_read_cache,
            commands::get_history_retention_days,
            commands::set_history_retention_days,
            commands::get_storage_limits,
            commands::set_thumb_cache_max_mb,
            commands::set_gallery_retention_days,
            commands::get_local_galleries,
            commands::get_local_gallery_pages,
            commands::update_gallery_metadata,
            commands::reorder_local_pages,
            commands::insert_local_pages,
            commands::remove_local_page,
            commands::set_local_gallery_cover,
            commands::import_local_folder,
            commands::confirm_import_local_folder,
            commands::parse_download_queue_json,
            commands::resolve_gallery_token,
            commands::submit_download_queue,
            commands::get_download_queue_status,
            commands::pause_download_queue,
            commands::resume_download_queue,
            commands::cancel_download_queue,
            commands::delete_local_gallery,
            commands::sync_local_gallery,
            commands::cancel_mobile_login,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |_app, event| {
            if let tauri::RunEvent::Exit = event {
                // Exit stays fast: only trim old reading history. The browse
                // database and image caches are kept so the next launch opens
                // warm; `maintenance` bounds their size at startup instead.
                if let Err(e) = db_state_for_exit.clean_old_reading_history(history_retention_days) {
                    tracing::warn!("Failed to clean reading history on exit: {}", e);
                }
                let _ = db_state_for_exit.checkpoint();
            }
        });
}

/// The library folder as configured at startup.
fn library_dir_path_for_scope(config_state: &ConfigState, data_dir: &std::path::Path) -> std::path::PathBuf {
    let config = config_state.config.lock().unwrap();
    crate::library::library_dir(&config, data_dir)
}
