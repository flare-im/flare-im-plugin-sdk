import { FlareElement, define } from "./base";

const SIGNS = ["auto", "always", "never"] as const;
const TONES = ["neutral", "positive", "negative", "signed"] as const;

/**
 * An amount given in minor units (`value="12345" scale="2"` is 123.45), formatted for the
 * locale. Integer arithmetic on the digits, so large amounts do not lose cents.
 */
export function formatAmount(
  minor: string,
  options: { currency?: string; scale?: number; locale?: string; sign?: (typeof SIGNS)[number] } = {},
): string {
  const scale = Math.min(6, Math.max(0, options.scale ?? 2));
  const match = /^(-?)(\d{1,30})$/.exec(minor.trim());
  if (!match) return "";
  const negative = match[1] === "-" && /[1-9]/.test(match[2]);
  const digits = match[2].replace(/^0+(?=\d)/, "").padStart(scale + 1, "0");
  const whole = digits.slice(0, digits.length - scale);
  const fraction = digits.slice(digits.length - scale);
  const signDisplay = options.sign === "always" ? "exceptZero" : options.sign === "never" ? "never" : "auto";
  const currency = options.currency && /^[A-Z]{3}$/.test(options.currency) ? options.currency : undefined;
  try {
    const format = new Intl.NumberFormat(options.locale, {
      style: currency ? "currency" : "decimal",
      currency,
      minimumFractionDigits: scale,
      maximumFractionDigits: scale,
      signDisplay,
    });
    // Intl formats strings of digits exactly where supported; fall back to a number.
    const text = `${negative ? "-" : ""}${whole}${scale ? `.${fraction}` : ""}`;
    return format.format(text as unknown as number);
  } catch {
    return `${negative ? "-" : ""}${whole}${scale ? `.${fraction}` : ""}`;
  }
}

/** `<flare-amount value="12345" scale="2" currency="CNY" locale="zh-CN" sign="auto|always|never" tone="neutral|positive|negative|signed">` */
export class FlareAmountElement extends FlareElement {
  static observedAttributes = ["value", "scale", "currency", "locale", "sign", "tone"];

  protected render(): void {
    const value = this.getAttribute("value") ?? "0";
    const scale = Number.parseInt(this.getAttribute("scale") ?? "2", 10);
    const locale = this.text("locale") ?? document.documentElement.lang ?? undefined;
    this.textContent = formatAmount(value, {
      currency: this.text("currency") ?? undefined,
      scale: Number.isFinite(scale) ? scale : 2,
      locale: locale || undefined,
      sign: this.oneOf("sign", SIGNS, "auto"),
    });
    const tone = this.oneOf("tone", TONES, "neutral");
    const negative = value.trim().startsWith("-") && /[1-9]/.test(value);
    this.dataset.tone = tone === "signed" ? (negative ? "negative" : "positive") : tone;
  }
}

define("flare-amount", FlareAmountElement);
