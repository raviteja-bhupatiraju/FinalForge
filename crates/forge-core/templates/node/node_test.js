// The addon's tests: `npm run build`, then `npm test` (node --test).
import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const addon = createRequire(import.meta.url)('../index.js');

test('add', () => {
  assert.equal(addon.add(2, 3), 5);
});

test('wordCount', () => {
  assert.equal(addon.wordCount('one two  three'), 3);
});

test('stats', () => {
  assert.deepEqual(addon.stats([1, 2, 3, 6]), { count: 4, mean: 3, min: 1, max: 6 });
});

test('stats of an empty array throws', () => {
  assert.throws(() => addon.stats([]), /empty/);
});

test('Counter', () => {
  const counter = new addon.Counter(5);
  assert.equal(counter.increment(), 6);
  assert.equal(counter.value, 6);
  assert.equal(new addon.Counter().value, 0);
});
