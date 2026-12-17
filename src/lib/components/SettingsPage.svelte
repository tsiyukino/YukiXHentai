<script lang="ts">
  import { onMount } from "svelte";
  import Slider from "./Slider.svelte";
  import { t, locale, localeOptions } from "$lib/i18n";
  import type { Locale } from "$lib/i18n";
  import { isLoggedIn, authLoading, authMessage } from "$lib/stores/auth";
  import { viewMode, cardSize, detailPreviewSize, theme, deviceClass } from "$lib/stores/ui";
  import type { Theme, DeviceClass } from "$lib/stores/ui";
  import { onDestroy } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { login, openLoginWindow, logout } from "$lib/api/auth";
  import { getDetailPreviewSize, setDetailPreviewSize, getCacheDir, setCacheDir, clearImageCache, setTheme, relaunchApp } from "$lib/api/reader";
  import { toast } from "$lib/stores/toast";
  import { confirmDialog } from "$lib/stores/dialog";
  import { getReadCacheStats, setReadCacheMaxMb, clearReadCache, getLibraryDir, setLibraryDir, getHistoryRetentionDays, setHistoryRetentionDays, getStorageLimits, setThumbCacheMaxMb, setGalleryRetentionDays, type ReadCacheStats } from "$lib/api/library";
  import { open as openFolderDialog } from "@tauri-apps/plugin-dialog";

  // Account — webview login (default) + manual cookie toggle
  let settingsUseWebview = $state(true);
  let ipbMemberId = $state("");
  let ipbPassHash = $state("");
  let igneous = $state("");

  // Theme — wired to store + IPC
  function handleThemeChange(newTheme: Theme) {
    $theme = newTheme;
    setTheme(newTheme).catch(() => {});
  }

  // History retention
  let historyRetentionDays = $state(7);

  // Network placeholders
  let proxyType = $state<"none" | "http" | "socks5">("none");
  let proxyHost = $state("");
  let proxyPort = $state("");

  // Download settings
  let downloadDir = $state("");
  let downloadDirLoading = $state(false);

  let activeSection = $state("account");

  // Cache management state
  let cacheDir = $state("");
  let cacheDirLoading = $state(false);
  let clearingCache = $state(false);

  // Read cache state
  let readCacheStats = $state<ReadCacheStats | null>(null);
  let readCacheMaxMb = $state(512);
  let clearingReadCache = $state(false);

  onMount(async () => {
    try {
      cacheDir = await getCacheDir();
    } catch {}
    try {
      readCacheStats = await getReadCacheStats();
      readCacheMaxMb = Math.round((readCacheStats.max_bytes || 512 * 1024 * 1024) / 1024 / 1024);
    } catch {}
    try {
      downloadDir = await getLibraryDir();
    } catch {}
    try {
      historyRetentionDays = await getHistoryRetentionDays();
    } catch {}
    try {
      const limits = await getStorageLimits();
      thumbCacheMaxMb = limits.thumb_cache_max_mb;
      galleryRetentionDays = limits.gallery_retention_days;
    } catch {}
  });

  let thumbCacheMaxMb = $state(1024);
  let galleryRetentionDays = $state(30);
  let showSignIn = $state(false);

  /** Sliders fire on every step: save once the value settles. */
  const saveTimers = new Map<string, ReturnType<typeof setTimeout>>();
  function saveLater(key: string, run: () => Promise<unknown>) {
    const prev = saveTimers.get(key);
    if (prev) clearTimeout(prev);
    saveTimers.set(key, setTimeout(() => {
      saveTimers.delete(key);
      run().catch((err) => toast(String(err), { kind: "error" }));
    }, 400));
  }

  function formatBytes(bytes: number): string {
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
    if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    return `${Math.max(0, Math.round(bytes / 1024))} KB`;
  }

  function formatMb(mb: number): string {
    return mb >= 1024 ? `${(mb / 1024).toFixed(mb % 1024 === 0 ? 0 : 1)} GB` : `${mb} MB`;
  }

  async function pickFolder(current: string): Promise<string | null> {
    try {
      const picked = await openFolderDialog({ directory: true, multiple: false, defaultPath: current || undefined });
      return typeof picked === "string" ? picked : null;
    } catch (err) {
      toast(String(err), { kind: "error" });
      return null;
    }
  }

  async function browseCacheDir() {
    const dir = await pickFolder(cacheDir);
    if (!dir) return;
    cacheDir = dir;
    await handleSaveCacheDir();
  }

  async function saveLibraryDir(dir: string) {
    downloadDirLoading = true;
    try {
      await setLibraryDir(dir);
      downloadDir = await getLibraryDir();
      promptRestart();
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      downloadDirLoading = false;
    }
  }

  async function browseLibraryDir() {
    const dir = await pickFolder(downloadDir);
    if (dir) await saveLibraryDir(dir);
  }

  async function handleClearReadCache() {
    if (!(await confirmDialog({ title: $t("settings.clear_read_cache"), message: $t("settings.clear_read_cache_confirm"), confirmLabel: $t("settings.clear_read_cache"), danger: true }))) return;
    clearingReadCache = true;
    try {
      const freed = await clearReadCache();
      toast($t("settings.read_cache_cleared", { size: formatBytes(freed) }), { kind: "success" });
      readCacheStats = await getReadCacheStats();
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      clearingReadCache = false;
    }
  }

  // Icon paths are 24x24 strokes.
  const sections = [
    { id: "account", key: "settings.account", icon: "M20 21a8 8 0 0 0-16 0M12 13a5 5 0 1 0 0-10 5 5 0 0 0 0 10z" },
    { id: "theme", key: "settings.theme", icon: "M12 3a9 9 0 1 0 9 9c0-.8-.7-1.4-1.5-1.4H17a3 3 0 0 1-3-3V5.1C14 3.9 13.1 3 12 3zM7.5 12.5h.01M9.5 8h.01M14.5 15.5h.01" },
    { id: "preference", key: "settings.preference", icon: "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0M14 4v4M8 10v4M16 16v4" },
    { id: "storage", key: "settings.storage", icon: "M4 7c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3zM4 7v10c0 1.7 3.6 3 8 3s8-1.3 8-3V7M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3" },
    { id: "network", key: "settings.network", icon: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.5 2.5 3.8 5.5 3.8 9s-1.3 6.5-3.8 9c-2.5-2.5-3.8-5.5-3.8-9S9.5 5.5 12 3z" },
    { id: "downloads", key: "settings.downloads", icon: "M12 4v11M7 10l5 5 5-5M5 20h14" },
    { id: "about", key: "settings.about", icon: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01" },
  ];

  const historyOptions = [0, 3, 7, 14, 30, 90, 365];
  const galleryRetentionOptions = [7, 14, 30, 60, 90, 180, 365];

  // Listen for cookies from the login WebView.
  let settingsUnlisten: (() => void) | null = null;
  listen<{ ipb_member_id: string; ipb_pass_hash: string; igneous: string }>(
    "webview-login-cookies",
    async (event) => {
      const { ipb_member_id, ipb_pass_hash, igneous } = event.payload;
      $authLoading = true;
      $authMessage = "";
      try {
        const result = await login(ipb_member_id, ipb_pass_hash, igneous);
        $authMessage = result.message;
        if (result.success) $isLoggedIn = true;
      } catch (err) {
        $authMessage = `Error: ${err}`;
      } finally {
        $authLoading = false;
      }
    }
  ).then((fn) => { settingsUnlisten = fn; });

  onDestroy(() => settingsUnlisten?.());

  async function handleOpenWindow() {
    $authMessage = "";
    $authLoading = true;
    try {
      await openLoginWindow();
    } catch (err) {
      $authMessage = `Error: ${err}`;
    } finally {
      $authLoading = false;
    }
  }

  async function handleLogin(e: Event) {
    e.preventDefault();
    if (!ipbMemberId.trim() || !ipbPassHash.trim() || !igneous.trim()) {
      $authMessage = $t("auth.fields_required");
      return;
    }
    $authLoading = true;
    $authMessage = "";
    try {
      const result = await login(ipbMemberId.trim(), ipbPassHash.trim(), igneous.trim());
      $authMessage = result.message;
      if (result.success) {
        $isLoggedIn = true;
        ipbMemberId = "";
        ipbPassHash = "";
        igneous = "";
      }
    } catch (err) {
      $authMessage = `Error: ${err}`;
    } finally {
      $authLoading = false;
    }
  }

  async function handleLogout() {
    $authLoading = true;
    try {
      const result = await logout();
      $authMessage = result.message;
      $isLoggedIn = false;
    } catch (err) {
      $authMessage = `Error: ${err}`;
    } finally {
      $authLoading = false;
    }
  }

  function handleLocaleChange(e: Event) {
    const val = (e.target as HTMLSelectElement).value as Locale;
    $locale = val;
  }

  async function handleClearCache() {
    if (!(await confirmDialog({ title: $t("settings.clear_cache"), message: $t("settings.clear_cache_confirm"), confirmLabel: $t("settings.clear_cache"), danger: true }))) return;
    clearingCache = true;
    try {
      const bytesFreed = await clearImageCache();
      const sizeMb = (bytesFreed / 1024 / 1024).toFixed(1);
      const sizeStr = bytesFreed > 1024 * 1024 ? `${sizeMb} MB` : `${Math.round(bytesFreed / 1024)} KB`;
      toast($t("settings.cache_cleared", { size: sizeStr }), { kind: "success" });
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      clearingCache = false;
    }
  }

  /** Folder settings are read at startup: offer to restart right away. */
  function promptRestart() {
    toast($t("settings.restart_to_apply"), {
      duration: 0,
      action: { label: $t("settings.restart_now"), run: () => { relaunchApp().catch(() => {}); } },
    });
  }

  async function handleResetCacheDir() {
    cacheDirLoading = true;
    try {
      await setCacheDir("");
      cacheDir = await getCacheDir();
      promptRestart();
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      cacheDirLoading = false;
    }
  }

  async function handleSaveCacheDir() {
    cacheDirLoading = true;
    try {
      await setCacheDir(cacheDir);
      promptRestart();
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      cacheDirLoading = false;
    }
  }
</script>

<div class="settings-page" class:compact={$deviceClass === "phone"}>
  <nav class="settings-nav" aria-label={$t("settings.title")}>
    <h2>{$t("settings.title")}</h2>
    <div class="nav-items">
      {#each sections as section}
        <button
          class="settings-nav-item"
          class:active={activeSection === section.id}
          onclick={() => activeSection = section.id}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d={section.icon} /></svg>
          <span>{$t(section.key)}</span>
        </button>
      {/each}
    </div>
  </nav>

  <div class="settings-content">
    <div class="content-inner">
    {#if activeSection === "account"}
      <header class="section-head">
        <h3>{$t("settings.account")}</h3>
        <p>{$t("settings.account_desc")}</p>
      </header>

      <div class="group">
        <div class="account-card">
          <div class="avatar" class:on={$isLoggedIn}>
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M20 21a8 8 0 0 0-16 0M12 13a5 5 0 1 0 0-10 5 5 0 0 0 0 10z" /></svg>
          </div>
          <div class="row-text">
            <span class="row-label">
              {$isLoggedIn ? $t("settings.signed_in") : $t("settings.not_signed_in")}
              {#if $isLoggedIn}<span class="status-pill">{$t("auth.connected")}</span>{/if}
            </span>
            <span class="row-hint">{$isLoggedIn ? $t("settings.signed_in_hint") : $t("auth.credentials_hint")}</span>
          </div>
          {#if $isLoggedIn}
            <button class="btn ghost" onclick={() => showSignIn = !showSignIn}>{$t("settings.sign_in_again")}</button>
            <button class="btn danger" onclick={handleLogout} disabled={$authLoading}>{$t("auth.logout")}</button>
          {/if}
        </div>
      </div>

      {#if !$isLoggedIn || showSignIn}
        <div class="group padded">
          {#if settingsUseWebview}
            <div class="row-text">
              <span class="row-label">{$t("auth.login_browser")}</span>
              <span class="row-hint">{$t("auth.credentials_hint")}</span>
            </div>
            <div class="actions">
              <button class="btn primary" onclick={handleOpenWindow} disabled={$authLoading}>
                {$authLoading ? $t("auth.validating") : $t("auth.login")}
              </button>
              <button class="btn link" onclick={() => { settingsUseWebview = false; $authMessage = ""; }} disabled={$authLoading}>
                {$t("auth.use_manual_cookies")}
              </button>
            </div>
          {:else}
            <div class="row-text">
              <span class="row-label">{$t("auth.manual_cookie")}</span>
              <span class="row-hint">{$t("auth.hint")}</span>
            </div>
            <form class="cookie-form" onsubmit={handleLogin}>
              <label class="field">
                <span>ipb_member_id</span>
                <input type="text" bind:value={ipbMemberId} placeholder="1234567" autocomplete="off" disabled={$authLoading} />
              </label>
              <label class="field">
                <span>ipb_pass_hash</span>
                <input type="password" bind:value={ipbPassHash} autocomplete="off" disabled={$authLoading} />
              </label>
              <label class="field">
                <span>igneous</span>
                <input type="password" bind:value={igneous} autocomplete="off" disabled={$authLoading} />
              </label>
              <div class="actions">
                <button type="submit" class="btn primary" disabled={$authLoading}>
                  {$authLoading ? $t("auth.validating") : $t("auth.login")}
                </button>
                <button type="button" class="btn link" onclick={() => { settingsUseWebview = true; $authMessage = ""; }} disabled={$authLoading}>
                  {$t("auth.use_credentials")}
                </button>
              </div>
            </form>
          {/if}
          {#if $authMessage}
            <p class="message" class:error={!$isLoggedIn} class:success={$isLoggedIn}>{$authMessage}</p>
          {/if}
        </div>
      {/if}

    {:else if activeSection === "theme"}
      <header class="section-head">
        <h3>{$t("settings.theme")}</h3>
        <p>{$t("settings.theme_desc")}</p>
      </header>

      <div class="group">
        <div class="row stack">
          <div class="row-text">
            <span class="row-label">{$t("settings.color_scheme")}</span>
          </div>
          <div class="scheme-picker">
            {#each ["light", "dark"] as const as th}
              <button class="scheme" class:active={$theme === th} onclick={() => handleThemeChange(th)}>
                <span class="scheme-preview {th}">
                  <span class="sp-side"></span>
                  <span class="sp-main"><span></span><span></span><span></span><span></span></span>
                </span>
                <span class="scheme-label">{$t(`settings.${th}`)}</span>
              </button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.view_mode")}</span></div>
          <div class="segmented">
            <button class:active={$viewMode === "cards"} onclick={() => $viewMode = "cards"}>{$t("settings.cards")}</button>
            <button class:active={$viewMode === "list"} onclick={() => $viewMode = "list"}>{$t("settings.list")}</button>
          </div>
        </div>
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.card_size")}</span></div>
          <div class="slider-row">
            <Slider min={120} max={280} bind:value={$cardSize} />
            <span class="slider-value">{$cardSize}px</span>
          </div>
        </div>
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.detail_preview_size")}</span></div>
          <div class="slider-row">
            <Slider min={80} max={200} bind:value={$detailPreviewSize} onChange={(v) => { $detailPreviewSize = v; saveLater("preview", () => setDetailPreviewSize(v)); }} />
            <span class="slider-value">{$detailPreviewSize}px</span>
          </div>
        </div>
      </div>

      <div class="group">
        <div class="row">
          <div class="row-text">
            <span class="row-label">{$t("settings.layout_preset")}</span>
            <span class="row-hint">{$t("settings.layout_preset_hint")}</span>
          </div>
          <div class="segmented">
            <button class:active={$deviceClass === "desktop"} onclick={() => deviceClass.set("desktop")}>{$t("settings.desktop")}</button>
            <button class:active={$deviceClass === "tablet"} onclick={() => deviceClass.set("tablet")}>{$t("settings.tablet")}</button>
            <button class:active={$deviceClass === "phone"} onclick={() => deviceClass.set("phone")}>{$t("settings.phone")}</button>
          </div>
        </div>
        {#if deviceClass.isPinned}
          <div class="row">
            <div class="row-text"><span class="row-hint">{$t("settings.layout_pinned")}</span></div>
            <button class="btn ghost" onclick={() => deviceClass.auto()}>{$t("settings.layout_auto")}</button>
          </div>
        {/if}
      </div>

    {:else if activeSection === "preference"}
      <header class="section-head">
        <h3>{$t("settings.preference")}</h3>
        <p>{$t("settings.preference_desc")}</p>
      </header>
      <div class="group">
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.program_language")}</span></div>
          <select class="select" onchange={handleLocaleChange} value={$locale}>
            {#each localeOptions as opt}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>
      </div>

    {:else if activeSection === "storage"}
      <header class="section-head">
        <h3>{$t("settings.storage")}</h3>
        <p>{$t("settings.storage_desc")}</p>
      </header>

      <div class="group">
        <div class="row stack">
          <div class="row-text">
            <span class="row-label">{$t("settings.cache_folder")}</span>
            <span class="row-hint">{$t("settings.cache_folder_hint")}</span>
          </div>
          <div class="path-row">
            <input class="input mono" type="text" bind:value={cacheDir} disabled={cacheDirLoading} onkeydown={(e) => { if (e.key === "Enter") handleSaveCacheDir(); }} />
            <button class="btn" onclick={browseCacheDir} disabled={cacheDirLoading}>{$t("settings.browse")}</button>
            <button class="btn ghost" onclick={handleResetCacheDir} disabled={cacheDirLoading}>{$t("settings.reset_default")}</button>
          </div>
        </div>
      </div>

      <div class="group">
        <div class="row stack">
          <div class="row-text">
            <span class="row-label">{$t("settings.read_cache_max")} <span class="value-chip">{formatMb(readCacheMaxMb)}</span></span>
            <span class="row-hint">{$t("settings.read_cache_hint")}</span>
          </div>
          <Slider min={128} max={4096} step={64} bind:value={readCacheMaxMb} onChange={(v) => { readCacheMaxMb = v; saveLater("read", () => setReadCacheMaxMb(v)); }} />
          {#if readCacheStats && readCacheStats.max_bytes > 0}
            {@const pct = Math.min(100, (readCacheStats.used_bytes / readCacheStats.max_bytes) * 100)}
            <div class="usage">
              <div class="usage-bar"><div class="usage-fill" class:high={pct > 85} style="width: {pct.toFixed(1)}%"></div></div>
              <span class="usage-label">{$t("settings.read_cache_usage", { used: formatBytes(readCacheStats.used_bytes), max: formatBytes(readCacheStats.max_bytes), files: readCacheStats.file_count })}</span>
            </div>
          {/if}
        </div>
        <div class="row stack">
          <div class="row-text">
            <span class="row-label">{$t("settings.thumb_cache_max")} <span class="value-chip">{formatMb(thumbCacheMaxMb)}</span></span>
            <span class="row-hint">{$t("settings.thumb_cache_hint")}</span>
          </div>
          <Slider min={128} max={8192} step={128} bind:value={thumbCacheMaxMb} onChange={(v) => { thumbCacheMaxMb = v; saveLater("thumb", () => setThumbCacheMaxMb(v)); }} />
        </div>
      </div>

      <div class="group">
        <div class="row">
          <div class="row-text">
            <span class="row-label">{$t("settings.gallery_retention")}</span>
            <span class="row-hint">{$t("settings.gallery_retention_hint")}</span>
          </div>
          <select class="select" value={galleryRetentionDays} onchange={(e) => {
            const days = parseInt((e.target as HTMLSelectElement).value, 10);
            galleryRetentionDays = days;
            setGalleryRetentionDays(days).catch((err) => toast(String(err), { kind: "error" }));
          }}>
            {#if !galleryRetentionOptions.includes(galleryRetentionDays)}
              <option value={galleryRetentionDays}>{$t("settings.n_days", { n: galleryRetentionDays })}</option>
            {/if}
            {#each galleryRetentionOptions as d}
              <option value={d}>{d === 365 ? $t("settings.one_year") : $t("settings.n_days", { n: d })}</option>
            {/each}
          </select>
        </div>
        <div class="row">
          <div class="row-text">
            <span class="row-label">{$t("settings.history_retention")}</span>
            <span class="row-hint">{$t("settings.history_retention_hint")}</span>
          </div>
          <select class="select" value={historyRetentionDays} onchange={(e) => {
            const days = parseInt((e.target as HTMLSelectElement).value, 10);
            historyRetentionDays = days;
            setHistoryRetentionDays(days).catch((err) => toast(String(err), { kind: "error" }));
          }}>
            {#each historyOptions as d}
              <option value={d}>{d === 0 ? $t("settings.keep_forever") : d === 365 ? $t("settings.one_year") : $t("settings.n_days", { n: d })}</option>
            {/each}
          </select>
        </div>
      </div>

      <h4 class="group-title danger-title">{$t("settings.danger_zone")}</h4>
      <div class="group danger">
        <div class="row">
          <div class="row-text">
            <span class="row-label">{$t("settings.clear_read_cache")}</span>
            <span class="row-hint">{$t("settings.clear_read_cache_hint")}</span>
          </div>
          <button class="btn danger" onclick={handleClearReadCache} disabled={clearingReadCache}>
            {clearingReadCache ? $t("settings.clearing_cache") : $t("settings.clear_read_cache")}
          </button>
        </div>
        <div class="row">
          <div class="row-text">
            <span class="row-label">{$t("settings.clear_cache")}</span>
            <span class="row-hint">{$t("settings.clear_cache_hint")}</span>
          </div>
          <button class="btn danger" onclick={handleClearCache} disabled={clearingCache}>
            {clearingCache ? $t("settings.clearing_cache") : $t("settings.clear_cache")}
          </button>
        </div>
      </div>

    {:else if activeSection === "network"}
      <header class="section-head">
        <h3>{$t("settings.network")} <span class="soon">{$t("settings.soon")}</span></h3>
        <p>{$t("settings.network_desc")}</p>
      </header>
      <div class="group disabled">
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.proxy_type")}</span></div>
          <select class="select" bind:value={proxyType} disabled>
            <option value="none">None</option>
            <option value="http">HTTP</option>
            <option value="socks5">SOCKS5</option>
          </select>
        </div>
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.proxy_host")}</span></div>
          <input class="input short" type="text" bind:value={proxyHost} placeholder="127.0.0.1" disabled />
        </div>
        <div class="row">
          <div class="row-text"><span class="row-label">{$t("settings.proxy_port")}</span></div>
          <input class="input short" type="text" bind:value={proxyPort} placeholder="1080" disabled />
        </div>
      </div>

    {:else if activeSection === "downloads"}
      <header class="section-head">
        <h3>{$t("settings.downloads")}</h3>
        <p>{$t("settings.downloads_desc")}</p>
      </header>
      <div class="group">
        <div class="row stack">
          <div class="row-text">
            <span class="row-label">{$t("settings.download_dir")}</span>
            <span class="row-hint">{$t("settings.library_folder_hint")}</span>
          </div>
          <div class="path-row">
            <input class="input mono" type="text" bind:value={downloadDir} disabled={downloadDirLoading} onkeydown={(e) => { if (e.key === "Enter") saveLibraryDir(downloadDir); }} />
            <button class="btn" onclick={browseLibraryDir} disabled={downloadDirLoading}>{$t("settings.browse")}</button>
            <button class="btn ghost" onclick={() => saveLibraryDir("")} disabled={downloadDirLoading}>{$t("settings.reset_default")}</button>
          </div>
        </div>
      </div>

    {:else if activeSection === "about"}
      <header class="section-head">
        <h3>{$t("settings.about")}</h3>
      </header>
      <div class="group about">
        <div class="app-mark" aria-hidden="true">Y</div>
        <div class="row-text">
          <span class="about-name">{$t("app.name")}</span>
          <span class="row-hint">{$t("settings.app_version")} 0.1.0</span>
          <span class="row-hint">Tauri 2 · Rust · Svelte 5 · SQLite</span>
        </div>
      </div>
    {/if}
    </div>
  </div>
</div>

<style>
  .settings-page {
    display: flex;
    height: 100%;
    overflow: hidden;
    background: var(--bg-secondary);
  }

  /* ── Navigation ─────────────────────────────────────── */
  .settings-nav {
    width: 220px;
    flex-shrink: 0;
    padding: 22px 12px;
    border-right: 1px solid var(--border);
    background: var(--bg-primary);
    overflow-y: auto;
  }
  .settings-nav h2 {
    margin: 0 10px 14px;
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .nav-items { display: flex; flex-direction: column; gap: 2px; }
  .settings-nav-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 8px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-secondary);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .settings-nav-item svg { flex-shrink: 0; opacity: 0.85; }
  .settings-nav-item.active {
    background: var(--accent-subtle);
    color: var(--accent-strong-text);
  }

  /* ── Content ────────────────────────────────────────── */
  .settings-content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
  }
  .content-inner {
    max-width: 760px;
    padding: 28px 36px 56px;
    animation: section-in 0.22s var(--ease-out);
  }
  @keyframes section-in {
    from { opacity: 0; transform: translateY(4px); }
    to { opacity: 1; transform: none; }
  }

  .section-head { margin-bottom: 18px; }
  .section-head h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 4px;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.015em;
  }
  .section-head p {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .group {
    margin-bottom: 16px;
    border: 1px solid var(--card-border);
    border-radius: var(--radius-lg);
    background: var(--card-bg);
    box-shadow: var(--shadow-sm);
    overflow: hidden;
  }
  .group.padded {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .group.disabled { opacity: 0.6; }
  .group.danger { border-color: var(--danger-border); }
  .group-title {
    margin: 22px 2px 8px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .danger-title { color: var(--red); }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    padding: 14px 18px;
    min-height: 56px;
  }
  .row + .row { border-top: 1px solid var(--border); }
  .row.stack {
    flex-direction: column;
    align-items: stretch;
    gap: 12px;
  }
  .row-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .row-label {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }
  .row-hint {
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .value-chip,
  .status-pill,
  .soon {
    padding: 1px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--accent-subtle);
    color: var(--accent-strong-text);
    font-variant-numeric: tabular-nums;
  }
  .status-pill { background: var(--success-bg); color: var(--green); }
  .soon { font-size: 10.5px; letter-spacing: 0.02em; }

  /* ── Account ────────────────────────────────────────── */
  .account-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 16px 18px;
  }
  .avatar {
    width: 44px;
    height: 44px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    flex-shrink: 0;
    background: var(--bg-tertiary);
    color: var(--text-muted);
  }
  .avatar.on {
    background: linear-gradient(135deg, var(--accent), #c026d3);
    color: #fff;
  }
  .cookie-form {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }
  .cookie-form .actions { grid-column: 1 / -1; }
  .field { display: flex; flex-direction: column; gap: 5px; }
  .field span {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  /* ── Controls ───────────────────────────────────────── */
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 34px;
    padding: 0 14px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--bg-primary);
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    transition: background 0.12s, border-color 0.12s, color 0.12s, transform 0.08s;
  }
  .btn:active:not(:disabled) { transform: scale(0.98); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }
  .btn.ghost {
    background: transparent;
    border-color: transparent;
    color: var(--text-secondary);
  }
  .btn.danger {
    background: transparent;
    border-color: var(--danger-border);
    color: var(--red);
  }
  .btn.link {
    height: auto;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-secondary);
    font-weight: 500;
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .input,
  .select {
    height: 34px;
    padding: 0 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-primary);
    font: inherit;
    font-size: 13px;
    outline: none;
    transition: border-color 0.15s, box-shadow 0.15s;
  }
  .input:focus,
  .select:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-subtle);
  }
  .input:disabled,
  .select:disabled { opacity: 0.6; }
  .select { min-width: 150px; cursor: pointer; }
  .input.short { width: 160px; }
  .input.mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }
  .field input {
    height: 34px;
    padding: 0 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-primary);
    font: inherit;
    font-size: 13px;
    outline: none;
  }
  .field input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-subtle); }

  .path-row {
    display: flex;
    gap: 8px;
  }
  .path-row .input { flex: 1; min-width: 0; }

  .segmented {
    display: inline-flex;
    padding: 3px;
    gap: 2px;
    border-radius: var(--radius-sm);
    background: var(--bg-tertiary);
    flex-shrink: 0;
  }
  .segmented button {
    height: 28px;
    padding: 0 12px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s, color 0.15s, box-shadow 0.15s;
  }
  .segmented button.active {
    background: var(--bg-primary);
    color: var(--text-primary);
    box-shadow: var(--shadow-sm), 0 0 0 1px var(--border-strong);
  }

  .slider-row {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 260px;
    flex-shrink: 0;
  }
  .slider-value {
    min-width: 48px;
    text-align: right;
    font-size: 12px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .usage { display: flex; flex-direction: column; gap: 6px; }
  .usage-bar {
    height: 6px;
    border-radius: 999px;
    background: var(--bg-tertiary);
    overflow: hidden;
  }
  .usage-fill {
    height: 100%;
    border-radius: 999px;
    background: linear-gradient(90deg, var(--accent), #c026d3);
    transition: width 0.4s var(--ease-out);
  }
  .usage-fill.high { background: linear-gradient(90deg, var(--yellow), var(--red)); }
  .usage-label { font-size: 11.5px; color: var(--text-muted); font-variant-numeric: tabular-nums; }

  /* ── Colour scheme picker ───────────────────────────── */
  .scheme-picker { display: flex; gap: 12px; }
  .scheme {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .scheme.active { color: var(--text-primary); }
  .scheme-preview {
    display: flex;
    width: 132px;
    height: 84px;
    border-radius: 10px;
    overflow: hidden;
    border: 2px solid var(--border-strong);
    transition: border-color 0.15s, box-shadow 0.15s;
  }
  .scheme.active .scheme-preview {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-subtle);
  }
  .scheme-preview.light { background: #f6f6f9; }
  .scheme-preview.dark { background: #0b0b0f; }
  .sp-side { width: 28%; }
  .scheme-preview.light .sp-side { background: #fff; border-right: 1px solid #ececf2; }
  .scheme-preview.dark .sp-side { background: #111116; border-right: 1px solid #1d1d25; }
  .sp-main {
    flex: 1;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    padding: 8px;
  }
  .sp-main span { border-radius: 4px; }
  .scheme-preview.light .sp-main span { background: #fff; box-shadow: 0 1px 2px rgba(0,0,0,0.08); }
  .scheme-preview.dark .sp-main span { background: #1a1a22; }
  .sp-main span:first-child { background: #8b5cf6 !important; opacity: 0.85; }

  /* ── About ──────────────────────────────────────────── */
  .group.about {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 20px;
  }
  .app-mark {
    width: 56px;
    height: 56px;
    border-radius: 14px;
    display: grid;
    place-items: center;
    font-size: 26px;
    font-weight: 800;
    color: #fff;
    background: linear-gradient(135deg, var(--accent), #c026d3);
    box-shadow: var(--shadow-md);
  }
  .about-name { font-size: 16px; font-weight: 700; }

  .message {
    margin: 0;
    font-size: 12.5px;
    padding: 8px 12px;
    border-radius: var(--radius-sm);
  }
  .message.error { background: var(--danger-bg); color: var(--red); }
  .message.success { background: var(--success-bg); color: var(--green); }

  /* ── Phone ──────────────────────────────────────────── */
  .settings-page.compact { flex-direction: column; }
  .compact .settings-nav {
    width: auto;
    padding: 10px 12px 0;
    border-right: none;
    border-bottom: 1px solid var(--border);
    overflow: visible;
  }
  .compact .settings-nav h2 { display: none; }
  .compact .nav-items {
    flex-direction: row;
    overflow-x: auto;
    scrollbar-width: none;
    padding-bottom: 10px;
  }
  .compact .settings-nav-item { width: auto; flex-shrink: 0; }
  .compact .content-inner { padding: 18px 14px 40px; }
  .compact .row { flex-wrap: wrap; gap: 12px; }
  .compact .row > .row-text { flex-basis: 100%; }
  .compact .row > .select { width: 100%; }
  .compact .account-card { flex-wrap: wrap; }
  .compact .account-card .row-text { flex-basis: calc(100% - 60px); }
  .compact .slider-row { width: 100%; }
  .compact .cookie-form { grid-template-columns: 1fr; }
  .compact .path-row { flex-wrap: wrap; }
  .compact .path-row .input { flex-basis: 100%; }

  @media (hover: hover) {
    .settings-nav-item:not(.active):hover { background: var(--bg-hover); color: var(--text-primary); }
    .btn:not(:disabled):not(.primary):not(.danger):not(.link):hover { background: var(--bg-hover); }
    .btn.primary:not(:disabled):hover { background: var(--accent-hover); border-color: var(--accent-hover); }
    .btn.danger:not(:disabled):hover { background: var(--danger-bg); }
    .btn.link:not(:disabled):hover { color: var(--text-primary); }
    .segmented button:not(.active):hover { color: var(--text-primary); }
    .scheme:not(.active):hover .scheme-preview { border-color: var(--card-border-hover); }
  }
</style>
