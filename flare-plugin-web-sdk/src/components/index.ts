// Framework-free components styled only with kit tokens (D-12). Importing this module defines
// the elements and pulls in the token and component stylesheets (emitted as files by Vite).
import "../theme.gen.css";
import "./components.css";

export { FlareAmountElement, formatAmount } from "./amount";
export { FlareAvatarElement, avatarTint, initials } from "./avatar";
export { FlareButtonElement } from "./button";
export { FlareEmptyStateElement } from "./empty-state";
export { FlareListRowElement } from "./list-row";
export { FlareSegmentedElement, type SegmentOption } from "./segmented";
export { FlareSkeletonElement } from "./skeleton";
export { FlareTagElement, TAG_TONES } from "./tag";
export { define } from "./base";

/** Every element this module defines. */
export const ELEMENT_TAGS = [
  "flare-amount",
  "flare-avatar",
  "flare-button",
  "flare-empty-state",
  "flare-list-row",
  "flare-segmented",
  "flare-skeleton",
  "flare-tag",
] as const;
