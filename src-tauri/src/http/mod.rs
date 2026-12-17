pub mod api;
pub mod parser;

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::{cookie::Jar, Client, Url};
use tokio::sync::Mutex as TokioMutex;

use crate::models::{AdvancedSearchOptions, ExhCookies};

pub use parser::{GalleryDetailPage, ImagePageResult, ListingPage};

const EXH_BASE: &str = "https://exhentai.org";

/// Rate limiter: enforces a minimum delay between requests to ExHentai.
/// Also implements a circuit breaker: after 3 consecutive failures the next
/// wait() blocks for 30 seconds before allowing any further request through,
/// regardless of how fast the frontend calls. This is the fundamental protection
/// against hammering ExHentai on error loops.
pub struct RateLimiter {
    state: TokioMutex<RateLimiterState>,
    min_delay: Duration,
}

struct RateLimiterState {
    last_request: Option<Instant>,
    consecutive_failures: u32,
    /// If set, no request is allowed until this instant.
    blocked_until: Option<Instant>,
}

/// Circuit breaker: how many consecutive failures trigger a long pause.
const FAILURE_THRESHOLD: u32 = 3;
/// How long to block all requests after hitting the failure threshold.
const CIRCUIT_BREAKER_SECS: u64 = 30;

impl RateLimiter {
    pub fn new(min_delay_ms: u64) -> Self {
        Self {
            state: TokioMutex::new(RateLimiterState {
                last_request: None,
                consecutive_failures: 0,
                blocked_until: None,
            }),
            min_delay: Duration::from_millis(min_delay_ms),
        }
    }

    /// Wait until the rate limit allows the next request.
    /// Enforces the minimum inter-request delay AND any circuit-breaker block.
    ///
    /// Each caller *reserves* its slot under the lock (the next free instant is
    /// written to `last_request` before sleeping), so concurrent callers are
    /// spaced `min_delay` apart. Previously every waiter read the same
    /// `last_request`, slept the same amount and then fired together, so the
    /// "1 request per second" limit was not enforced under concurrency (reader
    /// downloads + listing + detail fetches all share this limiter).
    pub async fn wait(&self) {
        let (slot, blocked) = {
            let mut state = self.state.lock().await;
            let now = Instant::now();
            let mut slot = now;
            let mut blocked = false;
            if let Some(u) = state.blocked_until {
                if u > now {
                    slot = u;
                    blocked = true;
                } else {
                    state.blocked_until = None;
                    tracing::info!("RateLimiter circuit breaker cleared");
                }
            }
            if let Some(prev) = state.last_request {
                let next = prev + self.min_delay;
                if next > slot {
                    slot = next;
                }
            }
            state.last_request = Some(slot);
            (slot, blocked)
        };

        let remaining = slot.saturating_duration_since(Instant::now());
        if blocked {
            tracing::warn!(
                secs = remaining.as_secs(),
                "RateLimiter circuit breaker active — blocking request"
            );
        }
        if !remaining.is_zero() {
            tokio::time::sleep(remaining).await;
        }
    }

    /// Report that the last request succeeded. Resets the failure counter.
    pub async fn report_success(&self) {
        let mut state = self.state.lock().await;
        state.consecutive_failures = 0;
    }

    /// Report that the last request failed (any error — network, parse, bad status).
    /// After FAILURE_THRESHOLD consecutive failures, blocks all requests for
    /// CIRCUIT_BREAKER_SECS seconds.
    pub async fn report_failure(&self) {
        let mut state = self.state.lock().await;
        state.consecutive_failures += 1;
        tracing::warn!(
            consecutive_failures = state.consecutive_failures,
            threshold = FAILURE_THRESHOLD,
            "RateLimiter: request failure reported"
        );
        if state.consecutive_failures >= FAILURE_THRESHOLD {
            let until = Instant::now() + Duration::from_secs(CIRCUIT_BREAKER_SECS);
            state.blocked_until = Some(until);
            state.consecutive_failures = 0; // reset so next batch of failures restarts the count
            tracing::error!(
                secs = CIRCUIT_BREAKER_SECS,
                "RateLimiter circuit breaker tripped — blocking all ExHentai requests"
            );
        }
    }
}

/// Limiter for full-size image bytes fetched from image hosts (H@H nodes and
/// the image CDN), used by the reader queue. These are different servers from
/// exhentai.org, whose page fetches stay on the main 1 s `RateLimiter`; sharing
/// that limiter capped reading at about one page per second. Requests are still
/// spaced and the circuit breaker still trips on repeated failures or 509s.
pub struct ImageHostLimiter(pub RateLimiter);

/// Minimum spacing between image-host downloads started by the reader.
pub const IMAGE_HOST_MIN_DELAY_MS: u64 = 350;

impl ImageHostLimiter {
    pub fn new() -> Self {
        Self(RateLimiter::new(IMAGE_HOST_MIN_DELAY_MS))
    }
}

/// Burst-style rate limiter for the gdata API.
/// Allows `burst_size` requests, then enforces a cooldown before the next burst.
pub struct GdataRateLimiter {
    state: TokioMutex<GdataBurstState>,
    burst_size: u32,
    cooldown: Duration,
}

struct GdataBurstState {
    requests_in_burst: u32,
    burst_started: Option<Instant>,
}

impl GdataRateLimiter {
    pub fn new(burst_size: u32, cooldown_secs: u64) -> Self {
        Self {
            state: TokioMutex::new(GdataBurstState {
                requests_in_burst: 0,
                burst_started: None,
            }),
            burst_size,
            cooldown: Duration::from_secs(cooldown_secs),
        }
    }

    /// Wait until the rate limit allows the next request.
    pub async fn wait(&self) {
        let mut state = self.state.lock().await;

        if state.requests_in_burst >= self.burst_size {
            // Burst exhausted — wait for cooldown from when the burst started.
            if let Some(started) = state.burst_started {
                let elapsed = started.elapsed();
                if elapsed < self.cooldown {
                    let wait_time = self.cooldown - elapsed;
                    // Drop lock while sleeping so we don't block other checks.
                    drop(state);
                    tokio::time::sleep(wait_time).await;
                    state = self.state.lock().await;
                }
            }
            // Reset burst.
            state.requests_in_burst = 0;
            state.burst_started = None;
        }

        if state.burst_started.is_none() {
            state.burst_started = Some(Instant::now());
        }
        state.requests_in_burst += 1;
    }
}

/// Connection timeout for every request. Without timeouts a stalled TCP/TLS
/// handshake or a server that stops sending blocks the caller forever.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Max time between two reads of a response body (not a total-request cap, so
/// large images on slow H@H nodes still finish as long as bytes keep flowing).
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Process-wide ExHentai HTTP client, shared by every command and both download
/// queues.
///
/// `reqwest::Client` owns a connection pool. Building a fresh client per command
/// (as before) threw the pool away each time, so every request paid a new
/// TCP + TLS handshake to exhentai.org. It also meant the download queues kept
/// whatever client existed at startup: after a first-time login they still had
/// a cookie-less client until the app was restarted. Cloning a `Client` is cheap
/// (it is an `Arc` internally).
pub struct SharedClient {
    inner: std::sync::RwLock<Option<Client>>,
}

impl SharedClient {
    pub fn new(initial: Option<Client>) -> Self {
        Self { inner: std::sync::RwLock::new(initial) }
    }

    /// Replace the client (login) or clear it (logout).
    pub fn set(&self, client: Option<Client>) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = client;
        }
    }

    /// The authenticated client, if logged in.
    pub fn get(&self) -> Option<Client> {
        self.inner.read().ok().and_then(|g| g.clone())
    }

    /// The authenticated client, or build (and cache) one from `cookies`.
    pub fn get_or_build(&self, cookies: &ExhCookies) -> Result<Client, String> {
        if let Some(c) = self.get() {
            return Ok(c);
        }
        let client = build_client(cookies)?;
        self.set(Some(client.clone()));
        Ok(client)
    }

    /// The authenticated client, or a cookie-less one (CDN thumbnails work without cookies).
    pub fn get_or_anonymous(&self) -> Client {
        self.get().unwrap_or_else(anonymous_client)
    }
}

/// A cookie-less client with the same timeouts as the authenticated one.
pub fn anonymous_client() -> Client {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Build a reqwest client with the given ExHentai cookies baked in.
/// Prefer `SharedClient` over calling this per request.
pub fn build_client(cookies: &ExhCookies) -> Result<Client, String> {
    let jar = Arc::new(Jar::default());
    let url: Url = EXH_BASE.parse().map_err(|e: url::ParseError| e.to_string())?;

    jar.add_cookie_str(
        &format!("ipb_member_id={}; Domain=exhentai.org; Path=/", cookies.ipb_member_id),
        &url,
    );
    jar.add_cookie_str(
        &format!("ipb_pass_hash={}; Domain=exhentai.org; Path=/", cookies.ipb_pass_hash),
        &url,
    );
    jar.add_cookie_str(
        &format!("igneous={}; Domain=exhentai.org; Path=/", cookies.igneous),
        &url,
    );

    #[cfg(not(target_os = "ios"))]
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
    #[cfg(target_os = "ios")]
    let ua = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

    Client::builder()
        .cookie_provider(jar)
        .user_agent(ua)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .pool_idle_timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())
}

/// Perform a username/password login on E-Hentai forums, then extract the
/// resulting cookies and request `igneous` from exhentai.org.
///
/// NOTE: forums.e-hentai.org is behind Cloudflare and returns 403 to plain
/// HTTP clients. This function is kept for reference but is NOT called at
/// runtime. Login is handled via open_login_window (WebviewWindow) instead.
#[allow(dead_code)]
pub async fn login_with_credentials(username: &str, password: &str) -> Result<ExhCookies, String> {
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

    // Build a plain client with NO automatic cookie store.
    // We manage cookies manually via explicit Cookie/Set-Cookie headers,
    // matching JHenTai's interceptor approach.
    let client = Client::builder()
        .user_agent(ua)
        .redirect(reqwest::redirect::Policy::none()) // don't auto-follow; we need the Set-Cookie on the 302
        .build()
        .map_err(|e| e.to_string())?;

    // Step 1: POST login.
    // JHenTai always sends nw=1 and datatags=1 on every request via its cookie interceptor.
    let login_url = "https://forums.e-hentai.org/index.php";
    let params = [
        ("CookieDate", "365"),
        ("b", ""),
        ("bt", ""),
        ("referer", "https://forums.e-hentai.org/index.php?"),
        ("UserName", username),
        ("PassWord", password),
    ];

    tracing::debug!("[login_with_credentials] POSTing to {}", login_url);

    let resp = client
        .post(login_url)
        .query(&[("act", "Login"), ("CODE", "01")])
        .header("Referer", "https://forums.e-hentai.org/index.php?act=Login&CODE=00")
        .header("Cookie", "nw=1; datatags=1")
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("Network error during login: {}", e))?;

    let status = resp.status();
    tracing::debug!("[login_with_credentials] login response status: {}", status);

    // Log all Set-Cookie headers from the response.
    let set_cookie_values: Vec<String> = resp
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
        .collect();
    tracing::debug!("[login_with_credentials] Set-Cookie headers ({} total):", set_cookie_values.len());
    for sc in &set_cookie_values {
        tracing::debug!("  Set-Cookie: {}", sc.split('=').next().unwrap_or(""));
    }

    // 200 or 302 both indicate the POST was accepted; anything else is an error.
    if !status.is_success() && status.as_u16() != 302 {
        return Err(format!("Login request failed with status {}", status));
    }

    // Step 2: Extract ipb_member_id and ipb_pass_hash from Set-Cookie headers.
    let mut ipb_member_id = String::new();
    let mut ipb_pass_hash = String::new();

    for sc in &set_cookie_values {
        // Each Set-Cookie value looks like: "name=value; Path=/; Domain=..."
        if let Some(pair) = sc.split(';').next() {
            let pair = pair.trim();
            if let Some(val) = pair.strip_prefix("ipb_member_id=") {
                ipb_member_id = val.to_string();
            } else if let Some(val) = pair.strip_prefix("ipb_pass_hash=") {
                ipb_pass_hash = val.to_string();
            }
        }
    }

    tracing::debug!(
        "[login_with_credentials] extracted ipb_member_id='{}' ipb_pass_hash='{}'",
        if ipb_member_id.is_empty() { "<empty>" } else { "<set>" },
        if ipb_pass_hash.is_empty() { "<empty>" } else { "<set>" },
    );

    if ipb_member_id.is_empty() || ipb_pass_hash.is_empty() {
        return Err("Login failed — incorrect username or password.".into());
    }

    // Step 3: GET exhentai.org to obtain igneous.
    // Send ipb_member_id + ipb_pass_hash + nw=1 + datatags=1 explicitly.
    let exh_cookie_header = format!(
        "nw=1; datatags=1; ipb_member_id={}; ipb_pass_hash={}",
        ipb_member_id, ipb_pass_hash
    );

    tracing::debug!("[login_with_credentials] GETting {} for igneous", EXH_BASE);

    let exh_resp = client
        .get(EXH_BASE)
        .header("Cookie", &exh_cookie_header)
        .send()
        .await
        .map_err(|e| format!("Network error fetching igneous: {}", e))?;

    let exh_status = exh_resp.status();
    tracing::debug!("[login_with_credentials] exhentai response status: {}", exh_status);

    let exh_set_cookies: Vec<String> = exh_resp
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
        .collect();
    tracing::debug!("[login_with_credentials] exhentai Set-Cookie headers ({}):", exh_set_cookies.len());
    for sc in &exh_set_cookies {
        // Cookie names only: values are credentials and must never be logged.
        tracing::debug!("  Set-Cookie: {}", sc.split('=').next().unwrap_or(""));
    }

    // Step 4: Extract igneous.
    let mut igneous = String::new();
    for sc in &exh_set_cookies {
        if let Some(pair) = sc.split(';').next() {
            let pair = pair.trim();
            if let Some(val) = pair.strip_prefix("igneous=") {
                tracing::debug!("[login_with_credentials] igneous present (len {})", val.len());
                if val != "mystery" {
                    igneous = val.to_string();
                }
            }
        }
    }

    if igneous.is_empty() {
        return Err(
            "Authenticated to E-Hentai but could not obtain ExHentai access (igneous missing or \
             'mystery'). Your account may not have ExHentai access enabled."
                .into(),
        );
    }

    tracing::info!("[login_with_credentials] login successful");

    Ok(ExhCookies {
        ipb_member_id,
        ipb_pass_hash,
        igneous,
    })
}

/// Validate cookies by making a test request to exhentai.org.
pub async fn validate_cookies(cookies: &ExhCookies) -> Result<(), String> {
    let client = build_client(cookies)?;

    let response = client
        .get(EXH_BASE)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("Server returned status {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response: {}", e))?;

    if body.len() < 200 || !body.contains("<html") {
        return Err("Authentication failed — received sadpanda page. Check your cookies.".into());
    }

    Ok(())
}

/// Fetch one page of the gallery listing from ExHentai.
/// `next_url` is the full URL for the next page (from #unext href).
/// Pass None for the first page (fetches the base listing URL).
pub async fn fetch_gallery_listing(
    client: &Client,
    rate_limiter: &RateLimiter,
    next_url: Option<&str>,
) -> Result<ListingPage, String> {
    rate_limiter.wait().await;

    let url = match next_url {
        Some(u) => u.to_string(),
        None => format!("{}/", EXH_BASE),
    };

    tracing::debug!("[fetch_gallery_listing] requesting URL: {}", url);

    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| { let e = format!("Network error: {}", e); e })?;

    let status = response.status();
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    match parser::parse_gallery_listing(&body) {
        Ok(listing) => {
            rate_limiter.report_success().await;
            tracing::debug!(
                "[fetch_gallery_listing] parsed: {} galleries, next_url={:?}, first_3_gids={:?}",
                listing.galleries.len(),
                listing.next_url,
                listing.galleries.iter().take(3).map(|g| g.gid).collect::<Vec<_>>()
            );
            Ok(listing)
        }
        Err(e) => {
            rate_limiter.report_failure().await;
            Err(e)
        }
    }
}

/// Fetch one page of a gallery detail page (thumbnail grid listing image page URLs).
/// `page` is 0-based detail page number (for galleries with many images).
pub async fn fetch_gallery_detail(
    client: &Client,
    rate_limiter: &RateLimiter,
    gid: i64,
    token: &str,
    page: Option<u32>,
) -> Result<GalleryDetailPage, String> {
    rate_limiter.wait().await;

    let mut url = format!("{}/g/{}/{}/", EXH_BASE, gid, token);
    if let Some(p) = page {
        if p > 0 {
            url = format!("{}?p={}", url, p);
        }
    }

    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    if !response.status().is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", response.status()));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    match parser::parse_gallery_detail(&body) {
        Ok(detail) => {
            rate_limiter.report_success().await;
            Ok(detail)
        }
        Err(e) => {
            rate_limiter.report_failure().await;
            Err(e)
        }
    }
}

/// Fetch an image viewer page and extract the actual image URL + nl key.
pub async fn fetch_image_url(
    client: &Client,
    rate_limiter: &RateLimiter,
    page_url: &str,
) -> Result<ImagePageResult, String> {
    fetch_image_url_inner(client, rate_limiter, page_url, None).await
}

/// Fetch an image viewer page with an nl key for alternate server fallback.
pub async fn fetch_image_url_with_nl(
    client: &Client,
    rate_limiter: &RateLimiter,
    page_url: &str,
    nl_key: &str,
) -> Result<ImagePageResult, String> {
    fetch_image_url_inner(client, rate_limiter, page_url, Some(nl_key)).await
}

async fn fetch_image_url_inner(
    client: &Client,
    rate_limiter: &RateLimiter,
    page_url: &str,
    nl_key: Option<&str>,
) -> Result<ImagePageResult, String> {
    rate_limiter.wait().await;

    // The page_url might be relative or absolute.
    let mut url = if page_url.starts_with("http") {
        page_url.to_string()
    } else {
        format!("{}{}", EXH_BASE, page_url)
    };

    // Append nl key for alternate server.
    if let Some(nl) = nl_key {
        let separator = if url.contains('?') { "&" } else { "?" };
        url = format!("{}{}nl={}", url, separator, nl);
    }

    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = response.status();
    if status.as_u16() == 509 {
        rate_limiter.report_failure().await;
        return Err("509_RATE_LIMITED".into());
    }
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    match parser::parse_image_page(&body) {
        Ok(result) => {
            rate_limiter.report_success().await;
            Ok(result)
        }
        Err(e) => {
            rate_limiter.report_failure().await;
            Err(e)
        }
    }
}

/// Download a full-size image and return its bytes.
pub async fn download_image(
    client: &Client,
    rate_limiter: &RateLimiter,
    url: &str,
) -> Result<Vec<u8>, String> {
    rate_limiter.wait().await;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to download image: {}", e))?;

    let status = response.status();
    if status.as_u16() == 509 {
        rate_limiter.report_failure().await;
        return Err("509_RATE_LIMITED".into());
    }
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Image download returned status {}", status));
    }

    let bytes = response
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("Failed to read image bytes: {}", e))?;

    // Check for 509 error image (small GIF).
    if bytes.len() < 2000 {
        if bytes.starts_with(b"GIF") {
            rate_limiter.report_failure().await;
            return Err("509_RATE_LIMITED".into());
        }
    }

    rate_limiter.report_success().await;
    Ok(bytes)
}

/// Build the initial search URL from query parameters.
/// Used for the first page of a new search.
pub fn build_search_url(
    query: &str,
    category_mask: u32,
    adv: &AdvancedSearchOptions,
) -> String {
    let mut url = format!(
        "{}/?f_search={}",
        EXH_BASE,
        urlencoding::encode(query)
    );

    if category_mask > 0 {
        url.push_str(&format!("&f_cats={}", category_mask));
    }

    let search_name = adv.search_name.unwrap_or(true);
    let search_tags = adv.search_tags.unwrap_or(true);
    let search_description = adv.search_description.unwrap_or(false);
    let show_expunged = adv.show_expunged.unwrap_or(false);
    let search_torrent_filenames = adv.search_torrent_filenames.unwrap_or(false);
    let only_with_torrents = adv.only_with_torrents.unwrap_or(false);
    let search_low_power_tags = adv.search_low_power_tags.unwrap_or(false);
    let search_downvoted_tags = adv.search_downvoted_tags.unwrap_or(false);

    let has_advanced = search_name
        || search_tags
        || search_description
        || show_expunged
        || search_torrent_filenames
        || only_with_torrents
        || search_low_power_tags
        || search_downvoted_tags
        || adv.minimum_rating.is_some()
        || adv.min_pages.is_some()
        || adv.max_pages.is_some();

    if has_advanced {
        url.push_str("&advsearch=1");
        if search_name       { url.push_str("&f_sname=on"); }
        if search_tags       { url.push_str("&f_stags=on"); }
        if search_description { url.push_str("&f_sdesc=on"); }
        if show_expunged     { url.push_str("&f_sh=on"); }
        if search_torrent_filenames { url.push_str("&f_storr=on"); }
        if only_with_torrents { url.push_str("&f_sto=on"); }
        if search_low_power_tags { url.push_str("&f_sdt1=on"); }
        if search_downvoted_tags { url.push_str("&f_sdt2=on"); }

        if let Some(rating) = adv.minimum_rating {
            url.push_str(&format!("&f_sr=on&f_srdd={}", rating));
        }

        if adv.min_pages.is_some() || adv.max_pages.is_some() {
            url.push_str("&f_sp=on");
            match adv.min_pages {
                Some(n) => url.push_str(&format!("&f_spf={}", n)),
                None    => url.push_str("&f_spf="),
            }
            match adv.max_pages {
                Some(n) => url.push_str(&format!("&f_spt={}", n)),
                None    => url.push_str("&f_spt="),
            }
        }
    }

    url
}

/// Fetch search results from ExHentai using server-side search.
///
/// `url` is either a freshly built search URL (first page) or the #unext href
/// from a previous search result (cursor-based pagination for subsequent pages).
///
/// Returns parsed listing using the same gallery listing parser.
pub async fn fetch_search_results(
    client: &Client,
    rate_limiter: &RateLimiter,
    url: &str,
) -> Result<ListingPage, String> {
    rate_limiter.wait().await;

    tracing::debug!("[fetch_search_results] requesting URL: {}", url);

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    match parser::parse_gallery_listing(&body) {
        Ok(listing) => {
            rate_limiter.report_success().await;
            tracing::debug!(
                "[fetch_search_results] parsed: {} galleries, has_next={}, next_url={:?}",
                listing.galleries.len(),
                listing.next_url.is_some(),
                listing.next_url
            );
            Ok(listing)
        }
        Err(e) => {
            rate_limiter.report_failure().await;
            Err(e)
        }
    }
}

/// Download a single image (thumbnail) and return its bytes.
/// Thumbnails are served from CDN (ehgt.org), not ExHentai — no rate limit needed.
pub async fn download_thumbnail(
    client: &Client,
    url: &str,
) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to download thumbnail: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        // Read body for diagnosis.
        let body_preview = response.text().await
            .map(|t| t.chars().take(200).collect::<String>())
            .unwrap_or_else(|_| "<unreadable>".to_string());
        return Err(format!("Thumbnail download returned status {}, body: {}", status, body_preview));
    }

    // Validate content-type is actually an image.
    let content_type = response.headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !content_type.is_empty() && !content_type.starts_with("image/") {
        let body_preview = response.text().await
            .map(|t| t.chars().take(200).collect::<String>())
            .unwrap_or_else(|_| "<unreadable>".to_string());
        return Err(format!("Thumbnail response is not an image (content-type: {}), body: {}", content_type, body_preview));
    }

    response
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("Failed to read thumbnail bytes: {}", e))
}

// ── Favorites ─────────────────────────────────────────────────────────────

/// Fetch the favorites page. Returns parsed listing + folder metadata.
/// `url` is either the base favorites URL or a cursor-based next URL.
pub async fn fetch_favorites_page(
    client: &Client,
    rate_limiter: &RateLimiter,
    url: &str,
) -> Result<(ListingPage, Vec<crate::models::FavoriteFolder>), String> {
    rate_limiter.wait().await;

    tracing::debug!("[fetch_favorites_page] requesting URL: {}", url);

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    match (parser::parse_gallery_listing(&body), parser::parse_favorite_folders(&body)) {
        (Ok(listing), folders) => {
            rate_limiter.report_success().await;
            Ok((listing, folders.unwrap_or_default()))
        }
        (Err(e), _) => {
            rate_limiter.report_failure().await;
            Err(e)
        }
    }
}

/// Submit an add/move/remove favorite action.
/// `favcat`: Some(0–9) = add/move to folder; None = remove.
/// `favnote`: personal note (empty string is fine).
pub async fn submit_favorite(
    client: &Client,
    rate_limiter: &RateLimiter,
    gid: i64,
    token: &str,
    favcat: Option<u8>,
    favnote: &str,
) -> Result<(), String> {
    rate_limiter.wait().await;

    let url = format!(
        "{}/gallerypopups.php?gid={}&t={}&act=addfav",
        EXH_BASE, gid, token
    );

    let favcat_str = match favcat {
        Some(idx) => idx.to_string(),
        None => "favdel".to_string(),
    };
    let note = if favcat.is_none() { "" } else { favnote };

    tracing::debug!(
        "[submit_favorite] gid={} token={} favcat={} note_len={}",
        gid, token, favcat_str, note.len()
    );

    let params = [
        ("favcat", favcat_str.as_str()),
        ("favnote", note),
        ("apply", "Apply Changes"),
        ("update", "1"),
    ];

    let response = client
        .post(&url)
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        rate_limiter.report_failure().await;
        return Err(format!("Server returned status {}", status));
    }

    rate_limiter.report_success().await;
    Ok(())
}

/// Build the base favorites page URL for a given folder (or all).
pub fn build_favorites_url(favcat: Option<u8>) -> String {
    match favcat {
        Some(idx) => format!("{}/favorites.php?favcat={}", EXH_BASE, idx),
        None => format!("{}/favorites.php", EXH_BASE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Concurrent callers must be spaced `min_delay` apart, not released together.
    #[tokio::test]
    async fn rate_limiter_spaces_concurrent_callers() {
        let limiter = Arc::new(RateLimiter::new(100));
        let start = Instant::now();
        let mut handles = Vec::new();
        for _ in 0..3 {
            let l = limiter.clone();
            handles.push(tokio::spawn(async move {
                l.wait().await;
                Instant::now()
            }));
        }
        let mut times: Vec<Duration> = Vec::new();
        for h in handles {
            times.push(h.await.unwrap() - start);
        }
        times.sort();
        assert!(times[0] < Duration::from_millis(50), "first request goes immediately: {:?}", times);
        assert!(times[1] >= Duration::from_millis(95), "second waits one slot: {:?}", times);
        assert!(times[2] >= Duration::from_millis(195), "third waits two slots: {:?}", times);
    }

    #[tokio::test]
    async fn rate_limiter_circuit_breaker_blocks() {
        let limiter = RateLimiter::new(10);
        for _ in 0..FAILURE_THRESHOLD {
            limiter.report_failure().await;
        }
        let r = tokio::time::timeout(Duration::from_millis(200), limiter.wait()).await;
        assert!(r.is_err(), "wait() should block while the breaker is open");
    }
}
