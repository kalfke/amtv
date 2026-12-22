// Functions for lap lists. They do not use the page, so that Node can test them.

export function lapTime(t) {
  if (!(t > 0)) return '–:––.–––';
  const ms = Math.round(t * 1000);
  return `${Math.floor(ms / 60000)}:${((ms % 60000) / 1000).toFixed(3).padStart(6, '0')}`;
}
export const diff = (v, d = 3) => (v >= 0 ? '+' : '−') + Math.abs(v).toFixed(d);
export const tone = (v) => (v > 0 ? 'loss' : v < 0 ? 'gain' : '');
export const place = (m) => [m.track, m.layout].filter(Boolean).join(' · ') || 'Unknown track';
export const combo = (m) => [m.track, m.layout, m.car].join('|');
export const sameTrack = (a, b) => a.track === b.track && a.layout === b.layout;
export const clean = (m) => m.valid && !m.pit;

// The best clean lap of the user. Imported laps do not count.
export function best(list) {
  return list.filter((m) => clean(m) && !m.imported).reduce((a, b) => (!a || b.time < a.time ? b : a), null);
}
export function bestsByCombo(laps) {
  const map = new Map();
  for (const m of laps) {
    const b = map.get(combo(m));
    if (clean(m) && !m.imported && (!b || m.time < b.time)) map.set(combo(m), m);
  }
  return map;
}

// The page can load the list again, so compare ids and not objects.
export const without = (laps, id) => laps.filter((m) => m.id !== id);
// Oldest first.
export const withLap = (laps, lap) => [...without(laps, lap.id), lap].sort((a, b) => a.recorded_at - b.recorded_at);

export const filters = { track: place, car: (m) => m.car, session: (m) => m.session };
export function search(laps, filter) {
  const text = (filter.text || '').toLowerCase();
  return laps.filter((m) => Object.entries(filters).every(([k, get]) => !filter[k] || get(m) === filter[k])
    && `${place(m)} ${m.car} ${m.class} ${m.driver}`.toLowerCase().includes(text));
}
