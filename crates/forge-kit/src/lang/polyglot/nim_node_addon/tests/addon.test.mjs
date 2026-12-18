// The addon's tests, in JavaScript: node --test tests/addon.test.mjs
// (after building it).
import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const addon = createRequire(import.meta.url)('../index.js');

test('wordCount counts whitespace-separated words', () => {
  assert.equal(addon.wordCount('one two  three'), 3);
  assert.equal(addon.wordCount('  \t\n'), 0);
  assert.equal(addon.wordCount('naïve café'), 2);
});

test('wordCount wants a string', () => {
  assert.throws(() => addon.wordCount(42), TypeError);
  assert.throws(() => addon.wordCount(), TypeError);
});

test('checksum is FNV-1a of the bytes', () => {
  assert.equal(addon.checksum(''), 0x811c9dc5);
  assert.equal(addon.checksum('abc'), 0x1a47e90b);
  // A Buffer and a Uint8Array are read in place; a string as UTF-8.
  assert.equal(addon.checksum(Buffer.from('abc')), 0x1a47e90b);
  assert.equal(addon.checksum(new Uint8Array([0x61, 0x62, 0x63])), 0x1a47e90b);
  assert.equal(addon.checksum('é'), addon.checksum(Buffer.from('é', 'utf8')));
});

test('checksum of a view sees only its bytes', () => {
  const view = Buffer.from('xxabcxx').subarray(2, 5);
  assert.equal(addon.checksum(view), 0x1a47e90b);
});

test('checksum wants bytes or a string', () => {
  assert.throws(() => addon.checksum(12), TypeError);
  assert.throws(() => addon.checksum(new Float64Array(2)), TypeError);
});

test('stats', () => {
  assert.deepEqual(addon.stats([1, 2, 3, 6]), { count: 4, mean: 3, min: 1, max: 6 });
  assert.deepEqual(addon.stats([-2.5]), { count: 1, mean: -2.5, min: -2.5, max: -2.5 });
});

test('stats of an empty array throws', () => {
  assert.throws(() => addon.stats([]), { name: 'Error', message: 'stats of an empty array' });
});

test('stats wants an array of numbers', () => {
  assert.throws(() => addon.stats('1, 2'), TypeError);
  assert.throws(() => addon.stats([1, 'two']), TypeError);
});

test('Counter', () => {
  const counter = new addon.Counter(5);
  assert.equal(counter.value, 5);
  assert.equal(counter.increment(), 6);
  assert.equal(counter.increment(), 7);
  counter.reset();
  assert.equal(counter.value, 5);
  assert.equal(new addon.Counter().value, 0);
  const byTen = new addon.Counter(0, 10);
  byTen.increment();
  assert.equal(byTen.increment(), 20);
  assert.ok(counter instanceof addon.Counter);
});

test('Counter errors', () => {
  assert.throws(() => new addon.Counter(0, 0), RangeError);
  assert.throws(() => new addon.Counter('a'), TypeError);
  assert.throws(() => addon.Counter(), TypeError);
  // A method called on something that is not a Counter.
  assert.throws(() => addon.Counter.prototype.increment.call({}), Error);
});

test('many Counters are freed by the garbage collector', () => {
  for (let i = 0; i < 100000; i++) new addon.Counter(i).increment();
  if (globalThis.gc) globalThis.gc();
});
