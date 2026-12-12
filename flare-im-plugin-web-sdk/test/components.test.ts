// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { ELEMENT_TAGS, formatAmount, initials } from "../src/components";

describe("components", () => {
  it("defines every element", () => {
    for (const tag of ELEMENT_TAGS) expect(customElements.get(tag)).toBeDefined();
  });

  it("formats minor units exactly", () => {
    expect(formatAmount("12345", { scale: 2, locale: "en-US" })).toBe("123.45");
    expect(formatAmount("-5", { scale: 2, locale: "en-US" })).toBe("-0.05");
    expect(formatAmount("100", { scale: 0, locale: "en-US" })).toBe("100");
    expect(formatAmount("12345", { scale: 2, locale: "en-US", currency: "USD" })).toBe("$123.45");
    expect(formatAmount("abc")).toBe("");
  });

  it("makes initials", () => {
    expect(initials("Ada Lovelace")).toBe("AL");
    expect(initials("ada")).toBe("AD");
    expect(initials("张三")).toBe("张");
    expect(initials("")).toBe("");
  });

  it("shows a people.resolve data: image avatar and initials for any other data: address", () => {
    const avatar = document.createElement("flare-avatar");
    avatar.setAttribute("name", "Ada Lovelace");
    avatar.setAttribute("src", "data:image/png;base64,iVBORw0K");
    document.body.append(avatar);
    expect(avatar.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,iVBORw0K");
    avatar.setAttribute("src", "data:text/html,<b>x</b>");
    expect(avatar.querySelector("img")).toBeNull();
    expect(avatar.textContent).toBe("AL");
  });

  it("swallows clicks on a disabled button", () => {
    const button = document.createElement("flare-button");
    button.setAttribute("disabled", "");
    document.body.append(button);
    const click = vi.fn();
    button.addEventListener("click", click);
    button.click();
    expect(click).not.toHaveBeenCalled();
    expect(button.getAttribute("aria-disabled")).toBe("true");
    button.removeAttribute("disabled");
    button.click();
    expect(click).toHaveBeenCalledTimes(1);
  });

  it("renders text without parsing HTML", () => {
    const row = document.createElement("flare-list-row");
    row.setAttribute("title", "<img src=x onerror=alert(1)>");
    document.body.append(row);
    expect(row.querySelector("img")).toBeNull();
    expect(row.textContent).toContain("<img");
  });

  it("fires change from the segmented control", () => {
    const control = document.createElement("flare-segmented") as HTMLElement & { options: unknown };
    control.options = [
      { value: "week", label: "Week" },
      { value: "month", label: "Month" },
    ];
    document.body.append(control);
    const change = vi.fn();
    control.addEventListener("change", (e) => change((e as CustomEvent).detail.value));
    (control.querySelectorAll("button")[1] as HTMLButtonElement).click();
    expect(change).toHaveBeenCalledWith("month");
    expect(control.getAttribute("value")).toBe("month");
  });
});
