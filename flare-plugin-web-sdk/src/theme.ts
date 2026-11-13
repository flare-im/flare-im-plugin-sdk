// Theme and locale: the kit tokens as CSS variables, switched on `host.hello` and
// `theme.changed`, and the document language on `locale.changed`.
//
// Variables are written with `style.setProperty` (CSSOM), which the bundle CSP allows; a
// `<style>` element would not be (`style-src` has no 'unsafe-inline'). `theme.gen.css` is the
// same set as a file for the first paint before the handshake.
import { DARK_THEME_VARIABLES, LIGHT_THEME_VARIABLES } from "./theme.gen";
import type { BridgeTheme, BridgeThemeMode } from "./types.gen";

export { DARK_THEME_VARIABLES, LIGHT_THEME_VARIABLES };

const VARIABLE = /^--flare-[a-z0-9-]{1,96}$/;
// A CSS value from the host: no blocks, no declarations, no url() (images come from the bundle).
const UNSAFE_VALUE = /[;{}<>\\]|url\s*\(|expression\s*\(|@import/i;

/** Kit token name to variable name: `--flare-…` names pass; `colors.bg.primary` becomes `--flare-color-bg-primary`. */
export function variableName(token: string): string | undefined {
  if (token.startsWith("--")) return VARIABLE.test(token) ? token : undefined;
  const kebab = (part: string) => part.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
  const parts = token.split(".").filter(Boolean);
  if (parts.length < 2) return undefined;
  const [group, ...rest] = parts;
  const prefix: Record<string, string> = {
    colors: "color",
    shadows: "shadow",
    transitions: "transition",
    opacity: "opacity",
  };
  let name: string;
  if (prefix[group]) name = `--flare-${prefix[group]}-${rest.map(kebab).join("-")}`;
  else if (group === "sizes") name = `--flare-size-${rest.map(kebab).join("-")}`;
  else return undefined;
  return VARIABLE.test(name) ? name : undefined;
}

/** The variables of a theme: the generated set for its mode, then the host's tokens over it. */
export function themeVariables(theme: BridgeTheme): Record<string, string> {
  const variables: Record<string, string> = { ...LIGHT_THEME_VARIABLES };
  if (theme.mode === "dark") Object.assign(variables, DARK_THEME_VARIABLES);
  for (const [token, value] of Object.entries(theme.tokens ?? {})) {
    const name = variableName(token);
    if (!name || typeof value !== "string" || value.length > 256 || UNSAFE_VALUE.test(value)) continue;
    variables[name] = value;
  }
  return variables;
}

interface ThemeRoot {
  style: { setProperty(name: string, value: string): void };
  setAttribute(name: string, value: string): void;
}

/** Writes a theme onto `root` (the document element by default) and marks its mode. */
export function applyTheme(theme: BridgeTheme, root?: ThemeRoot): Record<string, string> {
  const target = root ?? (globalThis as { document?: { documentElement: ThemeRoot } }).document?.documentElement;
  const variables = themeVariables(theme);
  if (!target) return variables;
  for (const [name, value] of Object.entries(variables)) target.style.setProperty(name, value);
  target.setAttribute("data-flare-theme", theme.mode);
  target.style.setProperty("color-scheme", theme.mode);
  return variables;
}

export function applyLocale(locale: string, root?: { setAttribute(name: string, value: string): void }): void {
  const target = root ?? (globalThis as { document?: { documentElement: ThemeRoot } }).document?.documentElement;
  if (target && /^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$/.test(locale)) target.setAttribute("lang", locale);
}

export type ThemeMode = BridgeThemeMode;
