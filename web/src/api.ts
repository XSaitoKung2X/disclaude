import type { AutostartState, ConfigResponse, EditableConfig, Snapshot } from "./types.ts";

export class SessionExpired extends Error {}

export class ValidationFailed extends Error {
  constructor(public readonly errors: Record<string, string>) {
    super("validation failed");
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(path, { credentials: "same-origin", ...init });
  if (response.status === 401) throw new SessionExpired();
  const body = await response.json().catch(() => ({}));
  if (response.status === 400 || response.status === 409) {
    throw new ValidationFailed((body as { errors?: Record<string, string> }).errors ?? {});
  }
  if (!response.ok) throw new Error(`request failed with ${response.status}`);
  return body as T;
}

export const fetchSnapshot = () => request<Snapshot>("/api/snapshot");

export const fetchConfig = () => request<ConfigResponse>("/api/config");

async function write<T>(path: string, method: "PUT" | "POST", body: unknown): Promise<T> {
  const { token } = await request<{ token: string }>("/api/csrf");
  return request<T>(path, {
    method,
    headers: { "Content-Type": "application/json", "X-Disclaude-CSRF": token },
    body: JSON.stringify(body),
  });
}

export async function saveConfig(config: EditableConfig): Promise<EditableConfig> {
  const result = await write<{ editable: EditableConfig }>("/api/config", "PUT", config);
  return result.editable;
}

export const fetchAutostart = () => request<AutostartState>("/api/autostart");

export const setAutostart = (enabled: boolean) =>
  write<AutostartState>("/api/autostart", "PUT", { enabled });

export const quitApp = () => write<unknown>("/api/quit", "POST", {});
