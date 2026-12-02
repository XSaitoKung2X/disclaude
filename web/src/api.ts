import type { ConfigResponse, EditableConfig, Snapshot } from "./types.ts";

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

export async function saveConfig(config: EditableConfig): Promise<EditableConfig> {
  const { token } = await request<{ token: string }>("/api/csrf");
  const result = await request<{ editable: EditableConfig }>("/api/config", {
    method: "PUT",
    headers: { "Content-Type": "application/json", "X-Disclaude-CSRF": token },
    body: JSON.stringify(config),
  });
  return result.editable;
}
