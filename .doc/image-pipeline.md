# Image Pipeline
> Last updated: 2026-12-17 (persistent cache + startup maintenance, priority reader queue) | Affects: src-tauri/src/images/, src-tauri/src/download/, src-tauri/src/commands/

## Cache directory
- Default: `{platform_cache_dir}/yukixhentai/` (Windows: `%LOCALAPPDATA%/yukixhentai/`)
- Configurable via `[storage].cache_dir` in config.toml (set via `set_cache_dir` IPC).
- All three caches (originals, page-thumbs, thumbs) live under this base.
- A custom dir is used as `{custom}/YukiXHentai Cache/` (app-owned subfolder). Changing it requires restart (`relaunch_app`).
- `clear_image_cache` IPC command deletes all cached files and clears DB paths.
- **Kept between launches.** Exit only trims old reading history and checkpoints the WAL. The old exit wipe (delete every cache file, empty the browse DB, VACUUM) made closing slow and every launch cold.
- **Startup maintenance** (`maintenance.rs`, background thread, ~8 s after launch): prune stale browse galleries (`storage.gallery_retention_days`) and their thumbs; reconcile `read_cache_index` with files on disk and enforce `storage.read_cache_max_mb`; trim `thumbs/` + `page-thumbs/` oldest-first to `storage.thumb_cache_max_mb`; reset `thumb_path`s whose files are gone.
- **Webview access:** the asset protocol scope is the cache dir, data dir, library dir (added at runtime in `lib.rs` setup) plus the default app folders in `tauri.conf.json`. Nothing else on disk is readable from the webview.

## OriginalsCache
- **Signature:** `struct OriginalsCache { base_dir: PathBuf }`
- **Used by:** `commands::get_gallery_image`, `commands::clear_image_cache`, Tauri managed state
- **Notes:** Stored at `{cache_dir}/yukixhentai/originals/`. Initialized once at app startup.

### Cache directory structure (originals)
```
{cache_dir}/yukixhentai/originals/{ab}/{cd}/{hex_gid}_{page_index:04}.{ext}
```
- Sharded by first 4 hex chars of zero-padded gid.

### path_for_image / save / find_cached
- Standard cache operations. find_cached checks jpg, png, webp, gif.

## LRU eviction (OriginalsCache only)
- Tracked in `read_cache_index` SQLite table (v12). `page-thumbs` and `thumbs` caches are NOT evicted.
- Cache key: `"{gid}_{page_index}"`.
- On save: `images::read_cache::track_save(db, key, path, max_bytes)` — upserts index entry, calls evict loop.
- On cache hit: `images::read_cache::track_access(db, key)` — bumps `last_access` timestamp.
- Eviction: deletes row with smallest `last_access` + its file until `SUM(size_bytes) <= max_bytes`.
- Configured by `[storage].read_cache_max_mb` (128–4096, default 512).
- IPC: `get_read_cache_stats`, `set_read_cache_max_mb`, `clear_read_cache`.

## PageThumbCache
- **Signature:** `struct PageThumbCache { base_dir: PathBuf }`
- **Used by:** `commands::get_page_thumbnail`, Tauri managed state
- **Notes:** Stored at `{cache_dir}/yukixhentai/page-thumbs/`. Caches gallery detail page preview thumbnails.

### Cache directory structure (page-thumbs)
```
{cache_dir}/yukixhentai/page-thumbs/{gid}/{page_index}.jpg
```
- Flat directory per gallery (not sharded — bounded by gallery page count).

### path_for_page / save / find_cached
- Standard cache operations. `find_cached` returns path string if file exists.

### Sprite thumbnail handling
- `gdtm` thumbnails are CSS sprite sheets (~20 thumbs per image, differentiated by `background-position`).
- `thumb_url` stored as `sprite:{url}:{offsetX}:{offsetY}:{width}:{height}` for sprites.
- `get_page_thumbnail` command detects `sprite:` prefix, gets the decoded sheet from `SpriteCache` (in-memory LRU of 8 decoded sheets keyed by URL; concurrent requests for the same sheet share one download+decode via `tokio::sync::OnceCell`), crops + JPEG-encodes in `spawn_blocking`, saves the crop. Previously every page re-downloaded and re-decoded its whole sheet (~20× per sheet) on the async runtime threads.
- `gdtl` thumbnails are individual URLs — downloaded directly without cropping.

## ThumbCache
- **Signature:** `struct ThumbCache { base_dir: PathBuf }`
- **Used by:** `commands::download_thumbnails_for_gids`, `commands::sync_galleries`, Tauri managed state
- **Notes:** Stored at `{cache_dir}/yukixhentai/thumbs/`.

### Cache directory structure (thumbs)
```
{cache_dir}/yukixhentai/thumbs/{ab}/{cd}/{abcdef0123456789}.jpg
```
- Sharded by first 4 hex chars of zero-padded gid (16 hex digits).

### path_for_gid / save / exists / exists_valid / get_path
- Standard cache operations for thumbnails.
- `exists` checks file exists with nonzero size.
- `exists_valid` additionally removes corrupted (zero-byte) files so they are re-downloaded.

## Viewport-driven thumbnail loading
- **`sync_next_page` does NOT download thumbnails.** It returns galleries immediately.
- Frontend `GalleryGrid` tracks which galleries are visible via `VirtualGrid`/`VirtualList` `onVisibleRangeChanged` callback.
- `FavoritesPage` uses `IntersectionObserver` (rootMargin: 200px) on each `.gallery-row[data-gid]` element.
- When visible galleries lack `thumb_path`, frontend calls `download_thumbnails_for_gids(gids)` IPC with only the visible gids.
- Call is debounced (150ms) to avoid spamming during fast scrolling.
- `requestedThumbGids` set prevents re-requesting thumbnails already in-flight.
- **Automatic retry on failure:** After `THUMB_RETRY_AFTER_MS` (20s), any gid in the batch that still has no `thumb_path` (backend timed out or failed) is removed from `requestedThumbGids` and re-observed. The next intersection event will re-request them.
- This means loading 400 galleries but only viewing 100 results in ~100 thumbnail downloads, not 400.

## Gallery thumbnail concurrency (`download_thumbs_sequential`)
- Downloads are **concurrent** up to `THUMB_CONCURRENCY` (6) in flight simultaneously.
- `tokio::task::JoinSet` spawns one task per thumbnail; a `tokio::sync::Semaphore(6)` caps concurrency.
- Shared `Arc<AtomicBool>` pause flag: when set, the launch loop spins (100ms polls) before acquiring the next permit. Set by any task that receives a rate-limit or backoff trigger.
- Shared `Arc<Mutex<u32>>` consecutive-failure counter across all tasks.
- **20s timeout** per HTTP request.
- **No retries within a batch** — backend does not retry individual failures. The frontend retries automatically (see Viewport-driven thumbnail loading below).
- **3 consecutive failures** → 30s pause (pause flag set for duration).
- **429/503/509 responses** → 10s pause (pause flag set for duration).
- **Content-type validation**: rejects non-`image/*` responses.
- Function signature takes `Arc<DbState>` (not `&DbState`) so tasks can clone the Arc without unsafe code.
- **Diagnostic logging**: `THUMB_DOWNLOAD`, `THUMB_SUCCESS`, `THUMB_FAIL`, `THUMB_TIMEOUT`, `THUMB_RATE_LIMITED`, `THUMB_WRONG_TYPE`, `THUMB_SAVE_REJECTED`, `THUMB_BACKOFF`, `THUMB_BATCH`, `THUMB_BATCH_DONE`.

## Shared HTTP client (was ThumbClient)
- **Signature:** `http::SharedClient` (see `.doc/http-client.md`); thumbnail paths use `get_or_anonymous()`.
- **Used by:** `download_thumbnails_for_gids`, `get_page_thumbnail`, all ExHentai commands, both download queues
- **Purpose:** Single `reqwest::Client` instance reused across all thumbnail batches. The reqwest client maintains a persistent connection pool, so TCP/TLS connections to `s.exhentai.org` and `ehgt.org` are reused between scroll batches instead of being torn down and re-established.
- **Lifecycle:** Built at startup if credentials exist; rebuilt on `login`; cleared on `logout`.
- **Why it matters:** Rebuilding the client per-call meant every batch started 6 cold TLS connections simultaneously, causing timeouts even though the URLs are publicly accessible.

## Page thumbnail concurrency
- Frontend fires up to **6 concurrent** `get_page_thumbnail` requests per batch via `pageThumbs.ts` service.
- Concurrency capped at 6 to match JHentai/EhViewer safe limit for `ehgt.org`.
- Full-size reader images remain at 3 concurrent (ImageDownloadQueue semaphore).

## Frontend display
- **Asset protocol:** Enabled in `tauri.conf.json` with `assetProtocol.enable: true` and scope `allow: ["**/*", "$APPCACHE/**", "$APPLOCALDATA/**", "$APPDATA/**"]`.
- **Cargo feature:** `protocol-asset` enabled on `tauri` dependency.
- Use `convertFileSrc(path)` from `@tauri-apps/api/core` to convert local paths to asset URLs.
- Utility: `src/lib/utils/thumb.ts::thumbSrc(thumbPath, thumbUrl)` for thumbnails. Returns empty string if no local path — remote URLs can't work in webview (no cookies). Components show skeleton until local path available.
- **Data validation:** `ThumbCache::save` and `OriginalsCache::save` reject empty data and HTML error pages.
- Reader images: `convertFileSrc(path)` called in `GalleryReader.svelte` after `get_gallery_image`. Reader clears all image state (`loadedImages`, `loadingPages`, etc.) when `activeGid` changes, preventing stale images from previous gallery.
- **Viewport-driven thumbnails:** Thumbnails are only requested for galleries visible in the virtual scroll viewport. When a quick filter is active, `onVisibleRangeChanged` operates on the filtered list, so hidden galleries never trigger thumbnail downloads. `thumbnail-ready` events update gallery `thumb_path` in the store.

## ImageDownloadQueue (download/mod.rs)
- **Signature:** `struct ImageDownloadQueue` — `submit(gid, page_index, page_url, showpage, cancel_flag) -> oneshot::Receiver`, `set_focus(gid, page_index)`, `clear_focus()`
- **Used by:** `commands::get_gallery_image`, `commands::set_reader_focus`, Tauri managed state
- **Notes:** Background tokio task processes download requests. Created in `lib.rs` `.setup()`.

### Priority
- Waiting requests sit in a list, not a FIFO. The next one started is the closest to the reader's focus page in the focused gallery (distance d forward ranks 2d, backward 2d+1), then other galleries oldest first.
- `set_focus` drops waiting pages of the focused gallery more than `FOCUS_KEEP_DISTANCE` (12) pages away, answering them `"Download cancelled"`.
- Duplicate requests for a page (waiting or in flight) share one download.
- The pick happens after the semaphore permit and spacing tick, so it uses the latest focus.

### Concurrency & spacing
- Max 3 concurrent downloads via `tokio::sync::Semaphore`
- 300ms delay between starting downloads via `tokio::time::interval`
- 60s timeout per image download pipeline (fetch page + download image); stalls are caught earlier by the client's 30s read timeout
- Image bytes use `ImageHostLimiter` (350 ms spacing); viewer-page HTML fetches use the main 1 s `RateLimiter`
- Oneshot channel send failures are logged (caller may have cancelled)

### Download cancellation
- Each `DownloadRequest` carries an optional `cancel_flag: Arc<AtomicBool>`.
- `DownloadCancellation` (managed state) tracks flags per gallery gid.
- Queue checks the flag before waiting, before acquiring semaphore, and skips cancelled requests.
- `cancel_image_downloads` IPC sets the flag; `register_download_session` creates a new flag (cancelling old).
- Reader calls `register_download_session` on open, `cancel_image_downloads` on close/navigation.

### Download pipeline (per image)
1. Check `OriginalsCache::find_cached` — return immediately if hit
2. If `ShowPageParams { imgkey, showkey }` provided:
   a. Try `api_show_page(gid, page+1, imgkey, showkey)` → `ImagePageResult` (fast path, ~1 request)
   b. On 509 → trigger rate limit backoff
   c. On other error → fallback to step 3
3. Fallback: `fetch_image_url(page_url)` → `ImagePageResult { image_url, nl_key }` (2 requests)
4. `download_image(image_url)` → bytes
5. On failure + `nl_key` present: `fetch_image_url_with_nl(page_url, nl_key)` → retry from alternate server
6. Save to `OriginalsCache`, update DB `image_path`
7. Emit `image-download-progress` event

### Reader preload strategy
- Current page N: urgent download
- Pages N+1..N+3: preload ahead (3 pages)
- Page N-1: preload behind (1 page)
- Frontend passes `imgkey`/`showkey` to `get_gallery_image` for showpage API fast path
- Progress bar shown in reader during loading

### 509 rate limit handling
- HTTP 509 status or 509.gif in response → `"509_RATE_LIMITED"` error
- On 509: pause all downloads with exponential backoff (5s → 10s → 20s → 30s cap)
- `QueueStatus { rate_limited, rate_limited_until, backoff_secs }` tracks pause state

### Events
- Emits `image-download-progress` Tauri event: `{ gid, page_index, status, path?, error? }`
- Status values: `"queued"`, `"downloading"`, `"done"`, `"error"`, `"rate_limited"`

## Local gallery image loading
- Local galleries (is_local=1) bypass all network-based image pipelines entirely.
- **Gallery folder naming:** `{library_dir}/{gid}/` — folder name is the numeric gid only. No title component. Unicode/Japanese titles in path components break asset URLs in the Tauri webview, so only ASCII-safe numeric gids are used.
- **Gallery cover thumbnail (card/detail header):** On queue download, `local_queue.rs` downloads `meta.thumb_url` (the ExHentai gallery thumbnail from gdata) via `http::download_thumbnail` and saves it as `{gallery_folder}/cover_thumb.{ext}`. This path is stored as `galleries.thumb_path`. Fallback to first downloaded page image if thumbnail URL is empty or download fails. Import (`confirm_import_local_folder`) uses the first copied image as fallback (no remote URL available).
- **Detail page page-preview thumbnails:** `loadLocalPages()` in `GalleryDetail.svelte` fetches all pages via `get_local_gallery_pages(gid)`, sets `pageThumbPaths[idx] = filePath` (raw local path) for display, and sets `pageEntries[idx].image_path = filePath` in shared `detailBatchState`. All state updates happen in the same synchronous loop, so the page preview grid renders with thumbnails immediately when `totalPageCount` is first set.
- **Reader full-size images:** `buildLocalReaderPages()` builds `GalleryPages` with `image_path` set for every page. `loadImage()` short-circuits to `convertFileSrc(entry.image_path)` — no network calls.
- **Reader preview strip thumbnails:** `enqueueThumb()` checks `entry.image_path` as fallback when `entry.thumb_url` is null — sets `thumbPaths[pageIdx] = convertFileSrc(entry.image_path)` directly without any IPC or network call.
- **No network fetching in strip batch loading:** `_fetchStripBatchImpl` skips calling `getGalleryPagesBatch` for local galleries — detected by `gallery.pages[0].image_path && !gallery.pages[0].page_url`.

## Detail page lazy batch loading
- Frontend calls `get_gallery_pages_batch(gid, token, detailPage, pagesPerBatch?)` on demand as user scrolls.
- Each call fetches one ExH detail page (p=N, 20 or 40 entries depending on site settings).
- After p=0 responds, frontend records `pagesPerBatch = result.pages.length` and passes it to all subsequent calls.
- Backend uses `pagesPerBatch` to compute correct `base_index = detailPage * pagesPerBatch` for page index assignment.
- Each batch gets one IntersectionObserver watching all thumbnails in that batch range — any thumbnail entering view (not just the first) triggers the next fetch.
- Pages are stored in DB incrementally via upsert (not bulk replace).
- On navigation away: `setActiveDetailGallery(null)` cancels all in-flight batch fetches and thumbnail downloads.
- `get_gallery_pages` (fetch-all) is NOT used when opening the reader — reader receives stubs for unloaded pages and fetches batches on demand.

## Reader batch loading (preview strip)
- `GalleryReader` receives a `GalleryPages` with `total_pages = N` (truth from HTML parse, stored in `detailBatchState.totalPageCount`) and `pages[]` where unloaded entries are stubs (`{page_url:"", thumb_url:null, ...}`). DB-sourced entries may also have `page_url` set but `thumb_url: null` (stored before thumbnail was downloaded). `enqueueThumb` merges from `detailBatchState.pageEntries` when the slot is missing `page_url` OR `thumb_url` — the wider check ensures `detailBatchState`'s richer entry fills partial slots.
- `detailBatchState` store carries `{ gid, token, showkey, pagesPerBatch, totalPageCount, fetchedDetailPages: Set, pageEntries: Record }` — same references as the detail page's local state, mutated in-place.
- `totalPageCount` is set once in `fetchBatch` from `result.total_pages` (HTML parse). Never recalculated. Stored in `detailBatchState.totalPageCount` so both components agree on the count across sessions.
- Reader sets up IntersectionObservers on `data-strip-sentinel` attributes ONLY when `showControls=true` and `stripEl` is bound (strip is in the DOM). Each batch gets one observer watching all thumbnails in `[dp*ppb, dp*ppb+ppb)` via `stripEl.querySelector(...)` with `root: stripEl, rootMargin: "0px 600px 0px 600px"`.
- When any thumbnail in batch dp enters view, `fetchStripBatch(gid, dp)` is called — mirrors `fetchBatch` in GalleryDetail.
- Fetched entries written into `gallery.pages[idx]` (reader's local state) and `detailBatchState.pageEntries` (shared). `fetchedDetailPages.add(dp)` marks the batch done for both sides.
- If the detail page has already fetched a batch while the reader is open, the reader skips re-fetching and calls `syncBatchStateToGallery` to merge known entries.
- On close to detail page: `detailBatchState` is preserved; detail's open effect detects same-gallery by `detailBatchState.gid === g.gid` and restores `totalPageCount`/`fetchedDetailPages`/`pageEntries` from store.
- On close to home/search (no source gallery): `setActiveDetailGallery(null)` + `detailBatchState.set(null)` cancel everything.
