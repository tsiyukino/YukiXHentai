<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { t } from "$lib/i18n";
  import { getReadingHistory, getReadProgressBatch } from "$lib/api/reader";
  import type { ReadingSession, ReadProgress } from "$lib/api/reader";
  import { getGalleriesByGids, onThumbnailsReadyBatched, type Gallery } from "$lib/api/galleries";
  import { detailGallery, detailOpenedAsLocal } from "$lib/stores/detail";
  import { thumbSrc } from "$lib/utils/thumb";
  import { categoryColor } from "$lib/utils/category";
  import { createThumbRequester } from "$lib/utils/thumbRequests";
  import { fadeIn } from "$lib/utils/fadeIn";

  /** One gallery read on one day (sessions of the same gallery that day merged). */
  interface Entry {
    key: string;
    gid: number;
    lastOpened: number;
    pagesRead: number;
    seconds: number;
  }

  let sessions = $state<ReadingSession[]>([]);
  let galleries = $state<Map<number, Gallery>>(new Map());
  let progress = $state<Map<number, ReadProgress>>(new Map());
  let loading = $state(true);
  let hasMore = $state(true);
  const PAGE_SIZE = 60;

  const thumbs = createThumbRequester({
    hasThumb: (gid) => !!galleries.get(gid)?.thumb_path,
  });
  let unlistenThumbs: (() => void) | null = null;

  onMount(async () => {
    unlistenThumbs = await onThumbnailsReadyBatched((paths) => {
      let changed = false;
      const next = new Map(galleries);
      for (const [gid, path] of paths) {
        const g = next.get(gid);
        if (g && g.thumb_path !== path) {
          next.set(gid, { ...g, thumb_path: path });
          changed = true;
        }
      }
      if (changed) galleries = next;
    });
    await load(0);
  });

  onDestroy(() => {
    unlistenThumbs?.();
    thumbs.dispose();
  });

  async function load(offset: number) {
    loading = true;
    try {
      const page = await getReadingHistory(PAGE_SIZE, offset);
      sessions = offset === 0 ? page : [...sessions, ...page];
      hasMore = page.length >= PAGE_SIZE;
      const missing = [...new Set(page.map((s) => s.gid))].filter((gid) => !galleries.has(gid));
      if (missing.length > 0) {
        const [found, prog] = await Promise.all([
          getGalleriesByGids(missing).catch(() => [] as Gallery[]),
          getReadProgressBatch(missing).catch(() => [] as ReadProgress[]),
        ]);
        const g = new Map(galleries);
        for (const x of found) g.set(x.gid, x);
        galleries = g;
        const p = new Map(progress);
        for (const x of prog) p.set(x.gid, x);
        progress = p;
        thumbs.want(found.filter((x) => !x.thumb_path && x.thumb_url).map((x) => x.gid));
      }
    } catch (err) {
      console.error("Failed to load history:", err);
    } finally {
      loading = false;
    }
  }

  function dayKey(ts: number): string {
    const d = new Date(ts * 1000);
    return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  }

  function dayLabel(ts: number): string {
    const d = new Date(ts * 1000);
    const today = new Date();
    const yesterday = new Date();
    yesterday.setDate(today.getDate() - 1);
    if (dayKey(ts) === dayKey(today.getTime() / 1000)) return $t("history_page.today");
    if (dayKey(ts) === dayKey(yesterday.getTime() / 1000)) return $t("history_page.yesterday");
    return d.toLocaleDateString(undefined, { weekday: "short", year: "numeric", month: "short", day: "numeric" });
  }

  /** Sessions grouped by day, one entry per gallery per day, newest first. */
  let groups = $derived.by(() => {
    const out: { label: string; entries: Entry[] }[] = [];
    const byDay = new Map<string, { label: string; entries: Map<number, Entry> }>();
    for (const s of sessions) {
      const k = dayKey(s.opened_at);
      let day = byDay.get(k);
      if (!day) {
        day = { label: dayLabel(s.opened_at), entries: new Map() };
        byDay.set(k, day);
        out.push({ label: day.label, entries: [] });
      }
      const seconds = s.closed_at ? Math.max(0, s.closed_at - s.opened_at) : 0;
      const e = day.entries.get(s.gid);
      if (e) {
        e.pagesRead += s.pages_read;
        e.seconds += seconds;
        e.lastOpened = Math.max(e.lastOpened, s.opened_at);
      } else {
        day.entries.set(s.gid, { key: `${k}-${s.gid}`, gid: s.gid, lastOpened: s.opened_at, pagesRead: s.pages_read, seconds });
      }
    }
    let i = 0;
    for (const day of byDay.values()) out[i++].entries = [...day.entries.values()];
    return out;
  });

  function formatTime(ts: number): string {
    return new Date(ts * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  }

  function formatDuration(secs: number): string {
    const mins = Math.floor(secs / 60);
    if (secs <= 0) return "";
    if (mins < 1) return "<1m";
    if (mins < 60) return `${mins}m`;
    return `${Math.floor(mins / 60)}h ${mins % 60}m`;
  }

  function open(gid: number) {
    const g = galleries.get(gid);
    if (!g) return;
    $detailOpenedAsLocal = false;
    $detailGallery = g;
  }
</script>

<div class="history-page">
  <div class="history-header">
    <h2>{$t("history_page.title")}</h2>
  </div>

  {#if sessions.length === 0 && loading}
    <div class="history-list">
      {#each { length: 6 } as _, i (i)}
        <div class="row skeleton">
          <div class="cover"></div>
          <div class="lines"><div class="line w60"></div><div class="line w30"></div></div>
        </div>
      {/each}
    </div>
  {:else if sessions.length === 0}
    <div class="empty">
      <div class="empty-icon">
        <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>
      </div>
      <p>{$t("history_page.empty")}</p>
    </div>
  {:else}
    <div class="history-list">
      {#each groups as group (group.label)}
        <h3 class="day">{group.label}</h3>
        {#each group.entries as e (e.key)}
          {@const g = galleries.get(e.gid)}
          {@const p = progress.get(e.gid)}
          {@const src = g ? thumbSrc(g.thumb_path, g.thumb_url) : ""}
          <button class="row" onclick={() => open(e.gid)} disabled={!g}>
            <div class="cover">
              {#if src}<img {src} alt="" decoding="async" draggable="false" use:fadeIn />{/if}
            </div>
            <div class="lines">
              <span class="title">{g?.title ?? $t("history_page.unknown_gallery", { gid: e.gid })}</span>
              <span class="meta">
                {#if g}<span class="cat" style="--cat:{categoryColor(g.category)}">{g.category}</span>{/if}
                <span>{formatTime(e.lastOpened)}</span>
                <span>·</span>
                <span>{$t("history_page.pages_read", { count: e.pagesRead })}</span>
                {#if formatDuration(e.seconds)}<span>·</span><span>{formatDuration(e.seconds)}</span>{/if}
              </span>
              {#if p && p.total_pages > 0}
                <div class="progress" title={p.is_completed ? $t("history_page.finished") : `${p.last_page_read + 1} / ${p.total_pages}`}>
                  <div class="bar" style="width:{p.is_completed ? 100 : Math.round(((p.last_page_read + 1) / p.total_pages) * 100)}%"></div>
                </div>
              {/if}
            </div>
            {#if p}
              <span class="resume">{p.is_completed ? $t("history_page.finished") : `${p.last_page_read + 1} / ${p.total_pages}`}</span>
            {/if}
          </button>
        {/each}
      {/each}

      {#if hasMore}
        <button class="load-more" onclick={() => load(sessions.length)} disabled={loading}>
          {loading ? $t("common.loading") : $t("history_page.load_more")}
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .history-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: hidden;
  }

  .history-header {
    padding: 1rem 1.25rem;
    border-bottom: 1px solid var(--border);
    background: var(--bg-primary);
    flex-shrink: 0;
  }

  .history-header h2 {
    margin: 0;
    font-size: 0.9rem;
    font-weight: 700;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    gap: 0.75rem;
    color: var(--text-muted);
  }
  .empty p { margin: 0; font-size: 0.85rem; }
  .empty-icon { opacity: 0.35; }

  .history-list {
    flex: 1;
    overflow-y: auto;
    padding: 0.5rem 1.25rem 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .day {
    flex-shrink: 0;
    margin: 14px 2px 4px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .row {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    padding: 8px 14px 8px 8px;
    border: 1px solid var(--card-border);
    border-radius: var(--radius-md);
    background: var(--card-bg);
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s;
  }
  .row:disabled { cursor: default; }

  .cover {
    width: 44px;
    height: 62px;
    border-radius: 6px;
    overflow: hidden;
    flex-shrink: 0;
    background: var(--bg-tertiary);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .lines {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 11.5px;
    color: var(--text-muted);
  }
  .cat {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    color: var(--cat);
  }
  .progress {
    height: 3px;
    border-radius: 2px;
    background: var(--bg-tertiary);
    overflow: hidden;
    max-width: 260px;
  }
  .bar {
    height: 100%;
    background: var(--accent);
    border-radius: 2px;
  }
  .resume {
    flex-shrink: 0;
    font-size: 12px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .row.skeleton { cursor: default; }
  .row.skeleton .cover,
  .row.skeleton .line {
    animation: skeleton-pulse 1.6s ease-in-out infinite;
  }
  .line {
    height: 10px;
    border-radius: 4px;
    background: var(--bg-tertiary);
  }
  .w60 { width: 60%; }
  .w30 { width: 30%; }
  @keyframes skeleton-pulse {
    0%, 100% { opacity: 0.55; }
    50% { opacity: 1; }
  }

  .load-more {
    flex-shrink: 0;
    align-self: center;
    margin-top: 10px;
    padding: 8px 18px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-primary);
    color: var(--text-secondary);
    font-size: 12.5px;
    cursor: pointer;
  }

  @media (hover: hover) {
    .row:not(:disabled):hover {
      border-color: var(--card-border-hover);
      background: var(--bg-hover);
    }
    .load-more:hover { color: var(--text-primary); }
  }
</style>
