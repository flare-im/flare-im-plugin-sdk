import { FlareElement, ICONS, define, el, icon } from "./base";

/**
 * `<flare-list-row title="…" subtitle="…" meta="…" avatar-src avatar-name chevron interactive>`
 *
 * Renders its own content from attributes. `interactive` makes it focusable and lets Enter
 * click it; listen to `click`.
 */
export class FlareListRowElement extends FlareElement {
  static observedAttributes = ["title", "subtitle", "meta", "avatar-src", "avatar-name", "chevron", "interactive"];

  constructor() {
    super();
    this.addEventListener("keydown", (event) => {
      if (this.flag("interactive") && (event.key === "Enter" || event.key === " ")) {
        event.preventDefault();
        this.click();
      }
    });
  }

  protected render(): void {
    const interactive = this.flag("interactive");
    if (interactive) {
      this.setAttribute("role", "button");
      this.tabIndex = 0;
    } else {
      this.removeAttribute("role");
      this.removeAttribute("tabindex");
    }
    const parts: Node[] = [];
    const avatarName = this.text("avatar-name");
    const avatarSrc = this.text("avatar-src");
    if (avatarName || avatarSrc) {
      const avatar = document.createElement("flare-avatar");
      if (avatarName) avatar.setAttribute("name", avatarName);
      if (avatarSrc) avatar.setAttribute("src", avatarSrc);
      avatar.setAttribute("size", "md");
      parts.push(avatar);
    }
    const body = el("span", "flare-list-row__body");
    body.append(el("span", "flare-list-row__title", this.text("title") ?? ""));
    const subtitle = this.text("subtitle");
    if (subtitle) body.append(el("span", "flare-list-row__subtitle", subtitle));
    parts.push(body);
    const meta = this.text("meta");
    if (meta) parts.push(el("span", "flare-list-row__meta", meta));
    if (this.flag("chevron")) parts.push(icon(ICONS.chevronRight, "flare-icon flare-list-row__chevron"));
    this.replaceChildren(...parts);
  }
}

define("flare-list-row", FlareListRowElement);
