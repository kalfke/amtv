import test from 'node:test';
import assert from 'node:assert/strict';
import { best, bestsByCombo, combo, diff, lapTime, place, search, tone, withLap, without } from '../laps.js';

const lap = (id, more) => ({ id, recorded_at: +id, track: 'Imola', layout: 'GP', car: 'GT3', class: 'GT3', driver: 'Ana', session: 'Race', time: 100, valid: true, pit: false, imported: false, ...more });

test('lapTime shows minutes, seconds and milliseconds', () => {
  assert.equal(lapTime(63.644), '1:03.644');
  assert.equal(lapTime(9.5), '0:09.500');
  assert.equal(lapTime(59.9996), '1:00.000'); // not 0:60.000
  for (const none of [0, -1, NaN, undefined]) assert.equal(lapTime(none), '–:––.–––');
});

test('diff and tone show a loss and a gain', () => {
  assert.deepEqual([diff(0.1234), diff(-0.5, 1), tone(0.1), tone(-0.1), tone(0), tone(NaN)], ['+0.123', '−0.5', 'loss', 'gain', '', '']);
});

test('place accepts an absent layout or track', () => {
  assert.equal(place({ track: 'Imola', layout: '' }), 'Imola');
  assert.equal(place({}), 'Unknown track');
});

test('best ignores invalid, pit and imported laps', () => {
  const laps = [lap('1'), lap('2', { time: 99 }), lap('3', { time: 90, valid: false }), lap('4', { time: 91, pit: true }), lap('5', { time: 92, imported: true })];
  assert.equal(best(laps).id, '2');
  assert.equal(best([laps[2]]), null);
});

test('bestsByCombo keeps cars and tracks apart', () => {
  const laps = [lap('1'), lap('2', { time: 98 }), lap('3', { car: 'F1', time: 80 }), lap('4', { track: 'Spa', valid: false })];
  const bests = bestsByCombo(laps);
  assert.equal(bests.size, 2);
  assert.equal(bests.get(combo(laps[0])).id, '2');
});

test('without removes a lap also after the list was loaded again', () => {
  const old = lap('1'), again = [lap('1'), lap('2')];
  assert.deepEqual(without(again, old.id).map((m) => m.id), ['2']);
});

test('withLap keeps the order and does not make duplicates', () => {
  const laps = withLap(withLap([lap('1'), lap('3')], lap('2')), lap('2'));
  assert.deepEqual(laps.map((m) => m.id), ['1', '2', '3']);
});

test('search uses all filters together', () => {
  const laps = [lap('1'), lap('2', { car: 'F1' }), lap('3', { driver: 'Bo', session: 'Practice' })];
  const ids = (f) => search(laps, f).map((m) => m.id).join();
  assert.equal(ids({}), '1,2,3');
  assert.equal(ids({ car: 'GT3', session: 'Race' }), '1');
  assert.equal(ids({ text: 'BO' }), '3');
  assert.equal(ids({ track: 'Imola · GP', text: 'f1' }), '2');
});
