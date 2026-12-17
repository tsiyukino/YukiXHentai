<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "$lib/i18n";
  import { getAuthStatus } from "$lib/api/auth";
  import { getTheme } from "$lib/api/reader";
  import { isLoggedIn } from "$lib/stores/auth";
  import { get } from "svelte/store";
  import { currentPage, navigateTo, navigateBack } from "$lib/stores/navigation";
  import { localDetailGallery } from "$lib/stores/localLibrary";
  import { readerGallery } from "$lib/stores/reader";
  import { theme, detailExpanded, deviceClass } from "$lib/stores/ui";
  import type { Theme } from "$lib/stores/ui";
  import { detailGallery } from "$lib/stores/detail";
  import LoginForm from "$lib/components/LoginForm.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import WindowControls from "$lib/components/WindowControls.svelte";
  import BottomTabBar from "$lib/components/BottomTabBar.svelte";
  import MobileTopBar from "$lib/components/MobileTopBar.svelte";
  import GalleryGrid from "$lib/components/GalleryGrid.svelte";
  import GalleryReader from "$lib/components/GalleryReader.svelte";
  import GalleryDetail from "$lib/components/GalleryDetail.svelte";
  import SettingsPage from "$lib/components/SettingsPage.svelte";
  import HistoryPage from "$lib/components/HistoryPage.svelte";
  import FavoritesPage from "$lib/components/FavoritesPage.svelte";
  import PlaceholderPage from "$lib/components/PlaceholderPage.svelte";
  import SearchPage from "$lib/components/SearchPage.svelte";
  import LocalPage from "$lib/components/LocalPage.svelte";
  import LocalGalleryDetail from "$lib/components/LocalGalleryDetail.svelte";
  import LocalGalleryReader from "$lib/components/LocalGalleryReader.svelte";
  import Toaster from "$lib/components/Toaster.svelte";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";

  let ready = $state(false);

  // ── Back: mouse back button, Alt+← (Cmd+[ on macOS) ──────────────────────
  // Closes the top-most layer (dialog, reader, gallery page) the same way Esc
  // does; with nothing open it returns to the previous page.
  function goBack() {
    const layerOpen =
      get(readerGallery) !== null ||
      get(detailGallery) !== null ||
      get(localDetailGallery) !== null ||
      document.querySelector('[aria-modal="true"]') !== null;
    if (layerOpen) {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    } else {
      navigateBack();
    }
  }

  function isTyping(e: Event): boolean {
    const el = e.target as HTMLElement | null;
    return !!el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName ?? ""));
  }

  function onGlobalKeydown(e: KeyboardEvent) {
    if (!e.isTrusted) return; // our own synthetic Escape
    if ((e.altKey && e.key === "ArrowLeft") || (e.metaKey && e.key === "[")) {
      if (isTyping(e)) return;
      e.preventDefault();
      goBack();
    } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
      e.preventDefault();
      if (get(readerGallery) === null) navigateTo("settings");
    }
  }

  function onMouseUp(e: MouseEvent) {
    if (e.button === 3) {
      e.preventDefault();
      goBack();
    }
  }

  onMount(async () => {
    try {
      const savedTheme = await getTheme();
      if (savedTheme === "dark" || savedTheme === "light") {
        $theme = savedTheme as Theme;
      }
    } catch {}
    document.documentElement.setAttribute("data-theme", $theme);
    try {
      $isLoggedIn = await getAuthStatus();
    } catch {
      $isLoggedIn = false;
    }
    ready = true;
  });

  // Keep data-theme attribute in sync with store, and remember it locally so
  // app.html can apply it before first paint (no light→dark flash on startup).
  $effect(() => {
    document.documentElement.setAttribute("data-theme", $theme);
    // app.html sets an inline pre-paint background; hand control back to the CSS vars.
    document.documentElement.style.backgroundColor = "";
    try { localStorage.setItem("yx-theme", $theme); } catch {}
  });
</script>

<svelte:window onkeydown={onGlobalKeydown} onmouseup={onMouseUp} />

<div class="app" class:phone={$deviceClass === "phone"} class:tablet={$deviceClass === "tablet"}>
  <!-- Desktop/Tablet: custom titlebar with window controls -->
  {#if $deviceClass !== "phone"}
    <!-- data-tauri-drag-region: the window is undecorated, so this bar is the only
         way to move it (and double-click to maximize). -webkit-app-region is an
         Electron-only property and does nothing in Tauri. -->
    <div class="titlebar" data-tauri-drag-region>
      <WindowControls />
    </div>
  {/if}

  {#if !ready}
    <div class="loading-screen">
      <div class="spinner"></div>
      <p>{$t("common.loading")}</p>
    </div>
  {:else if !$isLoggedIn}
    <LoginForm />
  {:else}
    <!-- One app tree for every device class. Phone only adds the top bar and
         bottom tab bar around the same <main>, so crossing the phone breakpoint
         (rotating a tablet, resizing the window) no longer unmounts the open
         page and loses its scroll position and state. -->
    <div class="app-body" class:phone-body={$deviceClass === "phone"}>
      {#if $deviceClass === "phone"}
        <MobileTopBar />
      {/if}
      <!-- On phone the sidebar renders as an off-screen overlay drawer. -->
      <Sidebar />
      <main>
        <div class="page-content" class:hidden={$detailExpanded && !!$detailGallery}>
          {#if $currentPage === "home"}
            <GalleryGrid />
          {:else if $currentPage === "search"}
            <SearchPage />
          {:else if $currentPage === "popular"}
            <PlaceholderPage titleKey="popular_page.title" messageKey="popular_page.coming_soon" icon="popular" />
          {:else if $currentPage === "favorites"}
            <FavoritesPage />
          {:else if $currentPage === "watched"}
            <PlaceholderPage titleKey="watched_page.title" messageKey="watched_page.coming_soon" icon="watched" />
          {:else if $currentPage === "history"}
            <HistoryPage />
          {:else if $currentPage === "downloads"}
            <LocalPage />
          {:else if $currentPage === "settings"}
            <SettingsPage />
          {/if}
        </div>
        <GalleryDetail fullPage={$detailExpanded && !!$detailGallery} />
      </main>
      {#if $deviceClass === "phone"}
        <BottomTabBar />
      {/if}
    </div>
  {/if}
</div>

<!-- Reader overlay (rendered on top when active) -->
<GalleryReader />

<!-- Local library detail and reader overlays (fully offline, independent of online flow) -->
<LocalGalleryDetail />
<LocalGalleryReader />

<ConfirmDialog />
<Toaster />

<style>
  /* Design direction: the covers carry the colour. Chrome is quiet, neutral
     graphite / paper; one accent (a rose red, the genre's own colour) is
     used only for primary actions, selection and progress. No gradients or
     glows in the chrome. */
  :root,
  :root[data-theme="light"] {
    --bg-primary: #ffffff;
    --bg-secondary: #f4f4f3;
    --bg-tertiary: #ececea;
    --bg-elevated: #e4e4e1;
    --bg-hover: #eeeeec;
    --bg-active: #e6e6e3;
    --text-primary: #1b1b1a;
    --text-secondary: #5c5c58;
    --text-muted: #8a8a85;
    --accent: #d23f68;
    --accent-hover: #bb3359;
    --accent-subtle: rgba(210, 63, 104, 0.1);
    --accent-strong-text: #b8325a;
    --border: #e7e7e4;
    --border-strong: #dadad6;
    --green: #2f9e5b;
    --red: #d9363e;
    --yellow: #e0a116;
    --star: #e0a116;
    --card-bg: #ffffff;
    --card-border: #e7e7e4;
    --card-border-hover: #cfcfca;
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.06);
    --shadow-md: 0 4px 12px rgba(0, 0, 0, 0.08);
    --shadow-lg: 0 16px 40px rgba(0, 0, 0, 0.14);
    --shadow-card-hover: 0 8px 22px rgba(0, 0, 0, 0.14);
    --radius-sm: 6px;
    --radius-md: 8px;
    --radius-lg: 10px;
    --scrollbar-thumb: #d3d3cf;
    --scrollbar-thumb-hover: #a9a9a4;
    --overlay-bg: rgba(0, 0, 0, 0.32);
    --glass-bg: rgba(255, 255, 255, 0.86);
    --danger-border: #f1c4c6;
    --danger-bg: #fdf1f1;
    --success-bg: #eef8f2;
    --ease-out: cubic-bezier(0.22, 1, 0.36, 1);
  }

  :root[data-theme="dark"] {
    --bg-primary: #18181a;
    --bg-secondary: #121213;
    --bg-tertiary: #212124;
    --bg-elevated: #29292c;
    --bg-hover: #222225;
    --bg-active: #2a2a2e;
    --text-primary: #e8e6e3;
    --text-secondary: #a5a29d;
    --text-muted: #75736f;
    --accent: #e5527a;
    --accent-hover: #d2456c;
    --accent-subtle: rgba(229, 82, 122, 0.14);
    --accent-strong-text: #f07a9a;
    --border: #232326;
    --border-strong: #303034;
    --green: #3fb771;
    --red: #ec5a5f;
    --yellow: #e8ad2c;
    --star: #e8ad2c;
    --card-bg: #1c1c1e;
    --card-border: #262629;
    --card-border-hover: #3a3a3f;
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.35);
    --shadow-md: 0 6px 16px rgba(0, 0, 0, 0.4);
    --shadow-lg: 0 20px 50px rgba(0, 0, 0, 0.55);
    --shadow-card-hover: 0 10px 26px rgba(0, 0, 0, 0.5);
    --scrollbar-thumb: #343438;
    --scrollbar-thumb-hover: #4a4a4f;
    --overlay-bg: rgba(0, 0, 0, 0.6);
    --glass-bg: rgba(24, 24, 26, 0.86);
    --danger-border: rgba(236, 90, 95, 0.35);
    --danger-bg: rgba(236, 90, 95, 0.1);
    --success-bg: rgba(63, 183, 113, 0.1);
    --ease-out: cubic-bezier(0.22, 1, 0.36, 1);
  }

  :global(body) {
    margin: 0;
    font-family: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', 'Hiragino Sans', 'Yu Gothic UI', 'Microsoft YaHei UI', sans-serif;
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-primary);
    background-color: var(--bg-secondary);
    -webkit-font-smoothing: antialiased;
    -moz-osx-font-smoothing: grayscale;
  }

  :global(*) {
    box-sizing: border-box;
  }

  :global(html) {
    background-color: var(--bg-secondary);
    -webkit-tap-highlight-color: transparent;
  }

  /* App-like controls: no 300ms double-tap delay, no accidental text selection
     when clicking quickly, no ghost-dragging of icons. */
  :global(button),
  :global([role="button"]),
  :global(a) {
    touch-action: manipulation;
    -webkit-user-select: none;
    user-select: none;
  }

  :global(img),
  :global(svg) {
    -webkit-user-drag: none;
  }

  /* utils/fadeIn: images fade in once decoded instead of popping in. */
  :global(img.fade-in) {
    opacity: 0;
    transition: opacity 0.22s ease;
  }
  :global(img.fade-in.loaded) {
    opacity: 1;
  }

  /* Keyboard focus is visible everywhere; mouse clicks don't leave rings. */
  :global(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(:focus:not(:focus-visible)) {
    outline: none;
  }

  @media (prefers-reduced-motion: reduce) {
    :global(*),
    :global(*::before),
    :global(*::after) {
      animation-duration: 0.01ms !important;
      animation-iteration-count: 1 !important;
      transition-duration: 0.01ms !important;
      scroll-behavior: auto !important;
    }
  }

  :global(::-webkit-scrollbar) {
    width: 6px;
  }

  :global(::-webkit-scrollbar-track) {
    background: transparent;
  }

  :global(::-webkit-scrollbar-thumb) {
    background: var(--scrollbar-thumb);
    border-radius: 3px;
  }

  :global(::-webkit-scrollbar-thumb:hover) {
    background: var(--scrollbar-thumb-hover);
  }

  /* Phone: enforce minimum touch targets on all interactive elements */
  @media (max-width: 599px) {
    :global(button:not(.thumb-item):not(.preset-btn):not(.scope-tab):not(.tag-pill):not(.cat-chip):not(.input-clear):not(.quick-filter-clear):not(.history-clear):not(.advanced-toggle):not(.tag-chip):not(.segmented-btn)) {
      min-height: 44px;
    }
    :global(input[type="text"], input[type="number"], input[type="password"]) {
      min-height: 44px;
      font-size: 16px; /* prevents iOS zoom on focus */
    }
    :global(select) {
      min-height: 44px;
      font-size: 16px;
    }
  }

  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    /* No min-width — must work on narrow phone screens */
    min-height: 400px;
    overflow: hidden;
  }

  /* Desktop/tablet keep a sensible minimum */
  .app:not(.phone) {
    min-width: 400px;
  }

  .titlebar {
    height: 32px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    background: var(--bg-primary);
    border-bottom: 1px solid var(--border);
    z-index: 100;
  }

  /* Overlays (detail panel) start below the custom titlebar so the window
     controls stay usable while a panel is open. */
  .app:not(.phone) {
    --titlebar-h: 32px;
  }

  .app-body {
    display: flex;
    flex: 1;
    overflow: hidden;
  }

  main {
    flex: 1;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--bg-secondary);
  }

  /* Phone: top bar, main and bottom tab bar stack vertically. */
  .app-body.phone-body {
    flex-direction: column;
  }

  .page-content {
    flex: 1;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .page-content.hidden {
    display: none;
  }

  .loading-screen {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    flex: 1;
    gap: 1.5rem;
    color: var(--text-muted);
  }

  .spinner {
    width: 24px;
    height: 24px;
    border: 2.5px solid var(--border-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .loading-screen p {
    margin: 0;
    font-size: 0.82rem;
  }
</style>
