// Run with `npm --prefix ui test` (Node 22.18 or newer reads the TypeScript file directly).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { baselineAfterReading } from '../src/baseline.ts';

test('what the editor tidies up while it is read does not count as an edit', () => {
  assert.equal(baselineAfterReading('opened', { before: 'opened', after: 'tidied' }), 'tidied');
});

test('an edit made before the reading still counts', () => {
  assert.equal(baselineAfterReading('opened', { before: 'edited', after: 'tidied' }), 'opened');
});

test('without a baseline or without snapshots nothing changes', () => {
  assert.equal(baselineAfterReading(null, { before: 'opened', after: 'tidied' }), null);
  assert.equal(baselineAfterReading('opened', {}), 'opened');
  assert.equal(baselineAfterReading('opened', { before: 'opened' }), 'opened');
});
