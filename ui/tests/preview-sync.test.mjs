// Run with `npm --prefix ui test` (Node 22.18 or newer reads the TypeScript file directly).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { NO_CONTENT, syncPreview } from '../src/preview-sync.ts';

function steps(overrides = {}) {
  const log = [];
  return {
    log,
    run: () =>
      syncPreview({
        read: async () => (log.push('read'), 'content'),
        apply: async (c) => void log.push(`apply ${c}`),
        shown: (c) => void log.push(`shown ${c}`),
        load: () => void log.push('load'),
        ...overrides,
      }),
  };
}

test('the editor content is taken over before the preview is loaded', async () => {
  const { log, run } = steps();
  assert.equal(await run(), null);
  assert.deepEqual(log, ['read', 'apply content', 'shown content', 'load']);
});

for (const step of ['read', 'apply']) {
  test(`a failing ${step} is reported and the preview loads what is there`, async () => {
    const { log, run } = steps({
      [step]: async () => {
        throw new Error('disk full');
      },
    });
    assert.equal(await run(), 'disk full');
    assert.equal(log.at(-1), 'load');
    assert.ok(!log.some((l) => l.startsWith('shown')));
  });
}

test('a document without a content type is not an error', async () => {
  const { log, run } = steps({
    read: async () => {
      throw new Error(NO_CONTENT);
    },
  });
  assert.equal(await run(), null);
  assert.deepEqual(log, ['load']);
});

test('the editor bridge answers with the same words', () => {
  const bridge = new URL('../../crates/h5p-core/src/server/editor_bridge.js', import.meta.url);
  assert.ok(readFileSync(bridge, 'utf8').includes(`'${NO_CONTENT}'`));
});
