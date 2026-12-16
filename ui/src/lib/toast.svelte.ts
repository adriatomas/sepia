import { RpcError } from "./api";

export interface Toast { id: number; kind: "info" | "error" | "success"; text: string; detail?: string }

let next = 1;
export const toasts = $state<Toast[]>([]);

export function toast(kind: Toast["kind"], text: string, detail?: string, ms = kind === "error" ? 9000 : 3500) {
  const t = { id: next++, kind, text, detail };
  toasts.push(t);
  setTimeout(() => dismiss(t.id), ms);
}

export function dismiss(id: number) {
  const i = toasts.findIndex((t) => t.id === id);
  if (i >= 0) toasts.splice(i, 1);
}

export function toastError(e: unknown) {
  if (e instanceof RpcError) toast("error", e.message, e.detail);
  else toast("error", e instanceof Error ? e.message : String(e));
}
