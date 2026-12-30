// Run with `npm --prefix ui test` (Node 22.18 or newer reads the TypeScript file directly).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { LivePreview } from '../src/live-preview.ts';

function setup(first) {
  const state = { content: first, shown: [], fail: false };
  const live = new LivePreview(
    async () => {
      if (state.fail) throw new Error('Select a content type first');
      return structuredClone(state.content);
    },
    async (content) => {
      state.shown.push(content);
    }
  );
  return { state, live };
}

test('a change without any event is shown once it is stable', async () => {
  const { state, live } = setup({ slides: [{ page: 1, hotspots: [] }] });
  live.shown(state.content);
  await live.tick();
  await live.tick();
  assert.equal(state.shown.length, 0);

  state.content = { slides: [{ page: 1, hotspots: [{ x: 50, y: 50 }] }] };
  await live.tick();
  assert.equal(state.shown.length, 0, 'waits for the next look');
  await live.tick();
  await live.tick();
  assert.deepEqual(state.shown, [state.content]);
});

test('waits while the content keeps changing', async () => {
  const { state, live } = setup({ n: 0 });
  live.shown(state.content);
  for (let n = 1; n <= 4; n++) {
    state.content = { n };
    await live.tick();
  }
  assert.equal(state.shown.length, 0);
  await live.tick();
  assert.deepEqual(state.shown, [{ n: 4 }]);
});

test('after a new document the first stable content counts as shown', async () => {
  const { state, live } = setup({ n: 1 });
  live.shown({ n: 0 });
  live.reset();
  state.fail = true;
  await live.tick();
  state.fail = false;
  await live.tick();
  await live.tick();
  await live.tick();
  assert.equal(state.shown.length, 0);
  state.content = { n: 2 };
  await live.tick();
  await live.tick();
  assert.deepEqual(state.shown, [{ n: 2 }]);
});

test('nothing is shown during a save, and a save waits for a running refresh', async () => {
  let finish;
  const log = [];
  const content = { n: 1 };
  const live = new LivePreview(
    async () => ({ ...content }),
    () => {
      log.push('refresh starts');
      return new Promise((resolve) => {
        finish = () => {
          log.push('refresh ends');
          resolve();
        };
      });
    }
  );
  live.shown({ n: 0 });
  await live.tick();
  const running = live.tick();
  await new Promise((r) => setTimeout(r));
  const save = live.exclusive(async () => {
    log.push('save');
    content.n = 2;
    await live.tick();
    await live.tick();
  });
  await new Promise((r) => setTimeout(r));
  finish();
  await running;
  await save;
  assert.deepEqual(log, ['refresh starts', 'refresh ends', 'save']);
});

test('the hidden editor keeps its layout', () => {
  // WebKit leaves a scrolled editor blank after `display: none`.
  const css = readFileSync(new URL('../src/styles.css', import.meta.url), 'utf8');
  const rule = css.match(/\.workspace\.mode-preview \.pane-editor \{([^}]*)\}/)[1];
  assert.doesNotMatch(rule, /display:\s*none/);
  assert.match(rule, /visibility:\s*hidden/);
});
