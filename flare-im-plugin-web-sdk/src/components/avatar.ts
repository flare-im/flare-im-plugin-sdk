import { FlareElement, define, el } from "./base";

const SIZES = ["sm", "md", "lg"] as const;
const TINTS = ["blue", "purple", "pink", "green", "amber", "slate"] as const;
// Bundle files, `data:` images (people.resolve) and `blob:` (media.read): what the CSP lets load.
const IMAGE = /^(blob:|data:image\/|\.{0,2}\/|[a-z0-9._-]+\/)/;

/** The tint a name always gets. */
export function avatarTint(name: string): (typeof TINTS)[number] {
  let hash = 0;
  for (const char of name) hash = (hash * 31 + (char.codePointAt(0) ?? 0)) >>> 0;
  return TINTS[hash % TINTS.length];
}

/** Up to two letters: the first of each of the first two words, or the first two characters. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "";
  if (words.length === 1) return [...words[0]].slice(0, /^[\x00-\x7f]+$/.test(words[0]) ? 2 : 1).join("").toUpperCase();
  return words.slice(0, 2).map((w) => [...w][0]).join("").toUpperCase();
}

/** `<flare-avatar src="data:image/…" name="Ada Lovelace" size="sm|md|lg">` */
export class FlareAvatarElement extends FlareElement {
  static observedAttributes = ["src", "name", "size"];

  protected render(): void {
    const name = this.text("name") ?? "";
    const src = this.text("src");
    this.dataset.size = this.oneOf("size", SIZES, "md");
    this.dataset.tint = avatarTint(name);
    this.setAttribute("role", "img");
    this.setAttribute("aria-label", name);
    if (src && IMAGE.test(src)) {
      const img = el("img", "flare-avatar__image");
      img.alt = "";
      img.src = src;
      img.addEventListener("error", () => this.replaceChildren(el("span", "flare-avatar__initials", initials(name))), { once: true });
      this.replaceChildren(img);
    } else {
      this.replaceChildren(el("span", "flare-avatar__initials", initials(name)));
    }
  }
}

define("flare-avatar", FlareAvatarElement);
