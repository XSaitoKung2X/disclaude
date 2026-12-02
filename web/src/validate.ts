import { ACTIVITIES, type EditableConfig, SESSION_NAMES } from "./types.ts";

export type FieldErrors = Record<string, string>;

const between = (value: number, min: number, max: number) =>
  Number.isInteger(value) && value >= min && value <= max;

export function isValidImage(value: string): boolean {
  if (value.startsWith("https://")) {
    return value.length > "https://".length && value.length <= 256 && !/\s/.test(value);
  }
  return /^[a-z0-9_-]{1,32}$/.test(value);
}

export function validate(config: EditableConfig): FieldErrors {
  const errors: FieldErrors = {};
  const { presence, states } = config;
  if (presence.name != null) {
    const length = [...presence.name].length;
    if (length < 2 || length > 32) errors["presence.name"] = "must be 2 to 32 characters";
  }
  if (typeof presence.animated !== "boolean") {
    errors["presence.animated"] = "must be true or false";
  }
  if (!SESSION_NAMES.includes(presence.sessionNames)) {
    errors["presence.sessionNames"] = `must be one of ${SESSION_NAMES.join(", ")}`;
  }
  if (!between(presence.rotationSecs, 5, 3600)) {
    errors["presence.rotationSecs"] = "must be between 5 and 3600";
  }
  for (const [activity, label] of Object.entries(presence.labels)) {
    const length = [...(label ?? "")].length;
    if (length < 2 || length > 64)
      errors[`presence.labels.${activity}`] = "must be 2 to 64 characters";
  }
  for (const [activity, image] of Object.entries(presence.images)) {
    if (!isValidImage(image ?? "")) {
      errors[`presence.images.${activity}`] =
        "must be an asset key (a-z, 0-9, - or _) or an https URL";
    }
  }
  for (const [tool, activity] of Object.entries(states.toolMap)) {
    if (tool.length === 0 || tool.length > 128) {
      errors["states.toolMap"] = "tool names must be 1 to 128 characters";
    }
    if (!(ACTIVITIES as readonly string[]).includes(activity)) {
      errors["states.toolMap"] = `unknown activity ${activity}`;
    }
  }
  if (!between(states.interruptGraceSecs, 10, 3600)) {
    errors["states.interruptGraceSecs"] = "must be between 10 and 3600";
  }
  if (!between(states.openToolLimitSecs, 60, 86_400)) {
    errors["states.openToolLimitSecs"] = "must be between 60 and 86400";
  }
  if (!between(states.idleAfterSecs, 60, 86_400)) {
    errors["states.idleAfterSecs"] = "must be between 60 and 86400";
  }
  if (states.removeAfterSecs <= states.idleAfterSecs || states.removeAfterSecs > 7 * 86_400) {
    errors["states.removeAfterSecs"] = "must be greater than idleAfterSecs and at most 7 days";
  }
  return errors;
}
