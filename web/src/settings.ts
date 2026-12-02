import {
  fetchAutostart,
  fetchConfig,
  SessionExpired,
  saveConfig,
  setAutostart,
  ValidationFailed,
} from "./api.ts";
import {
  ACTIVITIES,
  type Activity,
  DEFAULT_LABELS,
  type EditableConfig,
  type SessionNames,
} from "./types.ts";
import { validate } from "./validate.ts";

type Field = HTMLInputElement | HTMLSelectElement;

// The dashboard switch turns names on as "title+project" and keeps a finer choice from config.json.
export function sessionNamesFor(shown: boolean, current: SessionNames): SessionNames {
  if (!shown) return "off";
  return current === "off" ? "title+project" : current;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> & { dataset?: Record<string, string> } = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  const { dataset, ...rest } = props;
  Object.assign(node, rest);
  if (dataset) Object.assign(node.dataset, dataset);
  node.append(...children);
  return node;
}

function row(label: string, field: Field, path: string, hint?: string): HTMLElement {
  field.dataset.path = path;
  field.id = `f-${path}`;
  return el(
    "div",
    { className: "field" },
    el("label", { htmlFor: field.id }, label),
    field,
    ...(hint ? [el("small", { className: "hint" }, hint)] : []),
    el("small", { className: "error", dataset: { errorFor: path } }),
  );
}

function number(value: number): HTMLInputElement {
  return el("input", { type: "number", value: String(value), min: "0", step: "1" });
}

function text(value: string | undefined, placeholder: string): HTMLInputElement {
  return el("input", { type: "text", value: value ?? "", placeholder });
}

function toggle(label: string, checked: boolean, path: string): HTMLElement {
  const input = el("input", { type: "checkbox", checked });
  input.dataset.path = path;
  return el("label", { className: "toggle" }, input, el("span", {}, label));
}

function activitySelect(value: Activity): HTMLSelectElement {
  const select = el("select", {});
  for (const activity of ACTIVITIES) {
    select.append(
      el("option", { value: activity, selected: activity === value }, DEFAULT_LABELS[activity]),
    );
  }
  return select;
}

function toolRow(tool: string, activity: Activity): HTMLElement {
  const remove = el("button", { type: "button", className: "ghost", textContent: "Remove" });
  const line = el(
    "div",
    { className: "tool-row" },
    el("input", {
      type: "text",
      value: tool,
      placeholder: "Tool name or prefix*",
      className: "tool-name",
    }),
    activitySelect(activity),
    remove,
  );
  remove.addEventListener("click", () => line.remove());
  return line;
}

function collect(form: HTMLFormElement, base: EditableConfig): EditableConfig {
  const value = (path: string) => form.querySelector<Field>(`[data-path="${path}"]`);
  const num = (path: string) => Number(value(path)?.value ?? Number.NaN);
  const checked = (path: string) => (value(path) as HTMLInputElement | null)?.checked ?? false;
  const optional = (path: string) => value(path)?.value.trim() || undefined;

  const labels: Partial<Record<Activity, string>> = {};
  const images: Partial<Record<Activity, string>> = {};
  for (const activity of ACTIVITIES) {
    const label = optional(`presence.labels.${activity}`);
    if (label) labels[activity] = label;
    const image = optional(`presence.images.${activity}`);
    if (image) images[activity] = image;
  }
  const toolMap: Record<string, Activity> = {};
  for (const line of form.querySelectorAll(".tool-row")) {
    const name = (line.querySelector(".tool-name") as HTMLInputElement).value.trim();
    if (name) toolMap[name] = (line.querySelector("select") as HTMLSelectElement).value as Activity;
  }
  return {
    presence: {
      ...base.presence,
      name: optional("presence.name") ?? null,
      rotationSecs: num("presence.rotationSecs"),
      showSessions: checked("presence.showSessions"),
      showTokens: checked("presence.showTokens"),
      showModel: checked("presence.showModel"),
      showRateLimits: checked("presence.showRateLimits"),
      animated: checked("presence.animated"),
      sessionNames: sessionNamesFor(checked("presence.sessionNames"), base.presence.sessionNames),
      labels,
      images,
    },
    states: {
      toolMap,
      interruptGraceSecs: num("states.interruptGraceSecs"),
      openToolLimitSecs: num("states.openToolLimitSecs"),
      idleAfterSecs: num("states.idleAfterSecs"),
      removeAfterSecs: num("states.removeAfterSecs"),
    },
  };
}

function showErrors(form: HTMLFormElement, errors: Record<string, string>): void {
  for (const node of form.querySelectorAll<HTMLElement>("[data-error-for]")) {
    node.textContent = errors[node.dataset.errorFor ?? ""] ?? "";
  }
  const general = Object.entries(errors).filter(
    ([path]) => !form.querySelector(`[data-error-for="${path}"]`),
  );
  const status = form.querySelector(".status") as HTMLElement;
  status.className = general.length || Object.keys(errors).length ? "status error" : "status";
  status.textContent =
    general.map(([path, message]) => `${path}: ${message}`).join(" · ") ||
    (Object.keys(errors).length ? "Please fix the highlighted fields." : "");
}

function build(
  root: HTMLElement,
  config: EditableConfig,
  info: { discordClientIdSet: boolean },
  onExpired: () => void,
): void {
  const { presence, states } = config;
  const form = el("form", { className: "settings", noValidate: true });

  const discord = el(
    "fieldset",
    {},
    el("legend", {}, "Discord presence"),
    info.discordClientIdSet
      ? el("p", { className: "hint" }, "Changes apply to Discord within a few seconds.")
      : el(
          "p",
          { className: "hint warn" },
          "No Discord application ID is set yet. Add discord.clientId to config.json, see docs/discord.md.",
        ),
    row(
      "Activity name",
      text(presence.name ?? undefined, "Name of your Discord application"),
      "presence.name",
      "Only works where Discord allows a custom name.",
    ),
    row(
      "Rotate the second line every (seconds)",
      number(presence.rotationSecs),
      "presence.rotationSecs",
    ),
    el(
      "div",
      { className: "toggles" },
      toggle("Session count", presence.showSessions, "presence.showSessions"),
      toggle("Tokens today", presence.showTokens, "presence.showTokens"),
      toggle("Model", presence.showModel, "presence.showModel"),
      toggle(
        "Plan limits (needs the statusline integration)",
        presence.showRateLimits,
        "presence.showRateLimits",
      ),
    ),
    toggle(
      "Animated mascot in Discord (if Discord plays GIFs)",
      presence.animated,
      "presence.animated",
    ),
    toggle(
      "Show session names in Discord",
      presence.sessionNames !== "off",
      "presence.sessionNames",
    ),
    el(
      "p",
      { className: "hint" },
      "Your /rename title, otherwise the project folder. Everyone who sees your Discord profile can read them. The dashboard always shows them.",
    ),
    el("small", { className: "error", dataset: { errorFor: "presence.sessionNames" } }),
  );

  const labels = el("fieldset", {}, el("legend", {}, "Texts and images per activity"));
  const grid = el("div", { className: "activity-grid" });
  for (const activity of ACTIVITIES) {
    grid.append(
      el("span", { className: "activity-name" }, DEFAULT_LABELS[activity]),
      row(
        "Text",
        text(presence.labels[activity], DEFAULT_LABELS[activity]),
        `presence.labels.${activity}`,
      ),
      row(
        "Image",
        text(presence.images[activity], `mascot-${activity.toLowerCase()}`),
        `presence.images.${activity}`,
      ),
    );
  }
  labels.append(grid);

  const timing = el(
    "fieldset",
    {},
    el("legend", {}, "Timing (seconds)"),
    el(
      "div",
      { className: "timing" },
      row(
        "Back to waiting after silence",
        number(states.interruptGraceSecs),
        "states.interruptGraceSecs",
        "Covers turns interrupted with Esc.",
      ),
      row("Longest tool call", number(states.openToolLimitSecs), "states.openToolLimitSecs"),
      row("Idle after", number(states.idleAfterSecs), "states.idleAfterSecs"),
      row("Forget session after", number(states.removeAfterSecs), "states.removeAfterSecs"),
    ),
  );

  const tools = el("div", { className: "tools" });
  for (const [tool, activity] of Object.entries(states.toolMap))
    tools.append(toolRow(tool, activity));
  const addTool = el("button", { type: "button", className: "ghost", textContent: "Add tool" });
  addTool.addEventListener("click", () => tools.append(toolRow("", "thinking")));
  const toolMap = el(
    "fieldset",
    {},
    el("legend", {}, "Tool to activity"),
    el(
      "p",
      { className: "hint" },
      "A name ending in * matches every tool with that prefix, for example mcp__*.",
    ),
    tools,
    addTool,
    el("small", { className: "error", dataset: { errorFor: "states.toolMap" } }),
  );

  const save = el("button", { type: "submit", className: "primary", textContent: "Save" });
  const actions = el("div", { className: "actions" }, save, el("span", { className: "status" }));
  form.append(discord, labels, timing, toolMap, actions);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const next = collect(form, config);
    const errors = validate(next);
    showErrors(form, errors);
    if (Object.keys(errors).length) return;
    save.disabled = true;
    try {
      config = await saveConfig(next);
      const status = form.querySelector(".status") as HTMLElement;
      status.className = "status ok";
      status.textContent = "Saved.";
    } catch (error) {
      if (error instanceof SessionExpired) onExpired();
      else if (error instanceof ValidationFailed) showErrors(form, error.errors);
      else showErrors(form, { request: String(error) });
    } finally {
      save.disabled = false;
    }
  });

  root.replaceChildren(el("h1", {}, "Settings"), appSettings(onExpired), form);
}

function appSettings(onExpired: () => void): HTMLElement {
  const input = el("input", { type: "checkbox", disabled: true });
  const status = el("small", { className: "hint" });
  const show = (enabled: boolean, description: string | null) => {
    input.checked = enabled;
    input.disabled = false;
    status.textContent = description ?? "";
  };
  fetchAutostart()
    .then((state) => show(state.enabled, state.description))
    .catch((error) => {
      if (error instanceof SessionExpired) onExpired();
      status.textContent = "The autostart state could not be read.";
    });
  input.addEventListener("change", async () => {
    const wanted = input.checked;
    input.disabled = true;
    try {
      const state = await setAutostart(wanted);
      show(state.enabled, state.description);
    } catch (error) {
      if (error instanceof SessionExpired) onExpired();
      show(!wanted, null);
      status.textContent = "Autostart could not be changed. Run `disclaude doctor` for details.";
    }
  });
  return el(
    "fieldset",
    { className: "settings" },
    el("legend", {}, "App"),
    el("label", { className: "toggle" }, input, el("span", {}, "Start disclaude at login")),
    status,
  );
}

export async function mountSettings(root: HTMLElement, onExpired: () => void): Promise<void> {
  root.replaceChildren(el("p", { className: "hint" }, "Loading settings…"));
  try {
    const { editable, info } = await fetchConfig();
    build(root, editable, info, onExpired);
  } catch (error) {
    if (error instanceof SessionExpired) onExpired();
    root.replaceChildren(el("p", { className: "hint" }, "Settings could not be loaded."));
  }
}
