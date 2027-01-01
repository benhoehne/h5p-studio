// Run with `npm --prefix ui test` (Node 22.18 or newer reads the TypeScript file directly).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { recoveredStatus, startStatus } from '../src/status.ts';

const failure = 'Could not open "broken.h5p": invalid Zip archive';

test('the start reports a file that could not be opened', () => {
  assert.deepEqual(startStatus(null, 12.4), { msg: 'Ready in 12 ms', kind: 'ok' });
  assert.deepEqual(startStatus(undefined, 12), { msg: 'Ready in 12 ms', kind: 'ok' });
  assert.deepEqual(startStatus(failure, 12), { msg: failure, kind: 'err' });
});

test('recovering a document keeps the reason visible', () => {
  assert.deepEqual(recoveredStatus('Lesson', null), { msg: 'Recovered "Lesson"', kind: 'ok' });
  assert.deepEqual(recoveredStatus('Lesson', failure), {
    msg: `Recovered "Lesson". ${failure}`,
    kind: 'err',
  });
});
