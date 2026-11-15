import { describe, expect, it } from "vitest";

import { DARK_THEME_VARIABLES, LIGHT_THEME_VARIABLES, applyTheme, themeVariables, variableName } from "../src";

describe("theme", () => {
  it("names kit tokens as the kit's CSS variables", () => {
    expect(variableName("colors.bg.primary")).toBe("--flare-color-bg-primary");
    expect(variableName("colors.primaryText")).toBe("--flare-color-primary-text");
    expect(variableName("sizes.spacing.md")).toBe("--flare-size-spacing-md");
    expect(variableName("--flare-color-text-primary")).toBe("--flare-color-text-primary");
    expect(variableName("--other")).toBeUndefined();
    expect(variableName("bg")).toBeUndefined();
  });

  it("generates both modes from tokens.json", () => {
    expect(LIGHT_THEME_VARIABLES["--flare-color-bg-primary"]).toBeDefined();
    expect(DARK_THEME_VARIABLES["--flare-color-bg-primary"]).toBeDefined();
    expect(DARK_THEME_VARIABLES["--flare-color-bg-primary"]).not.toBe(LIGHT_THEME_VARIABLES["--flare-color-bg-primary"]);
    for (const name of Object.keys(DARK_THEME_VARIABLES)) expect(LIGHT_THEME_VARIABLES).toHaveProperty(name);
    // Product color groups (red packets, message bubbles) stay in the kit; the type scale's
    // message style and the bubble radius are scales and are exported.
    expect(Object.keys(LIGHT_THEME_VARIABLES).some((n) => /red-packet|--flare-color-message-/.test(n))).toBe(false);
  });

  it("lays host tokens over the mode and drops unsafe values", () => {
    const variables = themeVariables({
      mode: "dark",
      tokens: {
        "colors.primary": "#123456",
        "--flare-color-bg-primary": "red; background: url(https://x)",
        "--flare-color-text-primary": "url(https://evil)",
        "colors.text.secondary": "}",
      },
    });
    expect(variables["--flare-color-primary"]).toBe("#123456");
    expect(variables["--flare-color-bg-primary"]).toBe(DARK_THEME_VARIABLES["--flare-color-bg-primary"]);
    expect(variables["--flare-color-text-primary"]).toBe(DARK_THEME_VARIABLES["--flare-color-text-primary"]);
  });

  it("writes variables and the mode onto the root", () => {
    const set = new Map<string, string>();
    const attributes = new Map<string, string>();
    applyTheme(
      { mode: "light", tokens: {} },
      { style: { setProperty: (n, v) => set.set(n, v) }, setAttribute: (n, v) => attributes.set(n, v) },
    );
    expect(set.get("--flare-color-bg-primary")).toBe(LIGHT_THEME_VARIABLES["--flare-color-bg-primary"]);
    expect(set.get("color-scheme")).toBe("light");
    expect(attributes.get("data-flare-theme")).toBe("light");
  });
});
