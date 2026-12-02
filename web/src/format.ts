import type { SessionNamesView } from "./types.ts";

export function compactNumber(n: number): string {
  if (n < 1_000) return String(n);
  const [value, unit] =
    n < 1_000_000
      ? [n / 1_000, "k"]
      : n < 1_000_000_000
        ? [n / 1_000_000, "M"]
        : [n / 1_000_000_000, "B"];
  const text = value >= 100 ? value.toFixed(0) : value.toFixed(1);
  return `${text.replace(/\.0$/, "")}${unit}`;
}

export function duration(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(s).padStart(2, "0")}s`;
  return `${s}s`;
}

export function percent(value: number | null | undefined): string {
  return value == null ? "–" : `${Math.round(value)}%`;
}

export function resetTime(value: number | string | undefined): string | null {
  if (value == null) return null;
  const date =
    typeof value === "number" ? new Date(value < 1e12 ? value * 1000 : value) : new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" });
}

export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** The name the dashboard shows for a session: always local, independent of the Discord setting. */
export function sessionLabel(names: SessionNamesView | undefined): string | null {
  const base = names?.title || names?.aiTitle || names?.project;
  if (!base) return null;
  return names?.branch ? `${base} (${names.branch})` : base;
}
