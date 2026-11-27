import { FlareElement, define } from "./base";

export const TAG_TONES = ["neutral", "primary", "success", "warning", "error", "info"] as const;

/** `<flare-tag tone="neutral|primary|success|warning|error|info">Label</flare-tag>` */
export class FlareTagElement extends FlareElement {
  static observedAttributes = ["tone"];

  protected render(): void {
    this.dataset.tone = this.oneOf("tone", TAG_TONES, "neutral");
  }
}

define("flare-tag", FlareTagElement);
