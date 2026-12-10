import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { mockHttp } from '../dev-host/http.mjs';

const vectors = JSON.parse(readFileSync(new URL(
  '../../flare-im-plugin-protocol/tests/fixtures/http-host-input.json', import.meta.url,
), 'utf8'));

test('the browser host matches the protocol HTTP input vectors', async () => {
  const operation = 'example.tasks.update';
  for (const { params, input, error } of vectors.cases) {
    const answer = await mockHttp(
      params, 'command', 'en-US', 'none', [{ ...vectors.binding, operation }], [],
      { [operation]: (matched) => matched },
    );
    if (error) expect(answer).toMatchObject({ error: { code: error } });
    else expect(answer).toEqual({ result: { body: input, status: 200 } });
  }
});
