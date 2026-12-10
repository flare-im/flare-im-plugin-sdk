import { PluginHttpError } from "./api";
import { isBridgeError } from "./bridge";

type Catalog = Readonly<Record<string, { messages: Readonly<Record<string, string>>; retryable: boolean }>>;
type Copy = readonly [zh: string, en: string];
type Feedback = { code: string; message: string; recovery: "retry" | "back" | "check" };

const messages: Record<string, Copy> = {
  offline: ["当前离线，请联网后重试。", "You’re offline. Reconnect and try again."],
  timeout: ["请求超时，请稍后重试。", "The request timed out. Try again in a moment."],
  rate_limited: ["操作太频繁，请稍后重试。", "Too many requests. Try again in a moment."],
  revoked: ["此页面的授权已撤销，请返回。", "Access to this page was revoked. Go back."],
  unauthenticated: ["登录未恢复，请返回并登录后重新打开。", "Your sign-in could not be restored. Go back and sign in to reopen this page."],
  permission_denied: ["此操作未获授权，请返回。", "This action is not authorized. Go back."],
  outcome_unknown: ["结果尚未确认，请先查看状态。", "The result is unknown. Check its status first."],
  unavailable: ["此操作暂不可用，请稍后重试。", "This action is temporarily unavailable. Try again in a moment."],
};
const fallback: Copy = ["操作未完成，请检查后重试。", "The action could not be completed. Check and try again."];

export function pluginErrorCode(error: unknown): string {
  if (error instanceof PluginHttpError) return error.code;
  if (isBridgeError(error)) return error.pluginCode ?? error.code;
  return "internal";
}

export function pluginFailure(error: unknown, catalog: Catalog, locale: string): Feedback | undefined {
  const code = pluginErrorCode(error);
  if (code === "cancelled") return;
  const language = locale.toLowerCase().split("-")[0];
  const recovery = code === "outcome_unknown" || (code === "timeout" && isBridgeError(error) && error.commandId)
    ? "check"
    : ["revoked", "unauthenticated", "permission_denied"].includes(code) ? "back" : "retry";
  const declared = Object.hasOwn(catalog, code) ? catalog[code] : undefined;
  const translations = Object.entries(declared?.messages ?? {});
  const generic = recovery === "check" ? messages.outcome_unknown : Object.hasOwn(messages, code) ? messages[code] : fallback;
  const message = translations.find(([tag]) => tag.toLowerCase() === locale.toLowerCase())?.[1]
    ?? translations.find(([tag]) => tag.toLowerCase().split("-")[0] === language)?.[1]
    ?? translations[0]?.[1]
    ?? generic[language === "zh" ? 0 : 1];
  return { code, message, recovery };
}
