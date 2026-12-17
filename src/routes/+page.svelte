<script lang="ts">
  import "@fontsource-variable/inter";
  import { onMount } from "svelte";
  import { t } from "$lib/i18n";
  import { getAuthStatus } from "$lib/api/auth";
  import { getTheme } from "$lib/api/reader";
  import { isLoggedIn } from "$lib/stores/auth";
  import { currentPage } from "$lib/stores/navigation";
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
  :root,
  :root[data-theme="light"] {
    /* ── Light palette ───────────────────────────────────── */
    --bg-primary: #ffffff;
    --bg-secondary: #f6f6f9;
    --bg-tertiary: #efeff4;
    --bg-elevated: #e9e9f0;
    --bg-hover: #f0f0f5;
    --text-primary: #17171f;
    --text-secondary: #5b5d6b;
    --text-muted: #868996;
    --accent: #7c3aed;
    --accent-hover: #6d28d9;
    --accent-subtle: rgba(124, 58, 237, 0.09);
    --accent-strong-text: #6d28d9;
    --border: #ececf2;
    --border-strong: #dfdfe7;
    --green: #16a34a;
    --red: #e5484d;
    --yellow: #f59e0b;
    --card-bg: #ffffff;
    --card-border: #e9e9f0;
    --card-border-hover: #cfcfdb;
    --shadow-sm: 0 1px 2px rgba(20, 20, 40, 0.05);
    --shadow-md: 0 4px 14px rgba(20, 20, 40, 0.08);
    --shadow-lg: 0 18px 48px rgba(20, 20, 40, 0.16);
    --shadow-card-hover: 0 10px 28px rgba(20, 20, 40, 0.12);
    --radius-sm: 8px;
    --radius-md: 10px;
    --radius-lg: 14px;
    --scrollbar-thumb: #d4d4de;
    --scrollbar-thumb-hover: #a8a8b8;
    --overlay-bg: rgba(15, 15, 30, 0.28);
    --glass-bg: rgba(255, 255, 255, 0.78);
    --danger-border: #fecaca;
    --danger-bg: #fef2f2;
    --success-bg: #f0fdf4;
    --ease-out: cubic-bezier(0.22, 1, 0.36, 1);
  }

  :root[data-theme="dark"] {
    /* ── Dark palette: cool neutrals with a hint of violet ── */
    --bg-primary: #111116;
    --bg-secondary: #0b0b0f;
    --bg-tertiary: #1a1a22;
    --bg-elevated: #22222c;
    --bg-hover: #1f1f28;
    --text-primary: #ececf1;
    --text-secondary: #a3a3b0;
    --text-muted: #73737f;
    --accent: #8b5cf6;
    --accent-hover: #7c3aed;
    --accent-subtle: rgba(139, 92, 246, 0.14);
    --accent-strong-text: #a78bfa;
    --border: #1d1d25;
    --border-strong: #2b2b36;
    --green: #22c55e;
    --red: #f0565b;
    --yellow: #f5a524;
    --card-bg: #15151b;
    --card-border: #22222b;
    --card-border-hover: #3a3a48;
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
    --shadow-md: 0 6px 18px rgba(0, 0, 0, 0.35);
    --shadow-lg: 0 22px 60px rgba(0, 0, 0, 0.55);
    --shadow-card-hover: 0 12px 32px rgba(0, 0, 0, 0.45);
    --scrollbar-thumb: #2f2f3a;
    --scrollbar-thumb-hover: #474756;
    --overlay-bg: rgba(4, 4, 8, 0.62);
    --glass-bg: rgba(17, 17, 22, 0.78);
    --danger-border: rgba(240, 86, 91, 0.32);
    --danger-bg: rgba(240, 86, 91, 0.1);
    --success-bg: rgba(34, 197, 94, 0.1);
    --ease-out: cubic-bezier(0.22, 1, 0.36, 1);
  }

  :global(body) {
    margin: 0;
    font-family: 'Inter Variable', 'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-primary);
    background-color: var(--bg-secondary);
    font-feature-settings: "cv11", "ss01";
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
