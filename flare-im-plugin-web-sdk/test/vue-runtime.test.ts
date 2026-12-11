import { createApp } from "vue";
import { describe, expect, it, vi } from "vitest";
import { FLARE_HOST_CHROME, createFlare } from "../src/vue/runtime";

function client(presentation: string, methods: string[]) {
  const setTitle = vi.fn(() => Promise.resolve());
  const fake = { context: { presentation, methods, theme: { mode: "light" }, locale: "zh-CN" }, ui: { setTitle }, on: () => () => {} };
  return { fake: fake as unknown as Parameters<typeof createFlare>[0], setTitle };
}

function provided(presentation: string, methods: string[]) {
  const { fake, setTitle } = client(presentation, methods);
  const app = createApp({});
  app.use(createFlare(fake));
  return { chrome: app._context.provides[FLARE_HOST_CHROME as symbol] as { setTitle(title: string): void } | undefined, setTitle };
}

describe("host chrome", () => {
  it("is the host's bar on a page opening and sends each new title once", () => {
    const { chrome, setTitle } = provided("page", ["ui.setTitle"]);
    chrome!.setTitle(" 零钱 ");
    chrome!.setTitle("零钱");
    chrome!.setTitle("");
    chrome!.setTitle("账单");
    expect(setTitle.mock.calls).toEqual([["零钱"], ["账单"]]);
  });

  it("keeps the bar without sending titles the host does not take", () => {
    const { chrome, setTitle } = provided("page", []);
    chrome!.setTitle("零钱");
    expect(setTitle).not.toHaveBeenCalled();
  });

  it("is absent in sheets, where the bundle frames itself", () => {
    expect(provided("detail", ["ui.setTitle"]).chrome).toBeUndefined();
    expect(provided("composerForm", ["ui.setTitle"]).chrome).toBeUndefined();
  });
});
