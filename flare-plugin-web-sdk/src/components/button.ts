import { FlareElement, define } from "./base";

const VARIANTS = ["primary", "secondary", "danger", "text"] as const;
const SIZES = ["sm", "md", "lg"] as const;

/**
 * `<flare-button variant="primary|secondary|danger|text" size="sm|md|lg" disabled loading block>Label</flare-button>`
 *
 * The element itself is the button (role, focus, Enter and Space), so a framework can render
 * its label as children. A disabled or loading button swallows clicks.
 */
export class FlareButtonElement extends FlareElement {
  static observedAttributes = ["variant", "size", "disabled", "loading"];

  constructor() {
    super();
    this.addEventListener("click", (event) => {
      if (this.inactive) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    }, { capture: true });
    this.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      if (!this.inactive) this.click();
    });
  }

  get inactive(): boolean {
    return this.flag("disabled") || this.flag("loading");
  }

  protected render(): void {
    this.setAttribute("role", "button");
    this.dataset.variant = this.oneOf("variant", VARIANTS, "secondary");
    this.dataset.size = this.oneOf("size", SIZES, "md");
    const inactive = this.inactive;
    this.setAttribute("aria-disabled", String(inactive));
    this.setAttribute("aria-busy", String(this.flag("loading")));
    this.tabIndex = inactive ? -1 : 0;
  }
}

define("flare-button", FlareButtonElement);
