// Shared pieces of the components. They render in the light DOM and are styled by
// components.css, a stylesheet file: the bundle CSP allows styles from the bundle origin only,
// so neither `<style>` in a shadow root nor inline style blocks would apply. Text is always set
// with `textContent`, never parsed as HTML.

export type Constructor = CustomElementConstructor;

/** Defines an element unless the page already did (a second SDK copy, hot reload). */
export function define(name: string, element: Constructor): void {
  const registry = (globalThis as { customElements?: CustomElementRegistry }).customElements;
  if (registry && !registry.get(name)) registry.define(name, element);
}

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string | null,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

const SVG = "http://www.w3.org/2000/svg";

/** A 24×24 stroke icon from path data, drawn with `currentColor`. */
export function icon(paths: readonly string[], className = "flare-icon"): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", className);
  for (const d of paths) {
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    svg.appendChild(path);
  }
  return svg;
}

// Lucide outlines, as the kit uses (ISC license).
export const ICONS = {
  chevronRight: ["m9 18 6-6-6-6"],
  inbox: [
    "M22 12h-6l-2 3h-4l-2-3H2",
    "M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z",
  ],
  search: ["m21 21-4.34-4.34", "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16z"],
  error: ["M12 8v4", "M12 16h.01", "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z"],
  offline: ["M12 20h.01", "M8.5 16.43a5 5 0 0 1 7 0", "M2 8.82a15 15 0 0 1 4.17-2.65", "M10.66 5c4.01-.36 8.14.9 11.34 3.76", "M16.85 11.25a10 10 0 0 1 2.22 1.68", "M5 13a10 10 0 0 1 5.24-2.76", "m2 2 20 20"],
} as const;

export type IconName = keyof typeof ICONS;

/** Base class: renders on connect and on every observed attribute change. */
export abstract class FlareElement extends HTMLElement {
  private rendered = false;

  connectedCallback(): void {
    this.rendered = true;
    this.render();
  }

  attributeChangedCallback(): void {
    if (this.rendered) this.render();
  }

  protected abstract render(): void;

  protected text(name: string): string | null {
    const value = this.getAttribute(name);
    return value === null || value === "" ? null : value;
  }

  protected flag(name: string): boolean {
    const value = this.getAttribute(name);
    return value !== null && value !== "false";
  }

  protected oneOf<T extends string>(name: string, allowed: readonly T[], fallback: T): T {
    const value = this.getAttribute(name) as T | null;
    return value !== null && allowed.includes(value) ? value : fallback;
  }
}
