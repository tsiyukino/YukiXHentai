# Frontend Stores
> Last updated: 2026-03-28 (deviceClass, sidebarDrawerOpen added) | Affects: src/lib/stores/

## Local library stores (stores/localLibrary.ts)

### localDetailGallery
- **Shape:** `Writable<Gallery | null>`
- **Default:** `null`
- **Used by:** `LocalPage.svelte` (via `LocalGalleryCard` — sets on card click), `LocalGalleryDetail.svelte` (reads; sets null on close)
- **Notes:** Non-null when the local detail panel is open. Independent from `detailGallery` (online flow). `LocalGalleryCard` sets it directly on click — no `onOpen` callback needed.

### localReaderGallery
- **Shape:** `Writable<LocalReaderGallery | null>`
- **Type:** `{ gid: number, title: string, pages: LocalReaderPage[], total_pages: number }`
- **Default:** `null`
- **Used by:** `LocalGalleryDetail.svelte` (writer), `LocalGalleryReader.svelte` (reader)
- **Notes:** Non-null when the local reader is open. Built from `LocalPage[]` returned by `get_local_gallery_pages`. `pages[i].file_path` is the raw filesystem path — **snake_case**, never camelCase.

### localReaderPage
- **Shape:** `Writable<number>`
- **Default:** `0`
- **Used by:** `LocalGalleryDetail.svelte` (sets initial page), `LocalGalleryReader.svelte` (navigation)

### localReaderMode
- **Shape:** `Writable<"page" | "scroll">`
- **Default:** `"page"`
- **Used by:** `LocalGalleryDetail.svelte` (sets on open), `LocalGalleryReader.svelte`

### localReaderSourceGallery
- **Shape:** `Writable<Gallery | null>`
- **Default:** `null`
- **Used by:** `LocalGalleryDetail.svelte` (writer — saves gallery before opening reader), `LocalGalleryReader.svelte` (reader — restores detail on close)
- **Notes:** Mirrors `readerSourceGallery` in the online reader flow. Set by detail immediately before clearing `$localDetailGallery`. Read and cleared by reader on close to restore the detail panel.

## Auth stores (stores/auth.ts)

### isLoggedIn / authLoading / authMessage
- Standard auth state. See Phase 1.

## Gallery stores (stores/galleries.ts)

### galleries / totalCount / syncing / syncMessage / browsePage
- Standard gallery browse state. In home mode, `galleries` is populated directly from `sync_next_page` return values — each call returns a batch of Gallery objects which are appended to the array. No DB reload, no streaming events. Thumbnails and enrichment update individual entries in-place via `thumbnail-ready` and `gallery-enriched` event listeners.

### syncProgress
- **Shape:** `Writable<SyncProgress | null>`
- **Used by:** `GalleryGrid.svelte`

### activeFilter / activeSort / searchActive
- Search/filter state. See Phase 3.

### quickFilter
- **Shape:** `Writable<string>`
- **Default:** `""`
- **Used by:** `GalleryGrid.svelte`
- **Notes:** Text-based hide-filter term for the home gallery grid. Pure view-layer exclusion applied before `homeFilter` in the `filteredGalleries` derivation. Excludes galleries matching the term (case-insensitive substring on title, title_jpn, category, uploader, tags). Zero effect on loading, pagination, or thumbnail fetching. Cleared when entering search mode. Persisted in store across nav switches within session.

### homeFilter
- **Shape:** `Writable<HomeFilterState>`
- **Type:** `{ tagsInclude: TagFilter[], tagsExclude: TagFilter[], categories: string[], ratingMin: number | null, pagesMin: number | null, pagesMax: number | null, language: string, uploader: string }`
- **Default:** all empty / null (via `emptyHomeFilter()`)
- **Used by:** `GalleryGrid.svelte`, `FilterPanel.svelte`
- **Notes:** Criteria-based hide filter for the home gallery grid. Applied after `quickFilter` in the `filteredGalleries` derivation. Pure view-layer: no IPC, no DB queries. `isHomeFilterActive(f)` returns true if any field is set. Applied only in home mode (not search mode). Persisted across nav switches within session. `FilterPanel` reads initial state from this store on mount and writes back on Apply/Clear.

### sortScope
- **Shape:** `Writable<SortScope>`
- **Type:** `{ mode: 'count' | 'days', count: number, days: number, field: SortField, dir: 'asc' | 'desc' }`
- **Default:** `{ mode: 'count', count: 0, days: 30, field: 'posted', dir: 'desc' }`
- **Used by:** `FilterPanel.svelte`, `GalleryGrid.svelte`
- **Notes:** Written by FilterPanel on Sort click. Count=0 means use current `$galleries.length`. GalleryGrid reads this to drive fetch loop and sort.

### sortFetchProgress
- **Shape:** `Writable<SortFetchProgress>`
- **Type:** `{ fetching: bool, loaded: number, target: number, estimatedSeconds: number, cancelled: bool }`
- **Default:** all zero/false
- **Used by:** `GalleryGrid.svelte`
- **Notes:** While `fetching` is true, GalleryGrid shows the progress overlay. Updated after each batch during the pre-sort fetch phase. Reset to default when fetch completes or is cancelled.

### sortActive
- **Shape:** `Writable<boolean>`
- **Default:** `false`
- **Used by:** `GalleryGrid.svelte`
- **Notes:** When true, VirtualGrid/VirtualList renders `sortedGalleries` instead of `filteredGalleries`. `onScrollNearEnd` is a no-op while true (infinite scroll paused). Sort banner shown above grid.

### sortedGalleries
- **Shape:** `Writable<Gallery[]>`
- **Default:** `[]`
- **Used by:** `GalleryGrid.svelte`
- **Notes:** Final sorted snapshot rendered in sorted view. Client-side `homeFilter`+`quickFilter` applied first, then sorted by `sortScope.field`/`dir`. Set atomically after fetch phase. Never mutated incrementally.

## Reader stores (stores/reader.ts)

### readerGallery
- **Shape:** `Writable<GalleryPages | null>`
- **Used by:** `GalleryDetail.svelte`, `GalleryReader.svelte`, `+page.svelte`

### readerPage / readerSessionId
- Reader navigation state.

### readerMode / readerDirection / readerFit
- **Shape:** `Writable<"page"|"scroll">`, `Writable<"ltr"|"rtl">`, `Writable<"screen"|"width">`
- **Notes:** Reader preferences, persisted to localStorage (`yx-reader-mode`, `yx-reader-dir`, `yx-reader-fit`).

## Gallery session (stores/gallerySession.svelte.ts)

### GallerySession / openGallerySession / currentGallerySession / releaseGallerySession
- **Used by:** `GalleryDetail.svelte`, `GalleryReader.svelte`
- **State:** `totalPages`, `showkey`, `ready`, `error` (`$state`); `entries`, `thumbs`, `images` (`SvelteMap<pageIndex, …>`); `loadingImages`, `failedImages` (`SvelteSet`).
- **Methods:** `start`, `retry`, `ensureBatch(dp)` (deduplicated, 4s cooldown after a failure), `ensureEntry(idx)`, `requestThumb(idx)` / `dropThumb(idx)` (newest request first, 6 at a time, at most 80 pending), `loadImage(idx)`, `retryImage(idx)`, `focus(idx)` (calls `set_reader_focus` and preloads +3/−1), `beginReading` / `endReading`, `pause` / `resume` (`set_active_detail_gallery`), `dispose`.
- **Notes:** One session per open gallery, shared by the detail page and the reader. `openGallerySession` returns the existing session when the gid matches, so moving between detail and reader never refetches. Local galleries load all page paths from `get_local_gallery_pages` and never touch the network. Replaces the removed `pageThumbs` service and the `detailPageThumbs` / `detailBatchState` stores.

## Search requests (stores/search.ts)

### searchRunPending / requestSearch(query, includeTags)
- **Used by:** `GalleryCard.svelte` (tag click), `GalleryDetail.svelte` (tag click, Search similar), `SearchPage.svelte` (runs it)
- **Notes:** `requestSearch` sets `searchQuery`, replaces `searchIncludeTags`, clears `searchExcludeTags` and `searchResults`, and sets `searchRunPending`. SearchPage runs the search as soon as it sees the flag (on mount or while open) and clears it.

## Feedback stores

### toasts / toast() / dismissToast() (stores/toast.ts)
- **Notes:** `toast(message, { kind?, duration?, action? })`. At most 4 visible; the same message is not stacked twice; `duration: 0` keeps it until dismissed. Rendered by `Toaster.svelte`.

### confirmDialog() (stores/dialog.ts)
- **Notes:** `confirmDialog({ title, message, confirmLabel?, danger? }): Promise<boolean>`. Rendered by `ConfirmDialog.svelte`.

## Thumbnail requests (utils/thumbRequests.ts)

### createThumbRequester({ hasThumb, onRetryWindow?, debounceMs?, retryAfterMs? })
- **Used by:** `GalleryGrid.svelte`, `SearchPage.svelte`, `FavoritesPage.svelte`, `HistoryPage.svelte`
- **Notes:** Collects visible gids without a cover and sends them in one debounced `download_thumbnails_for_gids` call. A gid that still has no thumbnail after `retryAfterMs` (20s) becomes requestable again. Methods: `want`, `requestRange`, `reset`, `dispose`, `isRequested`.

## Navigation stores (stores/navigation.ts)

### currentPage
- **Shape:** `Writable<NavPage>`
- **Type:** `"home" | "search" | "popular" | "favorites" | "watched" | "history" | "downloads" | "settings"`
- **Used by:** `Sidebar.svelte`, `+page.svelte`

### sidebarCollapsed
- **Shape:** `Writable<boolean>`
- **Used by:** `Sidebar.svelte`

### navigateTo(page)
- **Shape:** `(page: NavPage) => void`
- **Used by:** `Sidebar.svelte`, `BottomTabBar.svelte`, `MobileTopBar.svelte`
- **Notes:** Use for nav controls instead of writing `currentPage` directly. Closes the online detail panel first (a full-page detail hides page content, so a plain store write looked like a dead click). Pushes the page being left onto a page history (max 30).

### navigateBack()
- **Shape:** `() => boolean`
- **Used by:** `+page.svelte` (Back)
- **Notes:** Returns to the previous page from the history `navigateTo` keeps; returns false when there is none. Closes the online detail panel like `navigateTo`.

### Back gesture (`+page.svelte`)
- Mouse back button, Alt+← (Cmd+[ on macOS): if a layer is open (reader, online or local gallery page, or any `aria-modal="true"` dialog) it dispatches a synthetic Escape on `window`, so each layer closes exactly as Esc closes it; otherwise it calls `navigateBack()`. Ignored while typing in a field.
- Ctrl+, (Cmd+, on macOS) opens Settings (not while the reader is open).

## Detail stores (stores/detail.ts)

### detailGallery
- **Shape:** `Writable<Gallery | null>`
- **Used by:** `GalleryGrid.svelte`, `GalleryDetail.svelte`, `+page.svelte`
- **Notes:** Non-null when detail panel is open.

### detailOpenedAsLocal
- **Shape:** `Writable<boolean>`
- **Default:** `false`
- **Used by:** `LocalPage.svelte` (writer: sets true), `GalleryGrid.svelte`, `SearchPage.svelte`, `FavoritesPage.svelte` (writers: set false), `GalleryDetail.svelte` (reader)
- **Notes:** Set by the opener immediately before setting `detailGallery`. `true` means the gallery was opened from the local library — `GalleryDetail` goes fully offline (local pages from DB, no network calls, delete/edit/sync buttons). `false` means opened from home/search/favorites — normal remote path (fetch metadata + page thumbnails from ExHentai). Must be set before `detailGallery` so `GalleryDetail`'s `$effect` reads the correct value via `get()`.

## UI stores (stores/ui.ts)

### deviceClass
- **Shape:** `Readable<DeviceClass>`
- **Type:** `"phone" | "tablet" | "desktop"`
- **Default:** derived from `window.innerWidth` at init time
- **Used by:** `+page.svelte`, `Sidebar.svelte`, `GalleryDetail.svelte`, `GalleryGrid.svelte`
- **Notes:** Updated on every `window.resize` event. `phone < 600`, `tablet 600–1023`, `desktop ≥ 1024`. Read-only (no setter). Components use this to switch layout mode. SSR-safe (defaults to `"desktop"` if `window` is undefined).

### sidebarDrawerOpen
- **Shape:** `Writable<boolean>`
- **Default:** `false`
- **Used by:** `Sidebar.svelte` (reader), `BottomTabBar.svelte` (writer: opens on hamburger tap), `Sidebar.svelte` (writer: closes on navigate or close-button)
- **Notes:** Controls phone sidebar drawer visibility. Only meaningful when `deviceClass === "phone"`. Has no effect in tablet/desktop layout.

### viewMode
- **Shape:** `Writable<"cards" | "list">`
- **Used by:** `GalleryGrid.svelte`, `SettingsPage.svelte`

### cardSize
- **Shape:** `Writable<number>`
- **Default:** 165
- **Used by:** `GalleryGrid.svelte`, `SettingsPage.svelte`

### detailExpanded
- **Shape:** `Writable<boolean>`
- **Default:** false
- **Used by:** `GalleryDetail.svelte`, `+page.svelte`
- **Notes:** Controls whether detail panel is in collapsed (side panel) or expanded (full-page) mode. When true, `+page.svelte` hides page content and passes `fullPage=true` to `GalleryDetail`. **Sticky:** never reset when a gallery opens or closes — once expanded, all subsequently opened galleries open in full-page mode. Only reset to false by the collapse button (`toggleExpanded`). The back button / Escape in full-page mode (`handleCollapse`) sets `detailGallery=null` but does NOT touch `detailExpanded` — so reopening the detail opens it full-page again.

### detailPreviewSize
- **Shape:** `Writable<number>`
- **Default:** 120
- **Range:** 80–200
- **Used by:** `GalleryDetail.svelte`, `SettingsPage.svelte`
- **Notes:** Preview thumbnail size in px. Persisted to config via `set_detail_preview_size` IPC.

### libraryRefreshTick
- **Shape:** `Writable<number>`
- **Default:** 0
- **Used by:** `GalleryDetail.svelte` (writer), `LocalPage.svelte` (reader)
- **Notes:** Incremented whenever the local library needs a full reload. `GalleryDetail` increments it after `delete_local_gallery` succeeds so `LocalPage` reacts instantly without polling.

### theme
- **Shape:** `Writable<Theme>`
- **Type:** `"light" | "dark"`
- **Default:** `"light"`
- **Used by:** `+page.svelte`, `Sidebar.svelte`, `SettingsPage.svelte`
- **Notes:** Color theme. Loaded from config on mount. Synced to `data-theme` attribute on `<html>` via `$effect`. Persisted via `set_theme` IPC. Also mirrored to `localStorage["yx-theme"]`: the store initialises from it and `app.html` applies it before first paint (no light→dark flash). Config value still wins once loaded.

## Search stores (stores/search.ts)

### searchResults
- **Shape:** `Writable<Gallery[]>`
- **Default:** `[]`
- **Used by:** `SearchPage.svelte`
- **Notes:** Galleries from ExHentai server-side search. Completely independent from `galleries` store (home page).

### searchQuery
- **Shape:** `Writable<string>`
- **Default:** `""`
- **Used by:** `SearchPage.svelte`, `Sidebar.svelte`, `GalleryCard.svelte`, `GalleryListItem.svelte`
- **Notes:** **Free text only.** Never contains tag syntax (namespace:tag). Set by sidebar search input or tag click. SearchPage reads on mount to populate the text input. The full combined f_search string (free text + tag chips) is built at search execution time and never stored back here. `searchIncludeTags` and `searchExcludeTags` are always separate.

### searchNextUrl
- **Shape:** `Writable<string | null>`
- **Default:** `null`
- **Used by:** `SearchPage.svelte`
- **Notes:** Full URL from #unext href for cursor-based pagination. Null on first search or when no more pages. Passed back to `search_exhentai` IPC for subsequent page fetches.

### searchHasMore / searchLoading
- Search pagination state. `searchHasMore` derived from presence of #unext in last result.

### searchCategoryMask
- **Shape:** `Writable<number>`
- **Default:** `0` (show all)
- **Notes:** ExHentai f_cats bitmask. Each bit excludes a category.

### searchAdvancedOptions
- **Shape:** `Writable<AdvancedSearchOptions>`
- **Default:** `{ search_name: true, search_tags: true, search_description: false, show_expunged: false, search_torrent_filenames: false, only_with_torrents: false, search_low_power_tags: false, search_downvoted_tags: false, minimum_rating: null, min_pages: null, max_pages: null }`

### searchIncludeTags
- **Shape:** `Writable<TagSuggestion[]>` where `TagSuggestion = { namespace: string, name: string }`
- **Default:** `[]`
- **Notes:** Tags to include in search. Appended to f_search as `namespace:"name"` (space-joined). Set by tag chip UI and by GalleryCard tag clicks.

### searchExcludeTags
- **Shape:** `Writable<TagSuggestion[]>`
- **Default:** `[]`
- **Notes:** Tags to exclude from search. Appended to f_search as `-namespace:"name"` (space-joined).

### searchHideFilter
- **Shape:** `Writable<string>`
- **Default:** `""`
- **Notes:** Client-side hide filter for search results. Same pattern as quickFilter for home page.

### searchSortScope
- **Shape:** `Writable<SearchSortScope>`
- **Type:** `{ count: number, field: SearchSortField, dir: 'asc' | 'desc' }`
- **Default:** `{ count: 100, field: 'posted', dir: 'desc' }`
- **Used by:** `SearchPage.svelte`
- **Notes:** Committed to store on Sort click. Count defaults to 100. No date-range mode.

### searchSortFetchProgress
- **Shape:** `Writable<SearchSortFetchProgress>`
- **Type:** `{ fetching: bool, loaded: number, target: number, estimatedSeconds: number }`
- **Default:** all zero/false
- **Used by:** `SearchPage.svelte`

### searchSortActive
- **Shape:** `Writable<boolean>`
- **Default:** `false`
- **Used by:** `SearchPage.svelte`
- **Notes:** When true, VirtualGrid/VirtualList renders `searchSortedGalleries`. Infinite scroll paused. Sort bar hidden; sort banner shown. Auto-cleared on new search.

### searchSortedGalleries
- **Shape:** `Writable<Gallery[]>`
- **Default:** `[]`
- **Used by:** `SearchPage.svelte`
- **Notes:** Written exclusively by `$effect` watching `searchSortActive` + local `sortedUnfiltered` + `debouncedHideFilter`. Never written directly by sort handler.
