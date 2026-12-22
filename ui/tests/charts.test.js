import test from 'node:test';
import assert from 'node:assert/strict';

globalThis.localStorage = {};
const { CHANNELS, Trace, corners, orientation, units } = await import('../charts.js');

// A lap of 1000 m with a sample each 10 m and a constant speed in m/s.
function trace(speed, more = {}) {
  const dist = Array.from({ length: 100 }, (_, i) => i * 10 + 5);
  const channels = { dist, time: dist.map((d) => d / speed), speed: dist.map(() => speed * 3.6), gear: dist.map((d) => (d < 500 ? 2 : 3)), ...more };
  return new Trace({ meta: { track_length: 1000, time: 1000 / speed }, channels });
}
const near = (a, b, e = 1e-6) => assert.ok(Math.abs(a - b) < e, `${a} is not near ${b}`);

test('Trace changes between time and distance', () => {
  const t = trace(50);
  near(t.timeAt(500), 10);
  near(t.distAt(10), 500);
  assert.deepEqual([t.timeAt(0), t.timeAt(1000), t.distAt(999)], [0, 20, 1000]);
});

test('Trace interpolates values, but not the gear', () => {
  const t = trace(50, { speed: Array.from({ length: 100 }, (_, i) => i) });
  near(t.at('speed', 10), 0.5);
  assert.equal(t.at('gear', 499), 2);
  assert.equal(t.at('speed', -5), 0);
  assert.equal(t.at('speed', 5000), 99);
});

test('compare gives the time loss at each distance', () => {
  const slow = trace(40), fast = trace(50);
  slow.compare(fast);
  near(slow.at('delta', 505), 505 / 40 - 505 / 50);
  assert.ok(slow.ch.delta.every((v) => v > 0));
  slow.compare(null);
  assert.equal(slow.ch.delta, undefined);
});

test('corners finds each speed minimum and covers the full lap', () => {
  const speed = Array.from({ length: 100 }, (_, i) => 150 + 50 * Math.cos((i / 100) * Math.PI * 6) + (i % 2)); // 3 corners and noise
  const found = corners(trace(50, { speed }));
  assert.deepEqual(found.map((c) => c.number), [1, 2, 3]);
  [167, 500, 833].forEach((d, i) => near(found[i].apex, d, 25));
  assert.equal(found[0].from, 0);
  assert.equal(found[1].from, found[0].to);
  assert.equal(found[2].to, 1000);
});

test('corners finds nothing at a constant speed', () => assert.deepEqual(corners(trace(50)), []));

test('orientation flips a map that is a mirror image', () => {
  const angle = Array.from({ length: 200 }, (_, i) => i / 32);
  const x = angle.map(Math.cos), z = angle.map(Math.sin);
  // On the screen, Y goes down. Thus this circle is a right turn.
  assert.equal(orientation({ x, z, steer: angle.map(() => 20) }), 1);
  assert.equal(orientation({ x, z, steer: angle.map(() => -20) }), -1);
  assert.equal(orientation({ x: [], z: [], steer: [] }), 1);
});

test('channels have a unique id and show readable values', () => {
  assert.equal(new Set(CHANNELS.map((c) => c.id)).size, CHANNELS.length);
  const show = (id, v) => CHANNELS.find((c) => c.id === id).fmt(v);
  assert.deepEqual([show('gear', -1), show('gear', 0), show('gear', 4), show('steer', -12)], ['R', 'N', '4', '−12']);
});

test('units change the speed and the name', () => {
  assert.equal(CHANNELS.find((c) => c.id === 'speed').fmt(100), '100');
  units.mph = true;
  assert.equal(CHANNELS.find((c) => c.id === 'speed').fmt(100), '62');
  assert.equal(units.name, 'mph');
  units.mph = false;
});
