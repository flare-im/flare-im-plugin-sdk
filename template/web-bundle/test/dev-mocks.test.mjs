// Unit tests run with `npm test` (vitest); `flare-plugin test` runs them with the type check.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import mocks from "../dev-mocks.mjs";

const bundle = JSON.parse(readFileSync(new URL("../bundle.json", import.meta.url), "utf8"));

describe("the mock host", () => {
  it("answers every operation the bundle declares", () => {
    expect(Object.keys(mocks.http ?? {})).toEqual(expect.arrayContaining(bundle.operations));
  });
});
