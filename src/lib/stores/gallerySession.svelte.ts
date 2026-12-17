// One gallery session shared by the detail page and the reader.
//
// It owns everything about the open gallery's pages: the page entries fetched
// batch by batch from the detail pages, the page thumbnails and the full-size
// images. Both views only render it and call its methods, so a thumbnail or
// image loaded in one view is instantly there in the other, and nothing is
// fetched twice.
//
// It replaces the earlier arrangement where GalleryDetail and GalleryReader
// each kept their own copy and synchronised through stores that were mutated
// in place and read with get() to dodge reactivity.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  cancelImageDownloads,
  getGalleryImage,
  getGalleryPagesBatch,
  getPageThumbnail,
  registerDownloadSession,
  setActiveDetailGallery,
  setReaderFocus,
  type GalleryPageEntry,
} from "$lib/api/reader";
import { getLocalGalleryPages } from "$lib/api/library";

export interface SessionSource {
  gid: number;
  token: string;
  title: string;
  file_count: number;
}

/** Page thumbnails downloading at once. */
const THUMB_CONCURRENCY = 6;
/** Pending thumbnail requests kept; older ones (scrolled past) are dropped. */
const THUMB_WANTED_MAX = 80;
/** After a batch fetch fails, wait this long before trying it again. */
const BATCH_RETRY_MS = 4000;
/** Pages preloaded ahead of / behind the reader's current page. */
const PRELOAD_AHEAD = 3;
const PRELOAD_BEHIND = 1;

function isCancelled(err: unknown): boolean {
  return /cancel/i.test(String(err));
}

export class GallerySession {
  readonly gid: number;
  readonly token: string;
  readonly title: string;
  /** Opened from the local library: pages are local files, no network. */
  readonly local: boolean;

  /** Total pages. Starts at the listing's file count, then the detail page's
   *  own count once the first batch arrives. */
  totalPages = $state(0);
  showkey = $state<string | null>(null);
  /** True once the first batch (or the local page list) has loaded. */
  ready = $state(false);
  /** Set when the first batch fails; cleared by a successful retry. */
  error = $state<string | null>(null);

  /** page_index -> entry, filled batch by batch. */
  readonly entries = new SvelteMap<number, GalleryPageEntry>();
  /** page_index -> displayable thumbnail URL. */
  readonly thumbs = new SvelteMap<number, string>();
  /** page_index -> displayable full-size image URL. */
  readonly images = new SvelteMap<number, string>();
  readonly loadingImages = new SvelteSet<number>();
  readonly failedImages = new SvelteSet<number>();

  /** Thumbnails per detail page (20 or 40, learned from the first batch). */
  private pagesPerBatch = 20;
  private fetchedBatches = new Set<number>();
  private batchInflight = new Map<number, Promise<void>>();
  private batchFailedAt = new Map<number, number>();
  private thumbWanted: number[] = [];
  private thumbInflight = new Set<number>();
  private imageInflight = new Map<number, Promise<void>>();
  private started: Promise<void> | null = null;
  private active = true;
  private disposed = false;
  private reading = false;

  constructor(src: SessionSource, local: boolean) {
    this.gid = src.gid;
    this.token = src.token;
    this.title = src.title;
    this.local = local;
    this.totalPages = src.file_count || 0;
  }

  /** Load the first batch (or the local page list). Safe to call repeatedly. */
  start(): Promise<void> {
    if (!this.started) {
      this.started = this.local ? this.loadLocal() : this.ensureBatch(0);
    }
    return this.started;
  }

  /** Retry after the first batch failed. */
  retry(): Promise<void> {
    this.error = null;
    this.started = null;
    this.batchFailedAt.clear();
    return this.start();
  }

  // ── Page entries ────────────────────────────────────────────────────────

  private async loadLocal(): Promise<void> {
    try {
      const pages = await getLocalGalleryPages(this.gid);
      if (this.disposed) return;
      for (const p of pages) {
        const src = convertFileSrc(p.file_path);
        this.entries.set(p.page_index, {
          page_index: p.page_index,
          page_url: "",
          image_path: p.file_path,
          thumb_url: null,
          imgkey: null,
        });
        this.thumbs.set(p.page_index, src);
        this.images.set(p.page_index, src);
      }
      this.totalPages = pages.length;
      this.ready = true;
    } catch (err) {
      this.error = String(err);
      this.started = null;
    }
  }

  private batchOf(pageIdx: number): number {
    return Math.floor(pageIdx / this.pagesPerBatch);
  }

  /** Fetch one detail page (p=N) of entries unless already fetched or in flight. */
  ensureBatch(dp: number): Promise<void> {
    if (this.local || this.disposed || this.fetchedBatches.has(dp)) return Promise.resolve();
    const inflight = this.batchInflight.get(dp);
    if (inflight) return inflight;
    const failedAt = this.batchFailedAt.get(dp);
    if (failedAt && Date.now() - failedAt < BATCH_RETRY_MS) return Promise.resolve();

    const p = (async () => {
      // p=1+ needs the per-page count learned from p=0.
      if (dp > 0 && !this.fetchedBatches.has(0)) await this.ensureBatch(0);
      const ppb = dp === 0 ? undefined : this.pagesPerBatch;
      const r = await getGalleryPagesBatch(this.gid, this.token, dp, ppb);
      if (this.disposed) return;
      if (dp === 0 && r.pages.length > 0) this.pagesPerBatch = r.pages.length;
      for (const e of r.pages) {
        this.entries.set(e.page_index, e);
        if (e.image_path && !this.images.has(e.page_index)) {
          this.images.set(e.page_index, convertFileSrc(e.image_path));
        }
      }
      if (r.showkey) this.showkey = r.showkey;
      if (r.total_pages > 0) this.totalPages = r.total_pages;
      this.fetchedBatches.add(dp);
      this.batchFailedAt.delete(dp);
      this.ready = true;
      this.error = null;
    })()
      .catch((err) => {
        if (this.disposed) return;
        this.batchFailedAt.set(dp, Date.now());
        if (dp === 0) {
          this.error = String(err);
          this.started = null;
        }
        console.warn(`[session ${this.gid}] batch p=${dp} failed:`, err);
      })
      .finally(() => this.batchInflight.delete(dp));
    this.batchInflight.set(dp, p);
    return p;
  }

  /** The entry for a page, fetching its batch if needed. */
  async ensureEntry(pageIdx: number): Promise<GalleryPageEntry | null> {
    const have = this.entries.get(pageIdx);
    if (have) return have;
    if (this.local) {
      await this.start();
      return this.entries.get(pageIdx) ?? null;
    }
    if (!this.fetchedBatches.has(0)) await this.ensureBatch(0);
    await this.ensureBatch(this.batchOf(pageIdx));
    return this.entries.get(pageIdx) ?? null;
  }

  // ── Page thumbnails ─────────────────────────────────────────────────────

  /** Ask for a page thumbnail (call when its cell scrolls into view).
   *  The most recently requested pages download first. */
  requestThumb(pageIdx: number): void {
    if (this.disposed || this.thumbs.has(pageIdx) || this.thumbInflight.has(pageIdx)) return;
    const at = this.thumbWanted.indexOf(pageIdx);
    if (at >= 0) this.thumbWanted.splice(at, 1);
    this.thumbWanted.push(pageIdx);
    if (this.thumbWanted.length > THUMB_WANTED_MAX) {
      this.thumbWanted.splice(0, this.thumbWanted.length - THUMB_WANTED_MAX);
    }
    this.pumpThumbs();
  }

  /** Forget a pending thumbnail request (its cell scrolled out of view). */
  dropThumb(pageIdx: number): void {
    const at = this.thumbWanted.indexOf(pageIdx);
    if (at >= 0) this.thumbWanted.splice(at, 1);
  }

  private pumpThumbs(): void {
    while (this.active && this.thumbInflight.size < THUMB_CONCURRENCY && this.thumbWanted.length > 0) {
      const idx = this.thumbWanted.pop()!;
      if (this.thumbs.has(idx)) continue;
      this.thumbInflight.add(idx);
      this.loadThumb(idx).finally(() => {
        this.thumbInflight.delete(idx);
        this.pumpThumbs();
      });
    }
  }

  private async loadThumb(idx: number): Promise<void> {
    try {
      const entry = await this.ensureEntry(idx);
      if (!entry || this.disposed || this.thumbs.has(idx)) return;
      if (entry.thumb_url) {
        const path = await getPageThumbnail(this.gid, idx, entry.thumb_url);
        if (!this.disposed) this.thumbs.set(idx, convertFileSrc(path));
      } else if (entry.image_path) {
        this.thumbs.set(idx, convertFileSrc(entry.image_path));
      }
    } catch {
      // Cancelled (gallery switched) or network error: the cell keeps its
      // skeleton and asks again the next time it scrolls into view.
    }
  }

  // ── Full-size images ────────────────────────────────────────────────────

  /** Load a full-size page. Resolves when loaded, failed or cancelled. */
  loadImage(pageIdx: number): Promise<void> {
    if (this.disposed || this.images.has(pageIdx)) return Promise.resolve();
    const inflight = this.imageInflight.get(pageIdx);
    if (inflight) return inflight;
    this.failedImages.delete(pageIdx);
    this.loadingImages.add(pageIdx);
    const p = (async () => {
      try {
        const entry = await this.ensureEntry(pageIdx);
        if (this.disposed) return;
        if (!entry) {
          this.failedImages.add(pageIdx);
          return;
        }
        let path = entry.image_path;
        if (!path) {
          path = await getGalleryImage(this.gid, pageIdx, entry.page_url, entry.imgkey, this.showkey);
          entry.image_path = path;
        }
        if (!this.disposed) this.images.set(pageIdx, convertFileSrc(path));
      } catch (err) {
        // A dropped (far away) or cancelled page is not an error: it is
        // requested again when the reader gets near it.
        if (!this.disposed && !isCancelled(err)) this.failedImages.add(pageIdx);
      } finally {
        this.loadingImages.delete(pageIdx);
        this.imageInflight.delete(pageIdx);
      }
    })();
    this.imageInflight.set(pageIdx, p);
    return p;
  }

  /** Retry a failed page. */
  retryImage(pageIdx: number): Promise<void> {
    this.failedImages.delete(pageIdx);
    return this.loadImage(pageIdx);
  }

  /** The reader is now on `pageIdx`: load it first, then its neighbours. */
  focus(pageIdx: number): void {
    if (this.disposed) return;
    if (!this.local) setReaderFocus(this.gid, pageIdx).catch(() => {});
    this.loadImage(pageIdx);
    for (let i = 1; i <= PRELOAD_AHEAD; i++) {
      if (pageIdx + i < this.totalPages) this.loadImage(pageIdx + i);
    }
    for (let i = 1; i <= PRELOAD_BEHIND; i++) {
      if (pageIdx - i >= 0) this.loadImage(pageIdx - i);
    }
  }

  // ── Lifecycle ───────────────────────────────────────────────────────────

  /** The reader opened on this gallery. */
  beginReading(): void {
    if (this.local || this.reading) return;
    this.reading = true;
    registerDownloadSession(this.gid).catch(() => {});
  }

  /** The reader closed: stop its downloads. Loaded pages stay. */
  endReading(): void {
    if (!this.reading) return;
    this.reading = false;
    if (!this.local) {
      cancelImageDownloads(this.gid).catch(() => {});
      setReaderFocus(null, 0).catch(() => {});
    }
  }

  /** Nothing shows this gallery right now: stop thumbnail downloads but keep
   *  everything loaded, so reopening it is instant. */
  pause(): void {
    if (!this.active) return;
    this.active = false;
    this.thumbWanted = [];
    if (!this.local) setActiveDetailGallery(null).catch(() => {});
  }

  resume(): void {
    if (this.active) return;
    this.active = true;
    if (!this.local) setActiveDetailGallery(this.gid).catch(() => {});
  }

  dispose(): void {
    if (this.disposed) return;
    this.endReading();
    this.pause();
    this.disposed = true;
  }
}

// ── The current session ───────────────────────────────────────────────────

let current = $state<GallerySession | null>(null);

/** The session for `src`, reusing the current one when it is the same gallery. */
export function openGallerySession(src: SessionSource, local: boolean): GallerySession {
  if (current && current.gid === src.gid && current.local === local) {
    current.resume();
    current.start();
    return current;
  }
  current?.dispose();
  const s = new GallerySession(src, local);
  current = s;
  if (!local) setActiveDetailGallery(src.gid).catch(() => {});
  s.start();
  return s;
}

/** The session currently open (reactive). */
export function currentGallerySession(): GallerySession | null {
  return current;
}

/** Neither the detail page nor the reader shows the gallery any more. */
export function releaseGallerySession(): void {
  current?.pause();
}
