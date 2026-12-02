export const ACTIVITIES = [
  "thinking",
  "reading",
  "coding",
  "running",
  "researching",
  "delegating",
  "usingTools",
  "compacting",
  "waitingApproval",
  "waitingReply",
  "idle",
] as const;

export type Activity = (typeof ACTIVITIES)[number];

export const DEFAULT_LABELS: Record<Activity, string> = {
  thinking: "Thinking",
  reading: "Reading code",
  coding: "Writing code",
  running: "Running commands",
  researching: "Researching",
  delegating: "Directing agents",
  usingTools: "Using tools",
  compacting: "Compacting context",
  waitingApproval: "Waiting for approval",
  waitingReply: "Waiting for reply",
  idle: "Idle",
};

export interface RateLimit {
  used_percentage?: number;
  resets_at?: number | string;
}

export interface SessionView {
  id: string;
  activity: Activity;
  startedAt: number;
  lastActivity: number;
  subagents: number;
  model: string | null;
  names?: SessionNamesView;
}

/** Local only; the daemon removes them before a snapshot reaches external plugins. */
export interface SessionNamesView {
  title?: string | null;
  aiTitle?: string | null;
  project?: string | null;
  branch?: string | null;
}

export interface Snapshot {
  version: string;
  activity: Activity | null;
  activeSince: number | null;
  sessionCount: number;
  workingCount: number;
  sessions: SessionView[];
  tokensToday: {
    input: number;
    output: number;
    cacheCreation: number;
    cacheRead: number;
    total: number;
  };
  model: string | null;
  limits: {
    updatedAt: number;
    contextUsedPercentage: number | null;
    costUsd: number | null;
    fiveHour: RateLimit | null;
    sevenDay: RateLimit | null;
  } | null;
  warnings: { code: string; message: string }[];
}

export const SESSION_NAMES = ["off", "title", "title+project", "all"] as const;
export type SessionNames = (typeof SESSION_NAMES)[number];

export interface PresenceConfig {
  name: string | null;
  rotationSecs: number;
  showSessions: boolean;
  showTokens: boolean;
  showModel: boolean;
  showRateLimits: boolean;
  sessionNames: SessionNames;
  animated: boolean;
  labels: Partial<Record<Activity, string>>;
  images: Partial<Record<Activity, string>>;
}

export interface StatesConfig {
  toolMap: Record<string, Activity>;
  interruptGraceSecs: number;
  openToolLimitSecs: number;
  idleAfterSecs: number;
  removeAfterSecs: number;
}

export interface EditableConfig {
  presence: PresenceConfig;
  states: StatesConfig;
}

export interface ConfigResponse {
  editable: EditableConfig;
  info: {
    discordClientIdSet: boolean;
    discordEnabled: boolean;
    pluginCount: number;
    port: number;
  };
}

export interface AutostartState {
  enabled: boolean;
  description: string | null;
}
