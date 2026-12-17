# Frontend Components
> Last updated: 2026-12-17 (design refresh: palette, bundled Inter, detail hero, Settings redesign, compact phone cards, favorites grid) | Affects: src/lib/components/, src/routes/+page.svelte, src/lib/stores/ui.ts

## Design System
- **Direction:** content first, quiet chrome. The covers carry the colour; the chrome is neutral graphite (dark) or paper grey (light). One accent, a rose red (`--accent`, the genre's own colour), is used only for primary actions, the current selection's icon, sliders and reading progress. No gradients or glows in the chrome, no pill badges for decoration, no uppercase tracked labels: section labels are sentence case. References: Letterboxd's poster-first grid and Linear's "chrome recedes, structure is felt not seen".
- **Theming:** CSS custom properties on `:root` with `data-theme` (`"light"` | `"dark"`), defined in `+page.svelte`. Components use `var(--*)` only.
- **Dark palette:** `--bg-secondary: #121213` (page, sidebar), `--bg-primary: #18181a` (panels, toolbars), `--card-bg: #1c1c1e`, `--bg-active: #2a2a2e` (selected nav), text `#e8e6e3` / `#a5a29d` / `#75736f`, `--accent: #e5527a`.
- **Light palette:** `--bg-secondary: #f4f4f3`, `--bg-primary: #ffffff`, `--bg-active: #e6e6e3`, text `#1b1b1a` / `#5c5c58` / `#8a8a85`, `--accent: #d23f68`.
- **Other tokens:** `--accent-subtle`, `--accent-strong-text`, `--star`, `--shadow-sm|md|lg`, `--shadow-card-hover`, `--radius-sm: 6px`, `--radius-md: 8px`, `--radius-lg: 10px`, `--ease-out`.
- **Font:** the platform UI font (`system-ui`: Segoe UI Variable on Windows, SF Pro on macOS, with Hiragino / Yu Gothic / YaHei for CJK titles), so the app reads as a native desktop app.
- **Category colour:** always a small 7–8px square swatch next to the category name (cards, list rows, history, detail, search filters); never a filled coloured pill.
- **Selected nav item:** neutral `--bg-active` background, primary text, accent-coloured icon.
- **Titlebar:** 32px custom titlebar at top of `.app` (replaces native decorations), `-webkit-app-region: drag`, contains `WindowControls`. Desktop/tablet only; phone uses `MobileTopBar`.
- **Inputs:** focus ring `box-shadow: 0 0 0 3px var(--accent-subtle)` + `border-color: var(--accent)`. On phone, min-height 44px and `font-size: 16px`.
- **Theme toggle:** Sidebar bottom, MobileTopBar (phone), Settings → Theme. All call `setTheme` IPC to persist.
- **Responsive breakpoints:** `phone < 600px`, `tablet 600–1023px`, `desktop ≥ 1024px` (`deviceClass` store in `ui.ts`).
- **Touch targets (phone):** buttons get `min-height: 44px` via the global `@media (max-width: 599px)` rule in `+page.svelte` (thumbnail strip items, chips and tag chips excepted).
- **Bottom-sheet pattern:** on phone, GalleryDetail and the filter panel open as bottom sheets; on desktop/tablet they are right-side panels.

## Sidebar
- **Props:** none
- **Events:** none (uses navigation and ui stores)
- **Used by:** `+page.svelte`
- **Notes:** Three modes driven by `deviceClass` store:
  - **Menu:** Home, Search, Favorites, then "Library": History, Local. Popular and Watched are not in the menu until they are built (their pages remain).
  - **Desktop:** Two states — expanded (220px, wordmark + search bar + nav) and collapsed (56px icon strip). Toggle button in brand row. `sidebarCollapsed` store persists state.
  - **Tablet:** Always icon-rail (56px, collapsed strip). `isCollapsedView` computed locally forces collapsed regardless of `sidebarCollapsed` store.
  - **Phone:** Overlay drawer (240px) — hidden off-screen (`translateX(-100%)`), slides in from left when `sidebarDrawerOpen` store is true. Backdrop `div.drawer-backdrop` (z-299) dims content; clicking it closes the drawer. Always shows expanded content inside the drawer (never icon rail). Close button (×) replaces the collapse toggle in brand row. Navigating to any page closes the drawer automatically.
- Expanded sidebar: brand name + close/collapse toggle, rounded search bar with `/` shortcut badge, nav items grouped under "NAVIGATION" / "LIBRARY" labels. Bottom section: theme toggle + settings. Active state: `accent-subtle` bg + `accent` color. Uses `--bg-primary` background.
- **z-index:** drawer backdrop 299, drawer panel 300.

## BottomTabBar
- **Props:** none
- **Events:** none (uses navigation + ui stores)
- **Used by:** `+page.svelte` (phone layout only)
- **Notes:** Fixed bottom navigation bar for phone. 5 tabs: Home, Search, Favorites, History, Downloads — icons only, no labels. Plus a hamburger button (leftmost, narrower) that opens the sidebar drawer. Height `56px + env(safe-area-inset-bottom)`. Active tab uses `--accent` color. Border-top. All buttons `min-height: 44px`. `-webkit-tap-highlight-color: transparent`.

## MobileTopBar
- **Props:** none
- **Events:** none (uses navigation + ui stores)
- **Used by:** `+page.svelte` (phone layout only)
- **Notes:** Replaces titlebar + WindowControls on phone. Shows app name (left) + theme toggle + settings icon (right). Height `52px + env(safe-area-inset-top)`. No `-webkit-app-region: drag` (no native window controls on mobile). Settings button navigates to settings page and highlights when active.

## WindowControls
- **Props:** none
- **Events:** none
- **Used by:** `+page.svelte` (always rendered, all screens)
- **Notes:** Custom window control buttons (minimize, maximize, close) for frameless window. Inline in titlebar (right-aligned via parent `justify-content: flex-end`). Uses `@tauri-apps/api/window` for `minimize()`, `toggleMaximize()`, `close()`. Close button turns red on hover. All buttons use `--text-secondary` color, `--bg-hover` on hover. 46x32px buttons. `app-region: no-drag` to stay clickable inside drag titlebar.

## LoginForm
- **Props:** none
- **Events:** none (uses auth stores)
- **Used by:** `+page.svelte`
- **IPC:** `open_login_window`, `login`, `cancel_mobile_login`
- **Events listened:** `webview-login-cookies` (Tauri event — receives cookies from browser login flow)
- **Notes:** Default mode (`useWebview=true`): single Login button that calls `open_login_window`. Listens for `webview-login-cookies` Tauri event; on receipt calls `login()` to validate and persist cookies. Toggle link at bottom switches to manual cookie mode. Manual mode (`useWebview=false`): three-field form (`ipb_member_id`, `ipb_pass_hash`, `igneous`) calling `login()` directly. Event listener is cleaned up via `onDestroy`. Centered card with `--bg-primary` bg, `--shadow-md` shadow, `--radius-lg` corners. Uses i18n.

## AuthStatus
- **Props:** none
- **Events:** none (uses auth stores)
- **Used by:** `+page.svelte` header
- **Notes:** Green dot + "Connected" + logout button. Uses i18n.

## GalleryCard
- **Props:** `{ gallery: Gallery, progress?: ReadProgress, onOpen?: (gallery) => void, overrideImgSrc?: string, noTagNav?: boolean, deferOffscreen?: boolean (default false), compact?: boolean (default false) }`
- **Events:** none (calls onOpen callback)
- **Used by:** `GalleryGrid.svelte`, `SearchPage.svelte`, `FavoritesPage.svelte`
- **Layout:** poster-first, no box around the card. The 3:4 cover (radius 8px, hairline inner border, soft shadow) is the card; below it a fixed 68px info block: title (13px semibold, 2 lines) and one muted meta line `■ Category · 18p · ★ 4.2` with the language code at the right. Row height: `cardRowHeight(cw) = cw * 4/3 + 68` in `utils/layout.ts`, which MUST match this CSS. No tags on the card (they live on the gallery page).
- **Badges:** "Done" (dark translucent, top right) when completed; a 3px accent progress bar along the bottom of the cover when partly read.
- **Hover:** cover lifts 2px with a larger shadow (`@media (hover: hover)` only). Press scales the cover slightly.
- **`compact`:** accepted for callers; the card has one size. Phone uses `columnMinWidth=140` for two columns.
- **Notes:** `contain: layout style`; `height: 100%` so it fills VirtualGrid's fixed row. `content-visibility: auto` ONLY when `deferOffscreen` (non-virtualized grids). Skeleton until the image loads; `markIfComplete` skips the fade when the image is already decoded; image retry on error (3 attempts with backoff).

## GalleryListItem
- **Props:** `{ gallery: Gallery, progress?: ReadProgress, onOpen?: (gallery) => void, deferOffscreen?: boolean (default false) }`
- **Events:** none (calls onOpen callback)
- **Used by:** `GalleryGrid.svelte`
- **Notes:** List view. Thumbnail (left, 52x70), middle: title + tag pills, right: category pill + lang badge + page count. Natural height ≈ 92.8px → `LIST_ROW_HEIGHT = 93` in `utils/layout.ts`. CSS `contain: layout style paint`; `content-visibility: auto` only with `deferOffscreen` (LocalPage). Uses `--card-bg`/`--card-border` vars. Flat hover: background tint + border shift only. Skeleton placeholder + crossfade on img load. Image retry on error (3 attempts with backoff, uses reactive state).

## VirtualGrid
- **Props:** `{ items: any[], rowHeight: number | ((columnWidth) => number), columnMinWidth: number, gap?: number (default 0), buffer?: number (default 8), onScrollNearEnd?: () => void, onVisibleRangeChanged?: (start, end) => void, scrollEndThreshold?: number (default 200), recheckTrigger?: number (default 0), initialScrollTop?: number (default 0), onScrollPositionChange?: (scrollTop) => void, children: snippet(item, index), footer?: snippet }`
- **Extra props:** `padX?: number (default 32)`, `padY?: number (default 32)` — grid padding, applied inline so the math and the CSS always match. Phone uses 12 / 14 with `columnMinWidth=140`, `gap=10` (two columns).
- **Used by:** `GalleryGrid.svelte`, `SearchPage.svelte` (card mode)
- **Notes:** Virtualized CSS grid. Columns are computed in JS and rendered with `repeat(columns, minmax(0,1fr))` + `grid-auto-rows: <rowHeight>px`, so the DOM always matches the virtual math. `rowHeight` as a function receives the real stretched column width (cards with aspect-ratio thumbnails grow with the column; a fixed number made rows drift and the grid jump). Resolved height is rounded to an integer to avoid sub-pixel drift. `onVisibleRangeChanged` fires when the range, the `items` array or `recheckTrigger` changes; it runs `untrack`ed so parent store reads don't re-trigger it. `initialScrollTop` is applied once after mount. Footer is an extra virtual row with fixed small height (`FOOTER_HEIGHT = 64px`), not the full `rowStride`. `dataRows = ceil(items.length / columns)`, `totalRows = dataRows + 1` when footer exists. Spacer height = `dataHeight + footerH + 64` where `dataHeight = dataRows * rowStride - gap`, `footerH = FOOTER_HEIGHT + gap`. Footer rendered as `position: absolute` div with `transform: translateY(footerY)`, height = `FOOTER_HEIGHT`. Footer only rendered when its row index falls within the visible range (`footerVisible` derived). Uses `ResizeObserver` for container width/height. Computes column count from `columnMinWidth` using gap-aware formula. Only renders visible rows ± buffer. Visible items container is `position: absolute` with `will-change: transform`. Scroll container uses `min-height: 0` (required for flex overflow). Scroll handler throttled via `requestAnimationFrame`. `recheckTrigger` prop: increment to force scroll-proximity recheck. `$effect` re-checks scroll proximity on `items.length` or `recheckTrigger` change — snapshots distance-from-bottom synchronously before rAF to handle the case where appended items grow the spacer before measurement. Uses `Math.ceil` on distance calculation to handle subpixel rounding. Uses `item.gid` as {#each} key.

## VirtualList
- **Props:** `{ items: any[], rowHeight: number, gap?: number (default 0), buffer?: number (default 20), onScrollNearEnd?: () => void, onVisibleRangeChanged?: (start, end) => void, scrollEndThreshold?: number (default 200), recheckTrigger?: number (default 0), initialScrollTop?: number, onScrollPositionChange?: (scrollTop) => void, children: snippet(item, index), footer?: snippet }`
- **Used by:** `GalleryGrid.svelte`, `SearchPage.svelte` (list mode)
- **Notes:** Virtualized single-column list. Each item is wrapped in a fixed `height: rowHeight` row so the real stride always equals the virtual stride (callers pass `LIST_ROW_HEIGHT`). Same footer pattern as VirtualGrid but simpler (1 column). `totalCount = dataCount + 1` when footer exists. Spacer height = `dataHeight + footerH + 64` where `dataHeight = dataCount * rowStride - gap`, `footerH = FOOTER_HEIGHT + gap` (`FOOTER_HEIGHT = 64px`). Footer rendered with `transform: translateY(footerY)`, height = `FOOTER_HEIGHT`. Footer only rendered when within visible range. Flexbox column layout. All heights are `$derived`, recalculate on every items change. Scroll container uses `min-height: 0`. `recheckTrigger` prop for post-sync recheck. Same snapshot-based scroll proximity recheck as VirtualGrid. Uses `item.gid` as {#each} key.

## GalleryGrid
- **Props:** none
- **Events:** none (uses gallery stores + thumbnail-ready/gallery-enriched event listeners)
- **Used by:** `+page.svelte` (home page)
- **Notes:** Supports card/list toggle via `viewMode` store. Card size configurable via `cardSize` store. Toolbar: gallery count, hide filter input (funnel icon), refresh button (home mode), view toggle, filter button. Click opens GalleryDetail. **Feed survives navigation:** module-level `savedScrollTop`/`savedHasMoreRemote`/`savedIsOffline`; on remount with a non-empty `$galleries` (and not offline) the feed, backend cursor and scroll offset are kept instead of re-syncing page 1. The refresh button (or clearing filters / toggling view mode) resets it. Filter sidebar slide-in (no blur). On startup: shows skeleton grid, resets sync cursor, calls `sync_next_page` which returns the full gallery array directly. Galleries are appended to the master list from the command's return value — no streaming events, no DB queries for the gallery list. `syncInFlight` flag prevents concurrent `syncNextPage` calls (blocks `autoSync` during `startFreshSync`). Thumbnails update in-place via `thumbnail-ready` events, coalesced per animation frame (`onThumbnailsReadyBatched` + `applyThumbPaths`); enrichment updates via `gallery-enriched` events. Both handlers update both `$galleries` (master list) and `sortedUnfiltered` so sorted view stays current. Progress refresh only on detail close. Infinite scroll: `recheckTrigger` counter signals VirtualGrid/VirtualList to re-check scroll proximity after `syncingMore` resets. After a successful batch, a deferred `recheckTrigger++` is scheduled after `AUTO_SYNC_COOLDOWN_MS + 50ms` so the VirtualGrid snapshot-based recheck can detect if the user is still near the old bottom and trigger the next fetch automatically. Up to 5 consecutive errors before giving up. Offline fallback after 3s timeout (only case where DB is queried for gallery list). Search mode uses DB pagination. Card gap: 16px. Uses i18n. Loading indicator (animated dots + text) shown inside virtual scroll footer while fetching next page. Footer states: loading dots while fetching; "No more galleries" only when `hasMoreRemote` is false.
- **Hide filter (content blocker):** Toolbar input with funnel icon (home mode only, hidden in search mode). 250ms debounce. **Excludes** galleries matching the term — the opposite of search. Matches title, title_jpn, category, uploader, tags (case-insensitive substring). Pure view-layer transform.
- **Sort feature:** FilterPanel "Sort" button writes `sortScope` and calls `handleSort`. Default sort count is **100** (first preset); restores to previous `$sortScope.count` if a sort was already committed. `handleSort` follows a strict sequence: **(1) Fetch** — if target count > `$galleries.length`, show progress overlay and call `fetchOneBatch` sequentially until `get(galleries).length >= target` or `hasMoreRemote` false; in date mode, keep fetching until oldest gallery in latest batch is older than the cutoff. Skip fetch if enough already loaded. **(2) Sort** — read master list with `get(galleries)` (not `$galleries` — avoids stale closure across `await` boundaries), slice/date-filter to scope, sort with `applySortToList`, store result in `sortedUnfiltered`. **(3) Render** — set `sortActive=true`. A single `$effect` watching `$sortActive`+`sortedUnfiltered`+`$homeFilter`+`debouncedFilter` applies the hide-filter and writes `$sortedGalleries` — this is the only writer of `$sortedGalleries`. No direct write in `handleSort` or `cancelSortFetch`. **(4)** When `homeFilter`/`quickFilter` changes while sort is active, the same `$effect` re-runs step 3 on `sortedUnfiltered` without re-sorting or re-fetching. `$sortFetchProgress = { fetching: true }` is set inside the `try` block so `finally` is guaranteed to clear it. `clearSort` increments cancel token + resets `sortActive`, `sortedGalleries`, `sortedUnfiltered`. Progress ETA: each `sync_next_page` ≈ 2s, returns 25 galleries. Sort banner shown: "Sorted by {field} · {count} galleries" + "Clear sort" button. `onScrollNearEnd` is no-op while `sortActive`.
- **Sort progress overlay:** Absolute-positioned overlay over the grid area (z-index 50, `pointer-events: all`). Shows fetch progress bar + label + Cancel button. Disappears when fetch phase ends.
- **filteredGalleries derivation:** `$derived.by` chain: `$galleries` → exclude quickFilter text matches → exclude `homeFilter` criteria → `filteredGalleries`. homeFilter applied only in home mode (not search mode). All galleries stay in the store; non-matching ones are hidden from view. No IPC, no DB queries. Count display shows "Hiding X of Y" when quickFilter or homeFilter is active. Filter button shows active state when homeFilter has any criteria set (even when panel is closed). If all loaded galleries are hidden, shows empty state with "Clear" button.
- **Auto-fill loop:** When a filter is active and `filteredGalleries.length` changes, a `$effect` increments `recheckTrigger`. VirtualGrid/VirtualList's own recheck `$effect` then measures `distFromBottom` — if the visible content is shorter than the container (or user is already at the bottom), it calls `onScrollNearEnd` → `autoSync`. `autoSync` schedules a further deferred `recheckTrigger++` after `AUTO_SYNC_COOLDOWN_MS + 50ms`, which repeats the cycle. The loop self-terminates when either: (a) enough matching galleries are loaded that the content overflows the viewport and the user is no longer at the bottom, or (b) `hasMoreRemote` becomes false. All fetches go through the same `autoSync` path with `syncInFlight` guard and cooldown — no runaway fetching. Matching galleries render immediately as each batch arrives; the loading indicator stays visible in the footer throughout.

## GalleryDetail
- **Props:** `{ fullPage?: boolean (default false) }`
- **Events:** none
- **Used by:** `+page.svelte`
- **Notes:** Two modes controlled by `detailExpanded` store + `fullPage` prop:
  - **Collapsed** (default, `fullPage=false`): Slide-in fixed side panel from right (520px). Renders with backdrop overlay outside `<main>`.
  - **Expanded** (`fullPage=true`): Full-page inline view. Page content in `<main>` is hidden via `.page-content.hidden`; detail fills entire content area as a flex child. No overlay, no fixed positioning, no animation.
  - **Expand is sticky:** `detailExpanded` persists in the store and is never reset on gallery open/close. Once the user expands, every subsequently opened gallery opens in full-page mode. The only way to leave expanded mode is the collapse button (compress icon → `toggleExpanded` sets `detailExpanded=false`, keeps detail open as side panel) or the back button.
  - **Back button (full-page mode):** calls `handleCollapse` — sets `detailGallery=null` only, does NOT touch `detailExpanded` — closes detail and returns to the gallery. On reopen, the gallery opens in full-page mode again (expand is still sticky).
  - **Collapse button:** calls `toggleExpanded` — sets `detailExpanded=false` only — returns to side-panel mode while keeping the same gallery open.
  - **Escape key:** same as back button in full-page mode; same as close in panel mode.
  - `+page.svelte` passes `fullPage={$detailExpanded && !!$detailGallery}`. Single component instance always rendered inside `<main>` — no mount/unmount on expand/collapse.
  - Preview thumbnail size configurable (80–200px, default 120) via `detailPreviewSize` store.
  - **Gallery session:** On open, calls `openGallerySession(gallery, isLocal)` (`stores/gallerySession.svelte.ts`) and renders from it: `session.totalPages`, `session.thumbs`, `session.ready`, `session.error`. The detail page holds no page state of its own. Reopening the same gallery (for example coming back from the reader) reuses the same session, so nothing is fetched again.
  - **Lazy page grid:** One `pageCell` action per cell registers it with a single shared IntersectionObserver (rootMargin 400px). A cell entering view calls `session.requestThumb(idx)` (which fetches the cell's batch first if needed); a cell leaving view calls `session.dropThumb(idx)` so fast scrolling never queues hundreds of downloads. Cells render the thumbnail with the `fadeIn` action, otherwise a skeleton.
  - **First-batch failure:** `.pages-error` block with a Retry button (`session.retry()`) instead of an endless skeleton.
  - **Opening the reader:** `openReader(startPage?)` sets `readerGallery` to `{ gid, token, title, pages: [], total_pages: session.totalPages }` and `readerPage`. The reader reads pages from the session, not from `pages`.
  - **Closing:** `releaseGallerySession()` pauses the session (`setActiveDetailGallery(null)`) unless the reader is taking over. The session itself is kept until another gallery is opened.
  - **Hero:** Blurred cover backdrop (fades out downward), cover with shadow, category pill, title, Japanese title, uploader · date, stat pills (rating, pages, size, language) and a reading progress bar when there is saved progress. Actions sit under the hero: Read ("Continue · p.N" when there is unfinished progress), Download / Delete, Favorite ("Favorited" with the folder colour), Search similar (artist tags, else group tags, else the title without bracketed parts). On the phone sheet, Read spans the full width and the others share a 3-column row.
  - **Tags:** Grouped by namespace; clicking a tag starts a search for it (`requestSearch`) and closes the detail. Local galleries show static chips.
  - **Feedback:** Download/delete/sync results are shown with `toast()`; destructive actions (remove from library) ask through `confirmDialog()`. Rating is shown with `StarRating`.
  - Action buttons: Read, Download*, Favorite*, Rate*, Search Similar* (*disabled placeholders). Escape: closes entirely in full-page mode (same as back button), closes in panel mode.
  - **z-index:** Collapsed overlay 500, panel 510. Full-page mode: `z-index: auto` (position static). `FavoriteDialog` uses z-index 600/601 to ensure it always renders above the detail panel regardless of mode.
  - **Phone bottom-sheet mode:** When `deviceClass === "phone"` and not `fullPage`, the panel gets class `bottom-sheet`: `top:auto; bottom:0; left:0; width:100%; height:92dvh; border-radius top corners; slideUp animation`. Overlay backdrop still present. Expand/full-page mode still available on phone — the `.bottom-sheet` class is only added in non-fullPage mode.

## GalleryReader
- **Props:** none (uses reader stores)
- **Events:** none
- **Used by:** `+page.svelte`
- **Notes:** Full-screen overlay (z-1000). Renders from the open `GallerySession` (`currentGallerySession()` / `openGallerySession`) shared with GalleryDetail, so thumbnails, page entries and images already loaded in either view are reused. Calls `session.beginReading()` on open and `session.endReading()` on close (cancels queued image downloads and clears the backend reader focus).
- **Loading and preloading:** `session.focus(page)` is called 120ms after the current page settles (debounced so holding an arrow key does not flood the queue). It tells the backend which page is current (`set_reader_focus`, which reorders the download queue and drops far-away queued pages) and preloads the next 3 and previous 1 pages. While a page loads, its blurred thumbnail is shown under a spinner. A failed page shows a Retry button; a cancelled load is not an error.
- **Local galleries:** The same reader shows local-library galleries when `readerLocal` is true. The session is opened with `local = true` (pages are files on disk, no downloads); progress and the reading session are saved with `isLocal = true` (library.db); closing returns to `localDetailGallery` instead of `detailGallery`.
- **Modes:** Page mode and scroll mode (`readerMode`), reading direction LTR/RTL (`readerDirection`), fit screen / fit width (`readerFit`), one or two pages (`readerLayout`) with the cover shown on its own (`readerCoverAlone`). All persist in localStorage. Scroll mode finds the current page by binary search over page offsets on scroll and loads pages through a per-page IntersectionObserver rooted at the scroll container.
- **Two-page layout:** `currentPage` is always the first page of the visible spread (`spreadStart`). With the cover on its own, page 1 shows alone and pairs are (2,3), (4,5)…; otherwise (1,2), (3,4)…. In RTL the later page is on the left. Two pages need fit screen, so choosing them switches fit width off; in fit width the layout falls back to one page. Next/previous move by a whole spread, the strip highlights both pages, and progress saves the last visible page.
- **Auto-advance:** The play button (or P) turns pages every `readerAutoInterval` seconds (3/5/8/12) once the visible pages have loaded. It pauses while zoomed or while the settings panel is open, scrolls down tall pages in fit width before turning, and stops at the last page.
- **Settings panel:** The sliders button (S or ?) opens a panel under the top bar with mode, pages, cover, direction, fit and auto-advance interval, plus a keyboard shortcut list (hidden on touch devices). It keeps the bars visible while open; Esc or a click on the page closes it.
- **Zoom (page mode):** Double-click toggles 2.5x at the cursor; Ctrl+wheel zooms at the cursor (max 5x); drag pans while zoomed; pan is clamped to the visible page(s). Zoom transforms `.page-stage`, the element that holds the visible page(s). Turning the page resets zoom.
- **Input:** Click zones (left/right third turn the page, mirrored in RTL; centre toggles controls). Plain wheel turns pages in page mode. Touch swipe turns pages. Keys: Esc (close settings, exit zoom, fullscreen, then close), F fullscreen, M mode, D one/two pages, P auto-advance, S or ? settings, arrows, Space (scroll within a tall page, then advance), PageUp/PageDown, Home/End.
- **Controls:** Header and bottom bar flash on open, then auto-hide; the cursor hides with them. Moving the mouse to the top edge (72px) or bottom edge (~130px) reveals the bars, which hide again 0.9s after the pointer leaves the edge. Bars toggled on with a centre click stay until toggled off. A small page counter stays visible while controls are hidden. Fullscreen uses `@tauri-apps/api/window` (`setFullscreen`).
- **Preview strip:** Thumbnails for every page, each registered with an IntersectionObserver rooted at the strip (`node.closest`), requesting thumbnails through `session.requestThumb` / `session.dropThumb`. The strip keeps the current page centred.
- **Progress:** Reading progress is saved 800ms after the page settles and on close.
- **Rate limits:** A `rate_limited` download event shows a toast instead of a silent stall.
- **Navigation flow:** Grid → Detail → Reader → (back/Escape) → Detail → (back/Escape) → Grid. `readerSourceGallery` holds the detail gallery to return to. Returning to the detail reuses the session, so no page list or thumbnail is fetched again.

## FavoriteDialog
- **Props:** `{ gid: number, token: string, currentFavcat: number | null, currentNote: string, onClose: () => void, onUpdated: (favcat, favnote) => void }`
- **Used by:** `GalleryDetail.svelte`
- **Notes:** Modal dialog for adding/changing/removing a gallery from a favorite folder. Fixed-position backdrop + centered dialog. Loads folder names via `getFavoriteFolders()` on mount; falls back to 10 generated "Favorite N" entries on error. Save calls `addFavorite`; Remove calls `removeFavorite`. Escape key calls `onClose`. z-index: backdrop 600, dialog 601 — must stay above GalleryDetail panel (510) and overlay (500) in all modes including full-page (z-index: auto). Do NOT lower z-index below 600.

## FilterPanel
- **Props:** `{ onClose: () => void, onSort?: () => void }`
- **Used by:** `GalleryGrid.svelte`
- **Notes:** Client-side hide filter + sort scope UI for the home page. The containing `.filter-sidebar` in GalleryGrid gets class `bottom-sheet` on phone — slides up from bottom (`85dvh`, rounded top corners, `slideUp` animation) instead of from the right. Fields: tags include/exclude, categories (checkbox grid), min rating, pages range, language, uploader. "Apply" commits to `homeFilter` store and calls `onClose`. "Clear" resets `homeFilter` and calls `onClose`. "Sort" commits `homeFilter` + writes `sortScope` store, then calls `onSort` (triggers `handleSort` in GalleryGrid) + `onClose`. Form pre-populated from current stores on mount.
- **Sort section (Sorted By):**
  - **Field selector:** dropdown — Date posted / Rating / Page count / Title. Direction toggle (Asc/Desc).
  - **Scope tabs:** "Gallery count" | "Date range" (mutually exclusive).
  - **Count mode:** Preset buttons (100, 250, 500, 1000) + free-form number input "Sort across ___ galleries". Hint shows whether fetch is needed.
  - **Date mode:** "Last ___ days" number input. Fetches until oldest gallery in latest batch is older than cutoff.
- **Sort state local to form:** `sortScopeMode`, `sortCount`, `sortDays`, `sortField`, `sortDir`. Written to `sortScope` store only on Sort click.

## Slider
- **Props:** `{ min?: number (default 0), max?: number (default 100), step?: number (default 1), value: number (bindable), disabled?: boolean, onChange?: (value: number) => void }`
- **Events:** none (mutations via bindable `value` prop + optional `onChange` callback)
- **Used by:** `GalleryDetail.svelte` (preview size), `GalleryReader.svelte` (page navigation), `SettingsPage.svelte` (card size, detail preview size)
- **Notes:** Fully custom range slider — no browser default styling (`-webkit-appearance: none`). Track: 9px tall pill. Filled portion (left of thumb) uses `--accent`; unfilled portion uses `--bg-elevated`. Thumb: 20px circle, `--bg-primary` fill, `--accent` 2.5px border, drop shadow. Focus ring: `--accent-subtle` glow. Hover/active states on thumb. Works in both light and dark themes via existing design tokens. `.slider-wrap` root element has `flex: 1; min-width: 0` — place inside a flex row for correct sizing. For fixed-width context, wrap in a `div` with explicit `width`. Fill percentage computed via `$derived` from `(value - min) / (max - min)` injected as CSS `--fill` custom property on the input element.

## TagInputAutocomplete
- **Props:** `{ includeTags: TagSuggestion[] (bindable), excludeTags: TagSuggestion[] (bindable), onFocus?: () => void }`
- **Events:** none (mutations via bindable props)
- **Used by:** `SearchPage.svelte`, `FilterPanel.svelte`
- **Notes:** Self-contained tag input with autocomplete dropdown + include/exclude chip display. Calls `search_tags_autocomplete` IPC with 200ms debounce. Dropdown shows namespace:name rows; left click = include, right button (−) = exclude. Chips support +/− prefix toggle (include↔exclude) and × remove. Exposes `clear()` method to reset all state. `onFocus` callback fires on input focus (used by SearchPage to close history dropdown). Styles are scoped to the component. Chips have `margin-top: 0.4rem` gap from the input row.

## SettingsPage
- **Props:** none
- **Used by:** `+page.svelte` (settings nav)
- **Notes:** Left nav with icons + content column (max 760px). Phone: the nav becomes a horizontal tab strip and rows stack. Each section is a header + grouped cards of rows (label and hint on the left, control on the right). Sections: Account, Theme, Preference, Storage, Network (disabled, "Soon"), Downloads, About.
  - **Account:** status card (avatar, Signed in / Not signed in, Logout). The sign-in form (browser login via `open_login_window` + `webview-login-cookies`, or manual cookies) shows when signed out or after "Sign in again".
  - **Theme:** colour scheme picker with previews, view mode and layout preset as segmented controls, card and preview size sliders.
  - **Storage:** cache folder (Browse uses the dialog plugin's folder picker), page cache limit with usage bar, thumbnail cache limit (`set_thumb_cache_max_mb`), forget unopened galleries after N days (`set_gallery_retention_days`), reading history retention, and a Danger zone with Clear page cache / Clear cache (both confirmed with `confirmDialog`).
  - **Downloads:** library folder with Browse / Reset.
  - Slider changes are saved 400ms after they settle. Results and errors are shown as toasts. Folder changes offer "Restart now".

## HistoryPage
- **Props:** none
- **Used by:** `+page.svelte` (history nav)
- **IPC:** `get_reading_history`, `get_galleries_by_gids`, `get_read_progress_batch`, `download_thumbnails_for_gids` (via `createThumbRequester`)
- **Notes:** Groups sessions by day (Today, Yesterday, then dates) with one row per gallery per day (pages read and time summed). Each row shows the cover, title, category, time, pages read, duration and a progress bar with "page / total" or "Finished". Clicking a row opens the gallery detail. Skeleton rows while loading; Load more pagination. Listens to `thumbnail-ready` (batched) to fill covers.

## SearchPage
- **Props:** none
- **Used by:** `+page.svelte` (search nav)
- **Stores:** `stores/search.ts` (searchResults, searchQuery, searchNextUrl, searchHasMore, searchLoading, searchCategoryMask, searchAdvancedOptions, searchHideFilter, searchIncludeTags, searchExcludeTags)
- **IPC:** `search_exhentai`, `get_search_history`, `clear_search_history`, `download_thumbnails_for_gids`, `search_tags_autocomplete`
- **Events:** `thumbnail-ready`, `gallery-enriched` (both update master list AND `sortedUnfiltered` so sorted view stays current)
- **Sections (top to bottom):**
  1. Combined input row: search bar (flex:3, ~60%) + `TagInputAutocomplete` (flex:2, ~40%) side-by-side + Search button at far right. History dropdown opens under search bar focus and spans full combined width of both inputs (right offset = `calc(-66.6667% - 0.5rem)`). Tag autocomplete dropdown opens under tag input focus and matches only the tag input width. Only one dropdown is open at a time: focusing search bar closes tag dropdown; focusing tag input (`onFocus` prop) closes history dropdown. Clear (×) buttons are absolutely positioned inside each input wrapper at `right: 0.5rem`.
  2. Tag chips row (inside `TagInputAutocomplete`, shown when tags present): green (+) include chips and red (−) exclude chips; click mode prefix to toggle include↔exclude; "×" to remove
  3. Category exclusion chips (bitmask)
  4. Advanced toggle → expanded panel: search_name, search_tags, search_description, show_expunged, search_torrent_filenames, only_with_torrents, search_low_power_tags, search_downvoted_tags (all checkboxes); minimum_rating dropdown (Any/2★–5★); pages-between range inputs
- **Query building:** `buildSearchQuery(freeText)` combines free text + all include tags as `namespace:"name"` + all exclude tags as `-namespace:"name"`, joined with spaces. This combined string is passed as `query` to `search_exhentai` and saved to search history, but is **never stored back** into `$searchQuery`. `$searchQuery` holds free text only. The combined string is kept in a local `lastCombinedQuery` variable for pagination.
- **History recall:** `parseSearchString(raw)` parses a full history string back into `{ freeText, includeTags, excludeTags }`. Regex handles `namespace:tag`, `namespace:"multi word"`, `namespace:"exact$"`, and minus-prefixed exclusions. Clicking a history entry calls this, sets `$searchIncludeTags`/`$searchExcludeTags` to the parsed chips, puts `freeText` into the search input, and executes the search. The search bar shows only free text; tags appear as chips.
- **Tag click from GalleryCard:** Adds the tag to `searchIncludeTags` (green chip) and navigates to search, instead of setting raw text in the search bar.
- **Notes:** Results in VirtualGrid/VirtualList. Infinite scroll via cursor-based pagination. Cooldown guard (`SEARCH_COOLDOWN_MS = 2000`). Gid deduplication. Client-side hide filter. Viewport-driven thumbnail downloading.
- **Sort feature:** Inline sort bar shown below toolbar when `hasSearched && !$searchSortActive`. Controls: field dropdown (Date/Rating/Pages/Title), direction toggle (Asc/Desc), preset buttons (100/250/500/1000), free-form count input, Sort button. `handleSearchSort()` follows the same 4-step pattern as GalleryGrid: **(1) Fetch** — if `$searchResults.length < count`, fetch via `searchExhentai` with current `lastCombinedQuery`/`$searchNextUrl`/`$searchCategoryMask`/`$searchAdvancedOptions` until count reached or `$searchHasMore` false; uses `get(searchResults)` after each await to avoid stale closure. **(2) Sort** — `applySortToList(get(searchResults).slice(0, count), ...)` → stored in local `sortedUnfiltered`. **(3) Render** — set `searchSortActive=true`; `$effect` watching `searchSortActive`+`sortedUnfiltered`+`debouncedHideFilter` writes `$searchSortedGalleries`. **(4)** Hide filter changes reactively re-filter `sortedUnfiltered`. Progress overlay same as GalleryGrid (position: absolute, inset 0, z-index 50). Sort banner: "Sorted by {field} · {count} results" + Clear button. `onScrollNearEnd` no-op while sort active. Sort state cleared on new search execution. No date-range mode (count-only).

## LocalGalleryCard
- **Props:** `{ gallery: Gallery }`
- **Events:** none (sets `$localDetailGallery` store directly on click)
- **Used by:** `LocalPage.svelte` (card grid view)
- **Notes:** Local-only card variant — does NOT use `GalleryCard`. Uses `convertFileSrc(gallery.thumb_path)` directly (no `thumbSrc()` utility, no remote URL fallback — local galleries always have a local thumb). Sets `$localDetailGallery = gallery` on click. No search-tag navigation, no `ReadProgress` display. Same visual structure as `GalleryCard` (3:4 aspect thumb, category pill, title, lang badge, page count, tag pills). CSS `contain: layout style paint` + `content-visibility: auto`.

## LocalPage
- **Props:** none
- **Events:** none (uses `localDetailGallery` store)
- **Used by:** `+page.svelte` (downloads nav)
- **Notes:** Renders local gallery grid/list. Uses `LocalGalleryCard` (not `GalleryCard`) for card mode. List mode still uses `GalleryListItem` via `openDetail` callback (sets `$localDetailGallery`). Download queue status banner. Import folder dialog. Queue download overlay. `libraryRefreshTick` store triggers full reload after delete.

## LocalGalleryDetail
- **Props:** none (reads `$localDetailGallery` store)
- **Events:** none
- **Used by:** `+page.svelte` (always rendered, outside main layout)
- **Notes:** Fixed right-side panel (520px). Fully offline — no ExHentai calls. Cover image via `convertFileSrc(gallery.thumb_path)`; fallback to `convertFileSrc(pages[0].file_path)` if no thumb. Calls `get_local_gallery_pages(gid)` on open. Page previews via `convertFileSrc(page.file_path)` per page. Actions: Read (opens the shared `GalleryReader`), Edit Metadata, Delete. On Read/open-page: starts a local reading session, sets `readerLocal = true`, `readerSessionId`, `readerPage`, `readerSourceGallery` and `readerGallery` (`showkey: null`), then clears `$localDetailGallery`. On delete: increments `libraryRefreshTick`. Reading progress via `get_read_progress(gid, true)` / `start_reading_session(gid, now, true)` — `isLocal=true` routes to `library.db`. **Field names:** `LocalPage` fields are snake_case (`page_index`, `file_path`) — never camelCase.

## Toaster
- **Props:** none
- **Used by:** `+page.svelte` (mounted once)
- **Notes:** Renders the `toasts` store (`stores/toast.ts`) bottom-right (above the tab bar on phone). Toasts can carry one action button. Replaces the old inline status messages and `alert()` calls.

## ConfirmDialog
- **Props:** none
- **Used by:** `+page.svelte` (mounted once)
- **Notes:** In-app modal for `confirmDialog()` (`stores/dialog.ts`). Enter confirms, Escape cancels (captured so the page underneath does not also react). Destructive dialogs style the confirm button as danger. Replaces native `confirm()` popups (except LocalMetadataEditor's remove-page yes/no).

## StarRating
- **Props:** `{ rating: number, size?: number }`
- **Used by:** `GalleryDetail.svelte`
- **Notes:** Five stars with partial fill for fractional ratings.

## PlaceholderPage
- **Props:** `{ titleKey: string, messageKey: string, icon?: string }`
- **Used by:** `+page.svelte` (popular, watched pages)
- **Notes:** Large accent icon tile, "Soon" pill, title, message and a "Search galleries instead" button. The Sidebar marks these pages with a "Soon" pill too.

## FavoritesPage
- **Notes:** Folder tabs (horizontal strip; mouse wheel scrolls it sideways; right edge fades) above a responsive grid of `GalleryCard`s (`--card-min` = `cardSize`, 140px compact cards on phone). Paged with Load more.

## Performance patterns
- **CSS containment:** All cards/list items use `contain: layout style paint` + `content-visibility: auto`.
- **Scroll throttling:** VirtualGrid/VirtualList use `requestAnimationFrame`.
- **Store updates:** New array references on every store update (spread syntax). Svelte 5 reactivity requires distinct references for derived/prop propagation.
- **Flat hover:** Cards use border-color + background shift only — no shadows or transforms.
- **will-change: transform:** Only on virtual scroll containers.
- **Detail close guard:** Progress refreshed only on detail close transition.
- **Fixed card height:** GalleryCard info section uses fixed height 8.5rem. VirtualGrid `rowHeight` must match: `cardSize * (4/3) + 138` (image aspect 3:4 + info section + border).
- **Absolute positioned visible container:** VirtualGrid/VirtualList visible items container is `position: absolute`, preventing layout jumps when items stream in or total height changes.
- **Padding-aware scroll math:** Total height includes +64px for 2rem top+bottom padding. Scroll position adjusted by -32px for top padding. OffsetY includes +32px for top padding. Column count uses `containerWidth - 64` (subtracts horizontal padding). CSS horizontal padding is `2rem`.
- **Virtual scroll buffer:** VirtualGrid ≥8 rows, VirtualList ≥20 items.
- **Gap-aware row stride:** `rowStride = rowHeight + gap`.
- **Stable {#each} keys:** `item.gid` as key.
- **Image retry on error:** GalleryCard/GalleryListItem retry failed image loads up to 3 times with increasing delay. Uses reactive state (not direct DOM manipulation) to avoid conflicts with Svelte's binding.
- **Gap-aware column count:** VirtualGrid column calculation uses `floor((gridWidth + gap) / (minWidth + gap))` to match CSS `auto-fill` behavior.
- **Scroll container sizing:** VirtualGrid/VirtualList scroll containers use `min-height: 0` (required for flex children with overflow-y: auto to actually scroll instead of expanding).
- **Scroll container isolation:** VirtualGrid/VirtualList scroll containers use `contain: strict` (implies size+layout+style+paint) so scrolling never triggers layout recalculation or repaint outside the scroll area. Safe because the container is sized by flex parent, not its children.
- **Header z-index above scroll container:** SearchPage `.search-header` uses `position: relative; z-index: 10` to stack above the `contain: strict` scroll area and allow the history dropdown (position: absolute) to overflow visibly over the results. Do NOT use `contain: layout/paint` on headers that have overflow dropdowns — paint containment clips absolutely-positioned children.
- **Button transitions — no box-shadow:** Toolbar buttons (GalleryGrid, SearchPage) use `transition: background 0.1s, color 0.1s` only. No `box-shadow` in transitions — box-shadow animation triggers repaint every frame.
- **Reactive scroll-end re-check:** VirtualGrid/VirtualList use `$effect` on `items.length` and `recheckTrigger` to re-check `distFromBottom` after items are appended or sync completes. Prevents infinite scroll from stalling when user is already near the bottom and stopped scrolling. Uses double-`requestAnimationFrame` to defer until DOM has laid out new content (prevents runaway fetch loops that occurred with `queueMicrotask`).
- **Footer as virtual row:** Footer is +1 extra row in the virtual item count but uses a small fixed height (`FOOTER_HEIGHT = 64px`) instead of `rowStride`. `totalRows = dataRows + 1` (grid) / `totalCount = dataCount + 1` (list). Spacer height = `dataHeight + footerH + 64` (footer height is independent of row stride). Footer positioned with `transform: translateY(footerY)`, height = `FOOTER_HEIGHT`. `footerVisible` derived checks if footer row falls within visible range. All values are `$derived`.
- **Detail and reader state:** Page entries, thumbnails and images live in `GallerySession` as `SvelteMap`/`SvelteSet`, so a write to one page only updates that page's cell.
- **Hover rules:** `:hover` styles live in `@media (hover: hover)` blocks so they never stick after a tap on touch screens; hover selectors exclude active/selected states so the active state always wins.
- **Single app tree:** `+page.svelte` renders one `<main>` for desktop and phone (phone adds `MobileTopBar`/`BottomTabBar` as siblings), so switching device class never remounts the current page.
- **Image fade-in:** The `fadeIn` action (`utils/fadeIn.ts`) fades images in once decoded instead of popping in.
