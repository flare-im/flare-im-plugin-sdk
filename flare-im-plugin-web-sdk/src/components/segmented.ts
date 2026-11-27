import { FlareElement, define, el } from "./base";

export interface SegmentOption {
  value: string;
  label: string;
  disabled?: boolean;
}

function parseOptions(text: string | null): SegmentOption[] {
  if (!text) return [];
  try {
    const parsed = JSON.parse(text);
    return Array.isArray(parsed)
      ? parsed.filter((o) => o && typeof o.value === "string").map((o) => ({ value: o.value, label: String(o.label ?? o.value), disabled: Boolean(o.disabled) }))
      : [];
  } catch {
    return [];
  }
}

/**
 * `<flare-segmented value="week" options='[{"value":"week","label":"Week"}]'>`, or set the
 * `options` property. Fires `change` with `detail.value`; arrow keys move the selection.
 */
export class FlareSegmentedElement extends FlareElement {
  static observedAttributes = ["value", "options", "disabled"];
  private list: SegmentOption[] | null = null;

  get options(): SegmentOption[] {
    return this.list ?? parseOptions(this.getAttribute("options"));
  }
  set options(value: SegmentOption[]) {
    this.list = Array.isArray(value) ? value : [];
    if (this.isConnected) this.render();
  }

  get value(): string {
    return this.getAttribute("value") ?? this.options[0]?.value ?? "";
  }
  set value(value: string) {
    this.setAttribute("value", value);
  }

  private select(value: string) {
    if (value === this.value) return;
    this.setAttribute("value", value);
    this.dispatchEvent(new CustomEvent("change", { detail: { value }, bubbles: true }));
  }

  protected render(): void {
    this.setAttribute("role", "radiogroup");
    const disabled = this.flag("disabled");
    const options = this.options;
    const current = this.value;
    const buttons = options.map((option, index) => {
      const button = el("button", "flare-segmented__item", option.label);
      button.type = "button";
      button.setAttribute("role", "radio");
      const checked = option.value === current;
      button.setAttribute("aria-checked", String(checked));
      button.tabIndex = checked ? 0 : -1;
      button.disabled = disabled || Boolean(option.disabled);
      button.addEventListener("click", () => this.select(option.value));
      button.addEventListener("keydown", (event) => {
        const step = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
        if (!step) return;
        event.preventDefault();
        for (let i = 1; i <= options.length; i++) {
          const next = options[(index + step * i + options.length * i) % options.length];
          if (!next.disabled) {
            this.select(next.value);
            (this.querySelector('[aria-checked="true"]') as HTMLElement | null)?.focus();
            break;
          }
        }
      });
      return button;
    });
    this.replaceChildren(...buttons);
  }
}

define("flare-segmented", FlareSegmentedElement);
