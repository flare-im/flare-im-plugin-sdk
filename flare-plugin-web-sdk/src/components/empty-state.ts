import { FlareElement, ICONS, type IconName, define, el, icon } from "./base";

const NAMES = Object.keys(ICONS) as IconName[];

/** `<flare-empty-state title="…" description="…" icon="inbox|search|error|offline|none">` */
export class FlareEmptyStateElement extends FlareElement {
  static observedAttributes = ["title", "description", "icon"];

  protected render(): void {
    this.setAttribute("role", "status");
    const parts: Node[] = [];
    const name = this.getAttribute("icon") ?? "inbox";
    if (name !== "none") {
      const known = (NAMES as string[]).includes(name) ? (name as IconName) : "inbox";
      parts.push(icon(ICONS[known], "flare-icon flare-empty-state__icon"));
    }
    parts.push(el("span", "flare-empty-state__title", this.text("title") ?? ""));
    const description = this.text("description");
    if (description) parts.push(el("span", "flare-empty-state__description", description));
    this.replaceChildren(...parts);
  }
}

define("flare-empty-state", FlareEmptyStateElement);
