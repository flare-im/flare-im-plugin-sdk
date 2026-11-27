import { FlareElement, define, el } from "./base";

/** `<flare-skeleton rows="3" avatar>`: placeholder rows while data loads. */
export class FlareSkeletonElement extends FlareElement {
  static observedAttributes = ["rows", "avatar"];

  protected render(): void {
    this.setAttribute("aria-busy", "true");
    this.setAttribute("aria-hidden", "true");
    const rows = Math.min(12, Math.max(1, Number.parseInt(this.getAttribute("rows") ?? "3", 10) || 3));
    const avatar = this.flag("avatar");
    const children: Node[] = [];
    for (let i = 0; i < rows; i++) {
      const row = el("span", "flare-skeleton__row");
      if (avatar) row.append(el("span", "flare-skeleton__avatar"));
      const lines = el("span", "flare-skeleton__lines");
      lines.append(el("span", "flare-skeleton__line"), el("span", "flare-skeleton__line flare-skeleton__line--short"));
      row.append(lines);
      children.push(row);
    }
    this.replaceChildren(...children);
  }
}

define("flare-skeleton", FlareSkeletonElement);
