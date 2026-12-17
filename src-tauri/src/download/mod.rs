// Reader image download queue.
//
// Requests wait in a priority list rather than a FIFO channel. The reader tells
// the queue which page is on screen (`set_focus`); the next download is always
// the waiting page closest to it, forward pages first, and pages far behind the
// reader's position are dropped instead of downloaded. Duplicate requests for
// the same page share one download. Up to 3 downloads run at once, starts are
// spaced 300 ms apart, image bytes go through the `ImageHostLimiter` and page
// fetches through the main `RateLimiter`. On 509 all downloads pause with
// exponential backoff. On failure the nl key is tried for an alternate server.
pub mod local_queue;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use reqwest::Client;
use tauri::{AppHandle, Emitter};
use tokio::sync::{oneshot, Mutex as TokioMutex, Notify, Semaphore};

use crate::db::DbState;
use crate::http::{self, ImageHostLimiter, RateLimiter, SharedClient};
use crate::images::OriginalsCache;
use crate::models::ImageDownloadProgressEvent;

/// Pages more than this far from the focused page (in the focused gallery)
/// are dropped from the queue when the focus moves.
pub const FOCUS_KEEP_DISTANCE: i32 = 12;

type Responder = oneshot::Sender<Result<String, String>>;

/// A request to download a single image page.
pub struct DownloadRequest {
    pub gid: i64,
    pub page_index: i32,
    pub page_url: String,
    /// Optional showpage API params for fast URL resolution.
    /// If present, the queue tries the showpage API first before falling back to HTML.
    pub showpage_params: Option<ShowPageParams>,
    /// Optional cancellation flag. If set to true, the download is skipped.
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// Everyone waiting for this page (duplicate requests are merged).
    waiters: Vec<Responder>,
    /// Submission order, used as the tie-breaker.
    seq: u64,
}

/// Parameters needed for the showpage API shortcut.
pub struct ShowPageParams {
    pub imgkey: String,
    pub showkey: String,
}

/// Status of the download queue, shared between the queue and callers.
pub struct QueueStatus {
    /// Whether the queue is currently paused due to rate limiting.
    pub rate_limited: bool,
    /// When the rate limit pause ends.
    pub rate_limited_until: Option<Instant>,
    /// Current backoff duration for rate limiting.
    pub backoff_secs: u64,
}

#[derive(Default)]
struct Pending {
    items: Vec<DownloadRequest>,
    focus: Option<(i64, i32)>,
    next_seq: u64,
    /// Pages currently downloading, so a new request for one joins it.
    in_flight: HashMap<(i64, i32), Vec<Responder>>,
}

impl Pending {
    /// Priority key: lower is sooner. Focused gallery first, by distance from
    /// the focused page with forward pages ahead of backward ones; everything
    /// else after, oldest first.
    fn rank(&self, r: &DownloadRequest) -> (u8, i64, u64) {
        match self.focus {
            Some((gid, page)) if gid == r.gid => {
                let d = r.page_index - page;
                let dist = if d >= 0 { (d as i64) * 2 } else { (-d as i64) * 2 + 1 };
                (0, dist, r.seq)
            }
            _ => (1, 0, r.seq),
        }
    }

    /// Remove and return the best request, answering cancelled ones on the way.
    fn pop_best(&mut self) -> Option<DownloadRequest> {
        self.drop_cancelled();
        let idx = (0..self.items.len()).min_by_key(|&i| self.rank(&self.items[i]))?;
        Some(self.items.swap_remove(idx))
    }

    fn drop_cancelled(&mut self) {
        let mut i = 0;
        while i < self.items.len() {
            let cancelled = self.items[i]
                .cancel_flag
                .as_ref()
                .map(|f| f.load(Ordering::Relaxed))
                .unwrap_or(false);
            if cancelled {
                let r = self.items.swap_remove(i);
                for w in r.waiters {
                    let _ = w.send(Err("Download cancelled".into()));
                }
            } else {
                i += 1;
            }
        }
    }
}

/// The download queue.
pub struct ImageDownloadQueue {
    pending: Arc<StdMutex<Pending>>,
    notify: Arc<Notify>,
    #[allow(dead_code)]
    status: Arc<TokioMutex<QueueStatus>>,
}

impl ImageDownloadQueue {
    /// Create a new download queue and spawn the background worker.
    pub fn new(
        app: AppHandle,
        client: Arc<SharedClient>,
        rate_limiter: Arc<RateLimiter>,
        image_limiter: Arc<ImageHostLimiter>,
        db_state: Arc<DbState>,
        originals_cache: Arc<OriginalsCache>,
    ) -> Self {
        let pending = Arc::new(StdMutex::new(Pending::default()));
        let notify = Arc::new(Notify::new());
        let status = Arc::new(TokioMutex::new(QueueStatus {
            rate_limited: false,
            rate_limited_until: None,
            backoff_secs: 5,
        }));

        tauri::async_runtime::spawn(queue_worker(
            pending.clone(),
            notify.clone(),
            app,
            client,
            rate_limiter,
            image_limiter,
            db_state,
            originals_cache,
            status.clone(),
        ));

        Self { pending, notify, status }
    }

    /// Submit a download request. Returns a oneshot receiver for the result.
    pub fn submit(
        &self,
        gid: i64,
        page_index: i32,
        page_url: String,
        showpage_params: Option<ShowPageParams>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> oneshot::Receiver<Result<String, String>> {
        let (tx, rx) = oneshot::channel();
        {
            let mut p = self.pending.lock().unwrap();
            if let Some(waiters) = p.in_flight.get_mut(&(gid, page_index)) {
                waiters.push(tx);
                return rx;
            }
            if let Some(existing) = p
                .items
                .iter_mut()
                .find(|r| r.gid == gid && r.page_index == page_index)
            {
                existing.waiters.push(tx);
                // A fresh request carries the current session's cancel flag.
                existing.cancel_flag = cancel_flag;
                if existing.showpage_params.is_none() {
                    existing.showpage_params = showpage_params;
                }
                return rx;
            }
            let seq = p.next_seq;
            p.next_seq += 1;
            p.items.push(DownloadRequest {
                gid,
                page_index,
                page_url,
                showpage_params,
                cancel_flag,
                waiters: vec![tx],
                seq,
            });
        }
        self.notify.notify_one();
        rx
    }

    /// Tell the queue which page the reader is showing. Waiting pages of that
    /// gallery more than `FOCUS_KEEP_DISTANCE` pages away are dropped (their
    /// callers get "Download cancelled" and ask again when they need them).
    pub fn set_focus(&self, gid: i64, page_index: i32) {
        let mut p = self.pending.lock().unwrap();
        p.focus = Some((gid, page_index));
        let mut i = 0;
        while i < p.items.len() {
            let r = &p.items[i];
            if r.gid == gid && (r.page_index - page_index).abs() > FOCUS_KEEP_DISTANCE {
                let r = p.items.swap_remove(i);
                for w in r.waiters {
                    let _ = w.send(Err("Download cancelled".into()));
                }
            } else {
                i += 1;
            }
        }
    }

    /// Forget the focus (reader closed).
    pub fn clear_focus(&self) {
        self.pending.lock().unwrap().focus = None;
    }
}

/// Background worker that processes download requests.
#[allow(clippy::too_many_arguments)]
async fn queue_worker(
    pending: Arc<StdMutex<Pending>>,
    notify: Arc<Notify>,
    app: AppHandle,
    shared_client: Arc<SharedClient>,
    rate_limiter: Arc<RateLimiter>,
    image_limiter: Arc<ImageHostLimiter>,
    db_state: Arc<DbState>,
    originals_cache: Arc<OriginalsCache>,
    status: Arc<TokioMutex<QueueStatus>>,
) {
    let semaphore = Arc::new(Semaphore::new(3)); // Max 3 concurrent downloads.
    let mut interval = tokio::time::interval(Duration::from_millis(300)); // 300ms between starts.
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        // Take a download slot first, then pick the request, so the choice is
        // made as late as possible against the reader's current focus.
        let permit = semaphore.clone().acquire_owned().await.unwrap();

        // Wait until something is queued.
        loop {
            let has_items = {
                let mut p = pending.lock().unwrap();
                p.drop_cancelled();
                !p.items.is_empty()
            };
            if has_items {
                break;
            }
            notify.notified().await;
        }

        // Spacing between download starts.
        interval.tick().await;

        // Pause while rate-limited (509).
        loop {
            let remaining = {
                let s = status.lock().await;
                match (s.rate_limited, s.rate_limited_until) {
                    (true, Some(u)) if Instant::now() < u => Some(u.saturating_duration_since(Instant::now()).as_secs()),
                    _ => None,
                }
            };
            match remaining {
                Some(secs) => {
                    let focus = pending.lock().unwrap().focus;
                    if let Some((gid, page_index)) = focus {
                        let _ = app.emit(
                            "image-download-progress",
                            ImageDownloadProgressEvent {
                                gid,
                                page_index,
                                status: "rate_limited".into(),
                                path: None,
                                error: Some(format!("Rate limited — waiting {}s", secs)),
                            },
                        );
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                None => {
                    let mut s = status.lock().await;
                    s.rate_limited = false;
                    break;
                }
            }
        }

        // Pick the best request now (focus may have moved while we waited).
        let request = {
            let mut p = pending.lock().unwrap();
            let Some(r) = p.pop_best() else { continue };
            let waiters = r.waiters;
            p.in_flight.insert((r.gid, r.page_index), waiters);
            DownloadRequest { waiters: Vec::new(), ..r }
        };

        let _ = app.emit(
            "image-download-progress",
            ImageDownloadProgressEvent {
                gid: request.gid,
                page_index: request.page_index,
                status: "downloading".into(),
                path: None,
                error: None,
            },
        );

        // Resolve the client per request so a login/logout after startup takes effect.
        let client = shared_client.get_or_anonymous();
        let rate_limiter = rate_limiter.clone();
        let image_limiter = image_limiter.clone();
        let db_state = db_state.clone();
        let originals_cache = originals_cache.clone();
        let app_clone = app.clone();
        let status_clone = status.clone();
        let pending_clone = pending.clone();

        tokio::spawn(async move {
            let _permit = permit;
            let result = download_single_image(
                &client,
                &rate_limiter,
                &image_limiter,
                &db_state,
                &originals_cache,
                &app_clone,
                &status_clone,
                request.gid,
                request.page_index,
                &request.page_url,
                request.showpage_params.as_ref(),
            )
            .await;

            let event = match &result {
                Ok(path) => ImageDownloadProgressEvent {
                    gid: request.gid,
                    page_index: request.page_index,
                    status: "done".into(),
                    path: Some(path.clone()),
                    error: None,
                },
                Err(e) => ImageDownloadProgressEvent {
                    gid: request.gid,
                    page_index: request.page_index,
                    status: "error".into(),
                    path: None,
                    error: Some(e.clone()),
                },
            };
            let _ = app_clone.emit("image-download-progress", event);

            let waiters = pending_clone
                .lock()
                .unwrap()
                .in_flight
                .remove(&(request.gid, request.page_index))
                .unwrap_or_default();
            for w in waiters {
                let _ = w.send(result.clone());
            }
        });
    }
}

/// Timeout for the entire image download pipeline (fetch page + download image).
/// Generous because a large original on a slow link can take a while; stalls
/// are caught sooner by the client's 30 s read timeout.
const IMAGE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// Download a single image with nl retry on failure.
/// Wrapped with a timeout to prevent hangs.
#[allow(clippy::too_many_arguments)]
async fn download_single_image(
    client: &Client,
    rate_limiter: &RateLimiter,
    image_limiter: &ImageHostLimiter,
    db_state: &DbState,
    originals_cache: &OriginalsCache,
    app: &AppHandle,
    status: &TokioMutex<QueueStatus>,
    gid: i64,
    page_index: i32,
    page_url: &str,
    showpage_params: Option<&ShowPageParams>,
) -> Result<String, String> {
    match tokio::time::timeout(
        IMAGE_DOWNLOAD_TIMEOUT,
        download_single_image_inner(client, rate_limiter, image_limiter, db_state, originals_cache, app, status, gid, page_index, page_url, showpage_params),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err(format!("Download timed out after {}s", IMAGE_DOWNLOAD_TIMEOUT.as_secs())),
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_single_image_inner(
    client: &Client,
    rate_limiter: &RateLimiter,
    image_limiter: &ImageHostLimiter,
    db_state: &DbState,
    originals_cache: &OriginalsCache,
    app: &AppHandle,
    status: &TokioMutex<QueueStatus>,
    gid: i64,
    page_index: i32,
    page_url: &str,
    showpage_params: Option<&ShowPageParams>,
) -> Result<String, String> {
    // Check cache first (might have been downloaded by another request).
    if let Some(path) = originals_cache.find_cached(gid, page_index) {
        return Ok(path);
    }

    // Step 1: Resolve image URL — try showpage API first, fall back to HTML scraping.
    let page_result = if let Some(sp) = showpage_params {
        // showpage API uses 1-indexed pages.
        match http::api::api_show_page(client, gid, page_index + 1, &sp.imgkey, &sp.showkey).await {
            Ok(r) => {
                tracing::debug!(gid, page_index, "Resolved image URL via showpage API");
                r
            }
            Err(e) if e == "509_RATE_LIMITED" => {
                trigger_rate_limit(status, app, gid, page_index).await;
                return Err("Rate limited by ExHentai".into());
            }
            Err(e) => {
                tracing::debug!(gid, page_index, error = %e, "showpage API failed, falling back to HTML");
                // Fallback to HTML scraping.
                match http::fetch_image_url(client, rate_limiter, page_url).await {
                    Ok(r) => r,
                    Err(e2) if e2 == "509_RATE_LIMITED" => {
                        trigger_rate_limit(status, app, gid, page_index).await;
                        return Err("Rate limited by ExHentai".into());
                    }
                    Err(e2) => return Err(e2),
                }
            }
        }
    } else {
        // No showpage params — use HTML scraping directly.
        match http::fetch_image_url(client, rate_limiter, page_url).await {
            Ok(r) => r,
            Err(e) if e == "509_RATE_LIMITED" => {
                trigger_rate_limit(status, app, gid, page_index).await;
                return Err("Rate limited by ExHentai".into());
            }
            Err(e) => return Err(e),
        }
    };

    // Step 2: Download the image bytes.
    let bytes = match http::download_image(client, &image_limiter.0, &page_result.image_url).await {
        Ok(b) => b,
        Err(e) if e == "509_RATE_LIMITED" => {
            trigger_rate_limit(status, app, gid, page_index).await;
            return Err("Rate limited by ExHentai".into());
        }
        Err(e) => {
            // Try nl retry if we have a reload key.
            if let Some(ref nl_key) = page_result.nl_key {
                tracing::debug!(gid, page_index, "Retrying with nl key");
                match retry_with_nl(client, rate_limiter, image_limiter, page_url, nl_key).await {
                    Ok(bytes) => bytes,
                    Err(retry_err) => {
                        return Err(format!(
                            "Download failed: {}. Retry failed: {}",
                            e, retry_err
                        ))
                    }
                }
            } else {
                return Err(e);
            }
        }
    };

    // Step 3: Determine file extension from URL.
    let ext = extract_extension(&page_result.image_url);

    // Step 4: Save to cache.
    let path = originals_cache.save(gid, page_index, &bytes, &ext)?;

    // Step 5: Update DB with cached path.
    let _ = db_state.set_page_image_path(gid, page_index, &path);

    // Step 6: Track the file in the read-cache index and evict least-recently-used
    // pages over the configured limit. (This was never wired up before, so the
    // "read cache size" setting had no effect, the stats showed 0 MB and the
    // clear button could not find any files.)
    let max_bytes = {
        use tauri::Manager;
        let config_state = app.state::<crate::config::ConfigState>();
        let mb = config_state
            .config
            .lock()
            .map(|c| c.storage.read_cache_max_mb)
            .unwrap_or(1024);
        (mb.clamp(128, 4096) * 1024 * 1024) as i64
    };
    let key = crate::images::read_cache::cache_key_for(gid, page_index);
    if let Err(e) = crate::images::read_cache::track_save(db_state, &key, &path, max_bytes) {
        tracing::warn!(gid, page_index, error = %e, "read cache tracking failed");
    }

    Ok(path)
}

/// Retry image download using the nl key for an alternate server.
async fn retry_with_nl(
    client: &Client,
    rate_limiter: &RateLimiter,
    image_limiter: &ImageHostLimiter,
    page_url: &str,
    nl_key: &str,
) -> Result<Vec<u8>, String> {
    let page_result =
        http::fetch_image_url_with_nl(client, rate_limiter, page_url, nl_key).await?;
    http::download_image(client, &image_limiter.0, &page_result.image_url).await
}

/// Trigger rate-limit pause with exponential backoff.
async fn trigger_rate_limit(
    status: &TokioMutex<QueueStatus>,
    app: &AppHandle,
    gid: i64,
    page_index: i32,
) {
    let mut s = status.lock().await;
    let backoff = s.backoff_secs;
    s.rate_limited = true;
    s.rate_limited_until = Some(Instant::now() + Duration::from_secs(backoff));
    // Exponential backoff: 5 -> 10 -> 20 -> 30 (cap).
    s.backoff_secs = (backoff * 2).min(30);

    tracing::warn!(
        gid,
        page_index,
        backoff_secs = backoff,
        "Rate limited by ExHentai, pausing downloads"
    );

    let _ = app.emit(
        "image-download-progress",
        ImageDownloadProgressEvent {
            gid,
            page_index,
            status: "rate_limited".into(),
            path: None,
            error: Some(format!("Rate limited — pausing for {}s", backoff)),
        },
    );
}

/// Extract file extension from an image URL.
fn extract_extension(url: &str) -> String {
    url.rsplit('.')
        .next()
        .and_then(|e| {
            let e = e.split('?').next().unwrap_or(e).to_lowercase();
            match e.as_str() {
                "jpg" | "jpeg" | "png" | "webp" | "gif" => Some(e),
                _ => None,
            }
        })
        .unwrap_or_else(|| "jpg".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(p: &mut Pending, gid: i64, page: i32) -> oneshot::Receiver<Result<String, String>> {
        let (tx, rx) = oneshot::channel();
        let seq = p.next_seq;
        p.next_seq += 1;
        p.items.push(DownloadRequest {
            gid,
            page_index: page,
            page_url: String::new(),
            showpage_params: None,
            cancel_flag: None,
            waiters: vec![tx],
            seq,
        });
        rx
    }

    #[test]
    fn picks_focused_page_then_forward_neighbours() {
        let mut p = Pending::default();
        let _a = req(&mut p, 1, 0);
        let _b = req(&mut p, 1, 9);
        let _c = req(&mut p, 1, 10);
        let _d = req(&mut p, 1, 11);
        let _e = req(&mut p, 2, 0);
        p.focus = Some((1, 10));
        let order: Vec<(i64, i32)> = std::iter::from_fn(|| p.pop_best().map(|r| (r.gid, r.page_index))).collect();
        assert_eq!(order, vec![(1, 10), (1, 11), (1, 9), (1, 0), (2, 0)]);
    }

    #[test]
    fn cancelled_requests_are_answered_not_downloaded() {
        let mut p = Pending::default();
        let flag = Arc::new(AtomicBool::new(false));
        let mut rx = req(&mut p, 1, 0);
        p.items[0].cancel_flag = Some(flag.clone());
        flag.store(true, Ordering::Relaxed);
        assert!(p.pop_best().is_none());
        assert_eq!(rx.try_recv().unwrap(), Err("Download cancelled".to_string()));
    }
}
