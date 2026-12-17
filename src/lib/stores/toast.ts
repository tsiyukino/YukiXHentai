import { writable } from "svelte/store";

export type ToastKind = "info" | "success" | "error";

export interface Toast {
  id: number;
  message: string;
  kind: ToastKind;
  action?: { label: string; run: () => void };
}

/** Toasts on screen, oldest first. Rendered by Toaster.svelte. */
export const toasts = writable<Toast[]>([]);

let nextId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

/** Show a short message at the bottom of the window. Returns its id. */
export function toast(
  message: string,
  opts: { kind?: ToastKind; duration?: number; action?: Toast["action"] } = {},
): number {
  const id = nextId++;
  const kind = opts.kind ?? "info";
  toasts.update((list) => {
    // Same message already showing: don't stack duplicates.
    const rest = list.filter((t) => t.message !== message);
    return [...rest, { id, message, kind, action: opts.action }].slice(-4);
  });
  const duration = opts.duration ?? (kind === "error" ? 6000 : 3200);
  if (duration > 0) timers.set(id, setTimeout(() => dismissToast(id), duration));
  return id;
}

export function dismissToast(id: number): void {
  const t = timers.get(id);
  if (t) clearTimeout(t);
  timers.delete(id);
  toasts.update((list) => list.filter((x) => x.id !== id));
}
