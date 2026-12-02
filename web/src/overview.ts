import { compactNumber, duration, escapeHtml, percent, resetTime, sessionLabel } from "./format.ts";
import { mascotSvg } from "./mascot.ts";
import { DEFAULT_LABELS, type RateLimit, type Snapshot } from "./types.ts";

let currentActivity: string | null | undefined;

function meter(label: string, limit: RateLimit | null | undefined): string {
  const used = limit?.used_percentage;
  if (used == null) return "";
  const reset = resetTime(limit?.resets_at);
  const level = used >= 90 ? "high" : used >= 70 ? "mid" : "low";
  return `<div class="meter">
    <div class="meter-head"><span>${label}</span><span class="num">${percent(used)}</span></div>
    <div class="meter-track"><div class="meter-fill ${level}" style="width:${Math.min(100, used)}%"></div></div>
    ${reset ? `<div class="hint">resets ${escapeHtml(reset)}</div>` : ""}
  </div>`;
}

function tokens(snapshot: Snapshot): string {
  const t = snapshot.tokensToday;
  const parts: [string, number][] = [
    ["input", t.input],
    ["output", t.output],
    ["cache write", t.cacheCreation],
    ["cache read", t.cacheRead],
  ];
  const max = Math.max(1, ...parts.map(([, v]) => v));
  return `<section class="card">
    <h2>Tokens today</h2>
    <p class="big num">${compactNumber(t.total)}</p>
    <dl class="bars">${parts
      .map(
        ([name, value]) =>
          `<dt>${name}</dt><dd><span class="bar" style="width:${(value / max) * 100}%"></span><span class="num">${compactNumber(value)}</span></dd>`,
      )
      .join("")}</dl>
  </section>`;
}

function limits(snapshot: Snapshot): string {
  const l = snapshot.limits;
  const body = l
    ? [
        meter("5-hour limit", l.fiveHour),
        meter("7-day limit", l.sevenDay),
        meter(
          "Context",
          l.contextUsedPercentage == null ? null : { used_percentage: l.contextUsedPercentage },
        ),
        l.costUsd == null
          ? ""
          : `<p class="hint">Session cost estimate: $${l.costUsd.toFixed(2)}</p>`,
      ].join("")
    : "";
  return `<section class="card">
    <h2>Limits</h2>
    ${body.trim() || '<p class="hint">Enable the statusline integration with <code>disclaude setup --statusline</code> to see plan limits and context usage.</p>'}
  </section>`;
}

function sessions(snapshot: Snapshot, now: number): string {
  if (snapshot.sessions.length === 0) {
    return `<section class="card wide"><h2>Sessions</h2><p class="hint">No Claude Code session yet. Start <code>claude</code> in a terminal.</p></section>`;
  }
  const rows = snapshot.sessions
    .map(
      (s) => `<tr>
        <td>${escapeHtml(sessionLabel(s.names) ?? "–")} <span class="mono hint">${escapeHtml(s.id)}</span></td>
        <td><span class="dot ${s.activity}"></span>${DEFAULT_LABELS[s.activity]}</td>
        <td>${s.subagents > 0 ? `${s.subagents} agent${s.subagents > 1 ? "s" : ""}` : "–"}</td>
        <td>${escapeHtml(s.model ?? "–")}</td>
        <td class="num">${duration(now - s.startedAt)}</td>
      </tr>`,
    )
    .join("");
  return `<section class="card wide">
    <h2>Sessions</h2>
    <table><thead><tr><th>Session</th><th>Activity</th><th>Agents</th><th>Model</th><th>Running</th></tr></thead><tbody>${rows}</tbody></table>
  </section>`;
}

function warnings(snapshot: Snapshot): string {
  if (snapshot.warnings.length === 0) return "";
  return `<section class="card wide warnings"><h2>Needs attention</h2><ul>${snapshot.warnings
    .map((w) => `<li>${escapeHtml(w.message)}</li>`)
    .join("")}</ul></section>`;
}

export function renderOverview(root: HTMLElement, snapshot: Snapshot): void {
  const now = Date.now();
  const activity = snapshot.activity;
  const label = activity ? DEFAULT_LABELS[activity] : "No active session";
  const parts =
    snapshot.sessionCount > 0
      ? [
          `${snapshot.sessionCount} session${snapshot.sessionCount > 1 ? "s" : ""}`,
          `${snapshot.workingCount} working`,
        ]
      : ["Waiting for Claude Code"];
  if (snapshot.activeSince) parts.push(`active for ${duration(now - snapshot.activeSince)}`);

  let hero = root.querySelector<HTMLElement>(".hero");
  if (!hero) {
    root.innerHTML = `<section class="hero"><div class="hero-mascot"></div><div class="hero-text"></div></section><div class="grid"></div>`;
    hero = root.querySelector<HTMLElement>(".hero") as HTMLElement;
  }
  if (currentActivity !== activity) {
    currentActivity = activity;
    (hero.querySelector(".hero-mascot") as HTMLElement).innerHTML = mascotSvg(activity ?? "idle", {
      size: 160,
      title: label,
    });
  }
  (hero.querySelector(".hero-text") as HTMLElement).innerHTML = `
    <p class="eyebrow">Claude Code is</p>
    <h1>${escapeHtml(label)}</h1>
    <p class="sub">${escapeHtml(parts.join(" · "))}</p>
    ${snapshot.model ? `<span class="chip">${escapeHtml(snapshot.model)}</span>` : ""}`;
  (root.querySelector(".grid") as HTMLElement).innerHTML =
    warnings(snapshot) + tokens(snapshot) + limits(snapshot) + sessions(snapshot, now);
}
