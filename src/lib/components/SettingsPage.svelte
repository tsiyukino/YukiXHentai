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
  import { getReadCacheStats, setReadCacheMaxMb, clearReadCache, getLibraryDir, setLibraryDir, getHistoryRetentionDays, setHistoryRetentionDays, type ReadCacheStats } from "$lib/api/library";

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
  let downloadDirMessage = $state("");

  let activeSection = $state("account");

  // Cache management state
  let cacheDir = $state("");
  let cacheDirLoading = $state(false);
  let clearingCache = $state(false);
  let cacheMessage = $state("");

  // Read cache state
  let readCacheStats = $state<ReadCacheStats | null>(null);
  let readCacheMaxMb = $state(512);
  let clearingReadCache = $state(false);
  let readCacheMessage = $state("");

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
  });

  const sections = [
    { id: "account", key: "settings.account" },
    { id: "theme", key: "settings.theme" },
    { id: "preference", key: "settings.preference" },
    { id: "storage", key: "settings.storage" },
    { id: "network", key: "settings.network" },
    { id: "downloads", key: "settings.downloads" },
    { id: "about", key: "settings.about" },
  ];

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
    cacheMessage = "";
    try {
      const bytesFreed = await clearImageCache();
      const sizeMb = (bytesFreed / 1024 / 1024).toFixed(1);
      const sizeStr = bytesFreed > 1024 * 1024 ? `${sizeMb} MB` : `${Math.round(bytesFreed / 1024)} KB`;
      cacheMessage = $t("settings.cache_cleared", { size: sizeStr });
    } catch (err) {
      cacheMessage = `Error: ${err}`;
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
      cacheMessage = `Error: ${err}`;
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
      cacheMessage = `Error: ${err}`;
    } finally {
      cacheDirLoading = false;
    }
  }
</script>

<div class="settings-page">
  <div class="settings-nav">
    <h2>{$t("settings.title")}</h2>
    {#each sections as section}
      <button
        class="settings-nav-item"
        class:active={activeSection === section.id}
        onclick={() => activeSection = section.id}
      >
        {$t(section.key)}
      </button>
    {/each}
  </div>

  <div class="settings-content">
    {#if activeSection === "account"}
      <div class="section">
        <h3>{$t("settings.account")}</h3>
        {#if $isLoggedIn}
          <div class="account-status">
            <span class="connected-dot"></span>
            <span>{$t("auth.connected")}</span>
            <button class="btn-danger" onclick={handleLogout} disabled={$authLoading}>
              {$t("auth.logout")}
            </button>
          </div>
        {/if}

        {#if settingsUseWebview}
          <div class="subsection">
            <h4>{$t("auth.credentials_title")}</h4>
            <p class="hint">{$t("auth.credentials_hint")}</p>
            <button class="btn-primary" onclick={handleOpenWindow} disabled={$authLoading}>
              {$authLoading ? $t("auth.validating") : $t("auth.login")}
            </button>
            {#if $authMessage}
              <p class="message" class:error={!$isLoggedIn} class:success={$isLoggedIn}>{$authMessage}</p>
            {/if}
            <button class="btn-switch" onclick={() => { settingsUseWebview = false; $authMessage = ""; }} disabled={$authLoading}>
              {$t("auth.use_manual_cookies")}
            </button>
          </div>
        {:else}
          <div class="subsection">
            <h4>{$t("auth.manual_cookie")}</h4>
            <form class="cookie-form" onsubmit={handleLogin}>
              <label class="field">
                <span>ipb_member_id</span>
                <input type="text" bind:value={ipbMemberId} placeholder="e.g. 1234567" disabled={$authLoading} />
              </label>
              <label class="field">
                <span>ipb_pass_hash</span>
                <input type="password" bind:value={ipbPassHash} placeholder="e.g. abc123def456..." disabled={$authLoading} />
              </label>
              <label class="field">
                <span>igneous</span>
                <input type="password" bind:value={igneous} placeholder="e.g. a1b2c3d4..." disabled={$authLoading} />
              </label>
              <button type="submit" class="btn-primary" disabled={$authLoading}>
                {$authLoading ? $t("auth.validating") : $t("auth.login")}
              </button>
            </form>
            {#if $authMessage}
              <p class="message" class:error={!$isLoggedIn} class:success={$isLoggedIn}>{$authMessage}</p>
            {/if}
            <button class="btn-switch" onclick={() => { settingsUseWebview = true; $authMessage = ""; }} disabled={$authLoading}>
              {$t("auth.use_credentials")}
            </button>
          </div>
        {/if}
      </div>

    {:else if activeSection === "theme"}
      <div class="section">
        <h3>{$t("settings.theme")}</h3>

        <div class="field-row">
          <label class="field-label">{$t("settings.color_scheme")}</label>
          <div class="btn-group">
            <button class:active={$theme === "light"} onclick={() => handleThemeChange("light")}>{$t("settings.light")}</button>
            <button class:active={$theme === "dark"} onclick={() => handleThemeChange("dark")}>{$t("settings.dark")}</button>
          </div>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.view_mode")}</label>
          <div class="btn-group">
            <button class:active={$viewMode === "cards"} onclick={() => $viewMode = "cards"}>{$t("settings.cards")}</button>
            <button class:active={$viewMode === "list"} onclick={() => $viewMode = "list"}>{$t("settings.list")}</button>
          </div>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.card_size")}</label>
          <div class="slider-row">
            <Slider min={120} max={280} bind:value={$cardSize} />
            <span class="slider-value">{$cardSize}px</span>
          </div>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.detail_preview_size")}</label>
          <div class="slider-row">
            <Slider min={80} max={200} bind:value={$detailPreviewSize} onChange={(v) => { $detailPreviewSize = v; setDetailPreviewSize(v).catch(() => {}); }} />
            <span class="slider-value">{$detailPreviewSize}px</span>
          </div>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.layout_preset")}</label>
          <div class="btn-group">
            <button
              class:active={$deviceClass === "desktop"}
              onclick={() => deviceClass.set("desktop")}
            >{$t("settings.desktop")}</button>
            <button
              class:active={$deviceClass === "tablet"}
              onclick={() => deviceClass.set("tablet")}
            >{$t("settings.tablet")}</button>
            <button
              class:active={$deviceClass === "phone"}
              onclick={() => deviceClass.set("phone")}
            >{$t("settings.phone")}</button>
          </div>
          {#if deviceClass.isPinned}
            <button class="btn-auto" onclick={() => deviceClass.auto()}>
              {$t("settings.layout_auto")}
            </button>
          {/if}
          <p class="hint">{$t("settings.layout_preset_hint")}</p>
        </div>
      </div>

    {:else if activeSection === "preference"}
      <div class="section">
        <h3>{$t("settings.preference")}</h3>

        <div class="field-row">
          <label class="field-label">{$t("settings.program_language")}</label>
          <select onchange={handleLocaleChange} value={$locale}>
            {#each localeOptions as opt}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

      </div>

    {:else if activeSection === "storage"}
      <div class="section">
        <h3>{$t("settings.storage")}</h3>

        <div class="field-row">
          <label class="field-label">{$t("settings.cache_folder")}</label>
          <div class="dir-row">
            <input type="text" bind:value={cacheDir} disabled={cacheDirLoading} />
            <button class="btn-outline" onclick={handleSaveCacheDir} disabled={cacheDirLoading}>
              {$t("common.confirm")}
            </button>
            <button class="btn-outline" onclick={handleResetCacheDir} disabled={cacheDirLoading}>
              {$t("settings.reset_default")}
            </button>
          </div>
          <p class="hint">{$t("settings.cache_folder_hint")}</p>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.clear_cache")}</label>
          <div>
            <button class="btn-danger" onclick={handleClearCache} disabled={clearingCache}>
              {clearingCache ? $t("settings.clearing_cache") : $t("settings.clear_cache")}
            </button>
          </div>
          <p class="hint">{$t("settings.clear_cache_hint")}</p>
          {#if cacheMessage}
            <p class="message success">{cacheMessage}</p>
          {/if}
        </div>

        <!-- Read cache -->
        <div class="field-row">
          <label class="field-label">Read cache max size</label>
          <div class="slider-row">
            <Slider
              min={128}
              max={4096}
              step={64}
              bind:value={readCacheMaxMb}
              onChange={async (v) => { readCacheMaxMb = v; try { await setReadCacheMaxMb(v); } catch {} }}
            />
            <span class="slider-value">{readCacheMaxMb} MB</span>
          </div>
          {#if readCacheStats && readCacheStats.max_bytes > 0}
            <div class="cache-usage-row">
              <div class="cache-usage-bar">
                <div
                  class="cache-usage-fill"
                  style="width: {Math.min(100, (readCacheStats.used_bytes / readCacheStats.max_bytes) * 100).toFixed(1)}%"
                ></div>
              </div>
              <span class="cache-usage-label">
                {(readCacheStats.used_bytes / 1024 / 1024).toFixed(1)} MB / {(readCacheStats.max_bytes / 1024 / 1024).toFixed(0)} MB
                ({readCacheStats.file_count} {readCacheStats.file_count === 1 ? "file" : "files"})
              </span>
            </div>
          {/if}
          <div>
            <button
              class="btn-danger"
              onclick={async () => {
                clearingReadCache = true;
                readCacheMessage = "";
                try {
                  const freed = await clearReadCache();
                  const mb = (freed / 1024 / 1024).toFixed(1);
                  readCacheMessage = `Cleared — freed ${mb} MB`;
                  readCacheStats = await getReadCacheStats();
                } catch (err) {
                  readCacheMessage = `Error: ${err}`;
                } finally {
                  clearingReadCache = false;
                }
              }}
              disabled={clearingReadCache}
            >
              {clearingReadCache ? "Clearing..." : "Clear read cache"}
            </button>
          </div>
          {#if readCacheMessage}
            <p class="message success">{readCacheMessage}</p>
          {/if}
        </div>

        <div class="field-row">
          <label class="field-label">History retention</label>
          <select
            value={historyRetentionDays}
            onchange={async (e) => {
              const days = parseInt((e.target as HTMLSelectElement).value, 10);
              historyRetentionDays = days;
              try { await setHistoryRetentionDays(days); } catch {}
            }}
          >
            <option value={0}>Keep forever</option>
            <option value={3}>3 days</option>
            <option value={7}>7 days</option>
            <option value={14}>14 days</option>
            <option value={30}>30 days</option>
            <option value={90}>90 days</option>
            <option value={365}>1 year</option>
          </select>
          <p class="hint">Reading history older than this is deleted on app close. Search history is never auto-deleted.</p>
        </div>
      </div>

    {:else if activeSection === "network"}
      <div class="section">
        <h3>{$t("settings.network")}</h3>

        <div class="field-row">
          <label class="field-label">{$t("settings.proxy_type")}</label>
          <select bind:value={proxyType} disabled>
            <option value="none">None</option>
            <option value="http">HTTP</option>
            <option value="socks5">SOCKS5</option>
          </select>
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.proxy_host")}</label>
          <input type="text" bind:value={proxyHost} placeholder="127.0.0.1" disabled />
        </div>

        <div class="field-row">
          <label class="field-label">{$t("settings.proxy_port")}</label>
          <input type="text" bind:value={proxyPort} placeholder="1080" disabled />
        </div>

        <p class="hint">{$t("settings.coming_soon")}</p>
      </div>

    {:else if activeSection === "downloads"}
      <div class="section">
        <h3>{$t("settings.downloads")}</h3>

        <div class="field-row">
          <label class="field-label">{$t("settings.download_dir")}</label>
          <div class="dir-row">
            <input type="text" bind:value={downloadDir} disabled={downloadDirLoading} />
            <button class="btn-outline" onclick={async () => {
              downloadDirLoading = true;
              downloadDirMessage = "";
              try {
                await setLibraryDir(downloadDir);
                promptRestart();
              } catch (err) {
                downloadDirMessage = `Error: ${err}`;
              } finally {
                downloadDirLoading = false;
              }
            }} disabled={downloadDirLoading}>{$t("common.confirm")}</button>
            <button class="btn-outline" onclick={async () => {
              downloadDirLoading = true;
              try {
                await setLibraryDir("");
                downloadDir = await getLibraryDir();
                promptRestart();
              } catch (err) {
                downloadDirMessage = `Error: ${err}`;
              } finally {
                downloadDirLoading = false;
              }
            }} disabled={downloadDirLoading}>{$t("settings.reset_default")}</button>
          </div>
          <p class="hint">{$t("settings.cache_folder_hint")}</p>
          {#if downloadDirMessage}
            <p class="message success">{downloadDirMessage}</p>
          {/if}
        </div>
      </div>

    {:else if activeSection === "about"}
      <div class="section">
        <h3>{$t("settings.about")}</h3>
        <div class="about-info">
          <p><strong>{$t("app.name")}</strong></p>
          <p>{$t("settings.app_version")}: 0.1.0</p>
          <p class="hint">Tauri 2 + Rust + Svelte + SQLite</p>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .settings-page {
    display: flex;
    height: 100%;
    overflow: hidden;
  }

  .settings-nav {
    width: 200px;
    flex-shrink: 0;
    padding: 1.25rem 0.75rem;
    border-right: 1px solid var(--border);
    background: var(--bg-primary);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .settings-nav h2 {
    margin: 0 0 0.75rem 0.5rem;
    font-size: 0.9rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .settings-nav-item {
    display: block;
    width: 100%;
    text-align: left;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.82rem;
    cursor: pointer;
    transition: all 0.15s;
  }

  .settings-nav-item.active {
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
  }

  .settings-content {
    flex: 1;
    overflow-y: auto;
    padding: 1.5rem 2.5rem;
  }

  .section {
    max-width: 560px;
  }

  .section h3 {
    margin: 0 0 1rem;
    font-size: 1rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .subsection {
    margin-bottom: 1.25rem;
  }

  .subsection h4 {
    margin: 0 0 0.6rem;
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .cookie-form {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }

  .btn-switch {
    margin-top: 0.25rem;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-muted);
    font-size: 0.75rem;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
    transition: color 0.15s;
    text-align: left;
  }

  .btn-switch:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .field span {
    font-size: 0.72rem;
    font-weight: 600;
    font-family: 'SF Mono', 'Fira Code', monospace;
    color: var(--text-secondary);
  }

  .field-row {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    margin-bottom: 1rem;
  }

  .field-label {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  input[type="text"],
  input[type="password"],
  select {
    padding: 0.55rem 0.8rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--bg-secondary);
    color: var(--text-primary);
    font-size: 0.82rem;
    outline: none;
    transition: border-color 0.15s, box-shadow 0.15s;
    max-width: 320px;
  }

  input:focus,
  select:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-subtle);
  }

  input:disabled,
  select:disabled {
    opacity: 0.4;
  }

  .btn-primary {
    padding: 0.5rem 1.2rem;
    border-radius: var(--radius-sm);
    border: none;
    background: var(--accent);
    color: #fff;
    font-size: 0.82rem;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s;
    align-self: flex-start;
  }

  .btn-primary:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .btn-outline {
    padding: 0.45rem 0.85rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.8rem;
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-outline:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .btn-danger {
    padding: 0.35rem 0.8rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--danger-border);
    background: transparent;
    color: var(--red);
    font-size: 0.75rem;
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-danger:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .btn-group {
    display: inline-flex;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .btn-group button {
    padding: 0.35rem 0.75rem;
    border: none;
    border-right: 1px solid var(--border);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.78rem;
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-group button:last-child {
    border-right: none;
  }

  .btn-group button.active {
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
  }

  .btn-group button:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .btn-auto {
    margin-top: 0.35rem;
    padding: 0.25rem 0.65rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: transparent;
    color: var(--text-muted);
    font-size: 0.72rem;
    cursor: pointer;
    transition: all 0.15s;
    align-self: flex-start;
  }

  .slider-row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    max-width: 320px;
  }

  .slider-value {
    font-size: 0.72rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    min-width: 40px;
  }

  .dir-row {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .dir-row input {
    flex: 1;
  }

  .toggle {
    position: relative;
    display: inline-block;
    width: 36px;
    height: 20px;
    cursor: pointer;
  }

  .toggle input {
    opacity: 0;
    width: 0;
    height: 0;
    position: absolute;
  }

  .toggle-slider {
    position: absolute;
    inset: 0;
    background: var(--bg-hover);
    border-radius: 10px;
    transition: background 0.2s;
  }

  .toggle-slider::before {
    content: "";
    position: absolute;
    height: 14px;
    width: 14px;
    left: 3px;
    bottom: 3px;
    background: var(--text-muted);
    border-radius: 50%;
    transition: transform 0.2s, background 0.2s;
  }

  .toggle input:checked + .toggle-slider {
    background: var(--accent);
  }

  .toggle input:checked + .toggle-slider::before {
    transform: translateX(16px);
    background: #fff;
  }

  .account-status {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 1rem;
    font-size: 0.82rem;
    color: var(--text-secondary);
  }

  .connected-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--green);
  }

  .message {
    padding: 0.45rem 0.7rem;
    border-radius: var(--radius-sm);
    font-size: 0.78rem;
    margin: 0.5rem 0 0;
  }

  .message.error {
    background: var(--danger-bg);
    color: var(--red);
  }

  .message.success {
    background: var(--success-bg);
    color: var(--green);
  }

  .hint {
    font-size: 0.72rem;
    color: var(--text-muted);
    margin: 0.3rem 0 0;
    opacity: 0.7;
  }

  .about-info {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .about-info p {
    margin: 0;
    font-size: 0.85rem;
    color: var(--text-secondary);
  }

  .cache-usage-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 320px;
  }

  .cache-usage-bar {
    width: 100%;
    height: 6px;
    background: var(--bg-elevated);
    border-radius: 3px;
    overflow: hidden;
  }

  .cache-usage-fill {
    height: 100%;
    background: var(--accent);
    border-radius: 3px;
    transition: width 0.3s ease;
  }

  .cache-usage-label {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  /* Hover styles only where a real pointer can hover: on touch screens a
     tap would otherwise leave the element stuck in its hover style. */
  @media (hover: hover) {
    .settings-nav-item:not(.active):hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .btn-switch:hover:not(:disabled) {
      color: var(--text-secondary);
    }
    .btn-primary:hover:not(:disabled) {
      background: var(--accent-hover);
    }
    .btn-outline:hover:not(:disabled) {
      background: var(--bg-hover);
    }
    .btn-danger:hover:not(:disabled) {
      background: var(--danger-bg);
    }
    .btn-group button:hover:not(:disabled) {
      background: var(--bg-hover);
    }
    .btn-auto:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }
</style>
