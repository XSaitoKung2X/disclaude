import { createInterface } from "node:readline";

type Activity =
  | "thinking"
  | "reading"
  | "coding"
  | "running"
  | "researching"
  | "delegating"
  | "usingTools"
  | "compacting"
  | "waitingApproval"
  | "waitingReply"
  | "idle";

interface Message {
  jsonrpc: "2.0";
  id?: number | string;
  method?: string;
  params?: Record<string, unknown>;
  result?: unknown;
}

interface StateChanged {
  activity: Activity | null;
  previous: Activity | null;
}

let nextId = 100;

function send(message: Omit<Message, "jsonrpc">): void {
  process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
}

function log(text: string): void {
  process.stderr.write(`${text}\n`);
}

const handlers: Record<string, (params: Record<string, unknown>) => void> = {
  "state.changed": (params) => {
    const { activity, previous } = params as unknown as StateChanged;
    log(`activity: ${previous ?? "none"} -> ${activity ?? "none"}`);
  },
  "metrics.updated": (params) => {
    const tokens = params.tokensToday as { total: number } | undefined;
    log(`tokens today: ${tokens?.total ?? 0}`);
  },
  "session.updated": () => {},
  shutdown: () => process.exit(0),
};

const lines = createInterface({ input: process.stdin });

lines.on("line", (line) => {
  const message = JSON.parse(line) as Message;
  if (message.method === "initialize" && message.id !== undefined) {
    const greeting = (message.params?.config as { greeting?: string } | null)?.greeting ?? "hello";
    log(`${greeting} from disclaude ${String(message.params?.daemonVersion)}`);
    send({ id: message.id, result: {} });
    send({ id: nextId++, method: "state.snapshot" });
    return;
  }
  if (message.method) {
    handlers[message.method]?.(message.params ?? {});
    return;
  }
  if (message.result) {
    log(`snapshot received with ${(message.result as { sessionCount: number }).sessionCount} session(s)`);
  }
});
