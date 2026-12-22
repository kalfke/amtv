// Lap data and canvas drawing. All charts use the lap distance as the X axis.

export const units = {
  get mph() { return localStorage.units === 'mph'; },
  set mph(on) { localStorage.units = on ? 'mph' : 'kmh'; },
  speed(kmh) { return this.mph ? kmh * 0.621371 : kmh; },
  get name() { return this.mph ? 'mph' : 'km/h'; },
};

const signed = (d) => (v) => (v >= 0 ? '+' : '−') + Math.abs(v).toFixed(d);
const fixed = (d) => (v) => v.toFixed(d);
const wheel = ['fl', 'fr', 'rl', 'rr'];

// range: fixed limits. Without it, the chart uses the limits of the data.
export const CHANNELS = [
  { id: 'delta', name: 'DELTA', color: '#B57FFF', unit: 's', fmt: signed(3), zero: true, needsRef: true, on: true },
  { id: 'speed', name: 'SPEED', color: '#7DD3FC', get unit() { return units.name; }, fmt: (v) => units.speed(v).toFixed(0), on: true },
  { id: 'throttle', name: 'THROTTLE', color: '#5CE1A8', unit: '%', fmt: fixed(0), range: [0, 100], on: true },
  { id: 'brake', name: 'BRAKE', color: '#FF8A92', unit: '%', fmt: fixed(0), range: [0, 100], on: true },
  { id: 'steer', name: 'STEER', color: '#F0A830', unit: '%', fmt: signed(0), zero: true, on: true },
  { id: 'gear', name: 'GEAR', color: '#C7CCD4', unit: '', fmt: (v) => (v < 0 ? 'R' : v === 0 ? 'N' : String(v)), step: true, on: true },
  { id: 'rpm', name: 'RPM', color: '#7DD3FC', unit: 'rpm', fmt: fixed(0) },
  { id: 'lat_g', name: 'LATERAL G', color: '#F0A830', unit: 'g', fmt: signed(2), zero: true },
  { id: 'long_g', name: 'LONG. G', color: '#5CE1A8', unit: 'g', fmt: signed(2), zero: true },
  { id: 'clutch', name: 'CLUTCH', color: '#C7CCD4', unit: '%', fmt: fixed(0), range: [0, 100] },
  { id: 'fuel', name: 'FUEL', color: '#B57FFF', unit: 'l', fmt: fixed(1) },
  ...wheel.map((w) => ({ id: 'tyre_' + w, name: `TYRE ${w.toUpperCase()}`, color: '#F0A830', unit: '°C', fmt: fixed(0) })),
  ...wheel.map((w) => ({ id: 'brake_' + w, name: `DISC ${w.toUpperCase()}`, color: '#FF8A92', unit: '°C', fmt: fixed(0) })),
];

// Index of the last value that is not more than v.
function find(a, v) {
  let lo = 0, hi = a.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (a[mid] <= v) lo = mid; else hi = mid - 1;
  }
  return lo;
}

function lerp(xs, ys, x) {
  if (!xs.length) return NaN;
  const i = find(xs, x), j = Math.min(i + 1, xs.length - 1);
  const gap = xs[j] - xs[i];
  return gap > 0 && x > xs[i] ? ys[i] + (ys[j] - ys[i]) * Math.min(1, (x - xs[i]) / gap) : ys[i];
}

export class Trace {
  constructor(lap) {
    this.meta = lap.meta;
    this.ch = lap.channels;
    this.length = lap.meta.track_length;
    const { dist, time } = this.ch;
    // Add the start line and the finish line, so that the delta at the end is the full lap time difference.
    this.lineD = [0, ...dist, this.length];
    this.lineT = [0, ...time, lap.meta.time];
  }
  at(id, d) { return id === 'gear' ? this.ch.gear[find(this.ch.dist, d)] : lerp(this.ch.dist, this.ch[id], d); }
  timeAt(d) { return lerp(this.lineD, this.lineT, d); }
  distAt(t) { return lerp(this.lineT, this.lineD, t); }
  compare(ref) {
    this.ref = ref;
    if (ref) this.ch.delta = this.ch.dist.map((d, i) => this.ch.time[i] - ref.timeAt(d));
    else delete this.ch.delta;
  }
}

// Finds corners: the points where the speed is lowest between 2 clear increases.
export function corners(trace) {
  const { speed, dist } = trace.ch;
  const found = [];
  let low = 0, high = 0, falling = false;
  for (let i = 1; i < speed.length; i++) {
    if (falling) {
      if (speed[i] < speed[low]) low = i;
      else if (speed[i] > speed[low] + 8) { found.push(low); falling = false; high = i; }
    } else if (speed[i] > speed[high]) high = i;
    else if (speed[i] < speed[high] - 8) { falling = true; low = i; }
  }
  return found.map((i, k) => ({
    number: k + 1,
    apex: dist[i],
    from: k ? (dist[found[k - 1]] + dist[i]) / 2 : 0,
    to: k + 1 < found.length ? (dist[i] + dist[found[k + 1]]) / 2 : trace.length,
  }));
}

// The map must not be a mirror image. A positive steering value is a right turn.
// Compare the steering with the turn direction on the screen. Returns -1 if the map needs a flip.
export function orientation({ x, z, steer }) {
  let sum = 0;
  for (let i = 10; i + 10 < x.length; i += 5) {
    sum += ((x[i] - x[i - 10]) * (z[i + 10] - z[i]) - (z[i] - z[i - 10]) * (x[i + 10] - x[i])) * steer[i];
  }
  return sum < 0 ? -1 : 1;
}

function prepare(canvas) {
  const w = canvas.clientWidth, h = canvas.clientHeight, r = devicePixelRatio || 1;
  if (canvas.width !== Math.round(w * r) || canvas.height !== Math.round(h * r)) {
    canvas.width = Math.round(w * r);
    canvas.height = Math.round(h * r);
  }
  const g = canvas.getContext('2d');
  g.setTransform(r, 0, 0, r, 0, 0);
  g.clearRect(0, 0, w, h);
  return [g, w, h];
}

// A stack of channel charts with a shared cursor and a shared zoom.
export class Stack {
  constructor(host, { onCursor } = {}) {
    this.host = host;
    this.onCursor = onCursor;
    this.rows = [];
    this.lap = this.ref = null;
    this.cursor = 0;
    this.view = [0, 1];
    this.resize = new ResizeObserver(() => this.draw());
  }

  setChannels(ids) {
    this.resize.disconnect();
    this.host.replaceChildren();
    this.rows = CHANNELS.filter((c) => ids.includes(c.id)).map((c) => {
      const row = document.createElement('div');
      row.className = 'chan';
      row.innerHTML = '<div class="info"><div class="name"><i></i><span></span></div><div class="val"></div><div class="cmp"></div></div><canvas></canvas>';
      row.querySelector('i').style.background = c.color;
      row.querySelector('span').textContent = c.name;
      const canvas = row.querySelector('canvas');
      canvas.setAttribute('role', 'img');
      canvas.setAttribute('aria-label', `${c.name} by lap distance`);
      this.attach(canvas);
      this.resize.observe(canvas);
      this.host.append(row);
      return { c, canvas, val: row.querySelector('.val'), cmp: row.querySelector('.cmp') };
    });
    this.draw();
  }

  setLaps(lap, ref) {
    const keep = this.lap?.length === lap?.length;
    this.lap = lap;
    this.ref = ref;
    if (!keep) this.view = [0, lap?.length || 1];
    this.draw();
  }

  attach(canvas) {
    const dist = (e) => {
      const b = canvas.getBoundingClientRect();
      const part = Math.min(1, Math.max(0, (e.clientX - b.left) / b.width));
      return this.view[0] + part * (this.view[1] - this.view[0]);
    };
    let start = null;
    canvas.onpointerdown = (e) => { start = dist(e); canvas.setPointerCapture(e.pointerId); };
    canvas.onpointermove = (e) => {
      const d = dist(e);
      if (start !== null) this.select = [Math.min(start, d), Math.max(start, d)];
      this.onCursor?.(d);
    };
    canvas.onpointerup = () => {
      const s = this.select;
      start = this.select = null;
      if (s && s[1] - s[0] > 20) this.zoom(s); else this.draw();
    };
    canvas.onpointercancel = () => { start = this.select = null; this.draw(); };
    canvas.ondblclick = () => this.zoom(null);
    canvas.addEventListener('wheel', (e) => {
      if (!e.ctrlKey && !e.shiftKey) return;
      e.preventDefault();
      const d = dist(e), k = (e.deltaY || e.deltaX) > 0 ? 1.25 : 0.8;
      this.zoom([d - (d - this.view[0]) * k, d + (this.view[1] - d) * k]);
    }, { passive: false });
  }

  zoom(range) {
    const max = this.lap?.length || 1;
    this.view = range && range[1] - range[0] >= 20 ? [Math.max(0, range[0]), Math.min(max, range[1])] : range ? this.view : [0, max];
    this.onZoom?.(this.view[0] > 0 || this.view[1] < max);
    this.draw();
  }

  setCursor(d) { this.cursor = d; this.draw(); }

  // Many events can occur in 1 frame. Draw only 1 time.
  draw() {
    if (this.queued) return;
    this.queued = requestAnimationFrame(() => {
      this.queued = 0;
      for (const row of this.rows) this.drawRow(row);
    });
  }

  drawRow({ c, canvas, val, cmp }) {
    const [g, w, h] = prepare(canvas);
    const ys = this.lap?.ch[c.id];
    if (!ys?.length) { val.textContent = '–'; cmp.textContent = ''; return; }
    const refYs = c.id === 'delta' ? null : this.ref?.ch[c.id];
    let lo = Infinity, hi = -Infinity;
    for (const v of ys) { if (v < lo) lo = v; if (v > hi) hi = v; }
    const dataLo = lo, dataHi = hi;
    if (c.range) [lo, hi] = c.range;
    else {
      if (refYs) for (const v of refYs) { if (v < lo) lo = v; if (v > hi) hi = v; }
      if (c.zero) { hi = Math.max(Math.abs(lo), Math.abs(hi), 0.05); lo = -hi; }
      if (hi === lo) hi = lo + 1;
    }
    const pad = 5, [x0, x1] = this.view;
    const X = (d) => ((d - x0) / (x1 - x0)) * w;
    const Y = (v) => h - pad - ((v - lo) / (hi - lo)) * (h - 2 * pad);

    if (c.zero) { g.fillStyle = '#1d2430'; g.fillRect(0, Math.round(Y(0)), w, 1); }
    const path = (xs, vs) => {
      g.beginPath();
      const from = find(xs, x0), to = Math.min(xs.length - 1, find(xs, x1) + 1);
      for (let i = from; i <= to; i++) {
        if (c.step && i > from) g.lineTo(X(xs[i]), Y(vs[i - 1]));
        g.lineTo(X(xs[i]), Y(vs[i]));
      }
      return [X(xs[from]), X(xs[to])];
    };
    g.lineJoin = 'round';
    if (refYs) {
      path(this.ref.ch.dist, refYs);
      g.strokeStyle = '#9AA3AF'; g.lineWidth = 1.3; g.setLineDash([5, 3]); g.stroke(); g.setLineDash([]);
    }
    const [left, right] = path(this.lap.ch.dist, ys);
    g.strokeStyle = c.color; g.lineWidth = 2; g.stroke();
    if (!c.zero && !c.step) {
      g.lineTo(right, h); g.lineTo(left, h); g.closePath();
      const fill = g.createLinearGradient(0, 0, 0, h);
      fill.addColorStop(0, c.color + '2e'); fill.addColorStop(1, c.color + '05');
      g.fillStyle = fill; g.fill();
    }
    if (this.select) { g.fillStyle = 'rgba(255,255,255,.12)'; g.fillRect(X(this.select[0]), 0, X(this.select[1]) - X(this.select[0]), h); }

    const now = this.lap.at(c.id, this.cursor);
    if (this.cursor >= x0 && this.cursor <= x1) {
      const x = X(this.cursor);
      g.fillStyle = 'rgba(255,255,255,.45)'; g.fillRect(x - 0.75, 0, 1.5, h);
      g.beginPath(); g.arc(x, Y(now), 4, 0, 7); g.fillStyle = c.color; g.fill();
      g.strokeStyle = '#010306'; g.lineWidth = 2; g.stroke();
    }
    val.innerHTML = `${c.fmt(now)} <small>${c.unit}</small>`;
    cmp.textContent = refYs?.length ? `ref ${c.fmt(this.ref.at(c.id, this.cursor))}` : `▲ ${c.fmt(dataHi)}  ▼ ${c.fmt(dataLo)}`;
  }
}

export class TrackMap {
  constructor(canvas, { onPick } = {}) {
    this.canvas = canvas;
    this.mode = 'inputs';
    new ResizeObserver(() => this.draw()).observe(canvas);
    if (onPick) canvas.onpointerdown = (e) => {
      if (!this.lap || !this.project) return;
      const b = canvas.getBoundingClientRect(), { x, z, dist } = this.lap.ch;
      let best = Infinity, at = 0;
      for (let i = 0; i < x.length; i++) {
        const [px, py] = this.project(x[i], z[i]);
        const d = Math.hypot(px - e.clientX + b.left, py - e.clientY + b.top);
        if (d < best) { best = d; at = i; }
      }
      if (best < 40) onPick(dist[at]);
    };
  }

  setLap(lap, corners = []) {
    this.lap = lap;
    this.corners = corners;
    this.flip = lap ? orientation(lap.ch) : 1;
    this.draw();
  }

  // car: a position [x, z]. Without it, the map shows the car at the cursor.
  setCursor(d, car) { this.cursor = d; this.car = car; this.draw(); }

  draw() {
    if (this.queued) return;
    this.queued = requestAnimationFrame(() => { this.queued = 0; this.paint(); });
  }

  paint() {
    const [g, w, h] = prepare(this.canvas);
    if (!this.lap?.ch.x.length || !w || !h) return;
    const { x, z, dist, throttle, brake } = this.lap.ch, delta = this.lap.ch.delta;
    let x0 = Infinity, x1 = -Infinity, z0 = Infinity, z1 = -Infinity;
    for (let i = 0; i < x.length; i++) {
      x0 = Math.min(x0, x[i]); x1 = Math.max(x1, x[i]);
      z0 = Math.min(z0, z[i]); z1 = Math.max(z1, z[i]);
    }
    const pad = 28, k = Math.min((w - 2 * pad) / (x1 - x0 || 1), (h - 2 * pad) / (z1 - z0 || 1));
    const P = this.project = (a, b) => [w / 2 + (a - (x0 + x1) / 2) * k, h / 2 + (b - (z0 + z1) / 2) * k * this.flip];

    g.lineCap = g.lineJoin = 'round';
    const line = (from, to, color, width) => {
      g.beginPath();
      for (let i = from; i <= to; i++) g.lineTo(...P(x[i], z[i]));
      g.strokeStyle = color; g.lineWidth = width; g.stroke();
    };
    line(0, x.length - 1, '#1b222d', 10);
    // Brake and loss are also wider, so that the colour is not the only difference.
    const style = (i) => {
      if (this.mode === 'delta' && delta) {
        const j = Math.min(i + 15, delta.length - 1), change = delta[j] - delta[Math.max(0, i - 15)];
        return change > 0.012 ? ['#FF5560', 6] : change < -0.012 ? ['#7DD3FC', 3] : ['#565E6B', 3];
      }
      return brake[i] > 5 ? ['#FF5560', 6] : throttle[i] > 20 ? ['#5CE1A8', 3] : ['#8A929E', 3];
    };
    for (let i = 0; i < x.length - 1;) {
      const s = style(i);
      let j = i + 1;
      while (j < x.length - 1 && style(j)[0] === s[0]) j++;
      line(i, j, ...s);
      i = j;
    }
    const middle = P((x0 + x1) / 2, (z0 + z1) / 2);
    g.font = '600 11px "JetBrains Mono", monospace'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillStyle = '#C7CCD4';
    for (const c of this.corners || []) {
      const i = find(dist, c.apex), [px, py] = P(x[i], z[i]);
      const len = Math.hypot(px - middle[0], py - middle[1]) || 1;
      g.fillText(c.number, px + ((px - middle[0]) / len) * 16, py + ((py - middle[1]) / len) * 16);
    }
    const [sx, sy] = P(x[0], z[0]);
    g.fillStyle = '#F1F3F6'; g.fillRect(sx - 1.5, sy - 8, 3, 16);
    if (this.cursor !== undefined) {
      const [cx, cy] = P(...(this.car || [this.lap.at('x', this.cursor), this.lap.at('z', this.cursor)]));
      g.beginPath(); g.arc(cx, cy, 6.5, 0, 7); g.fillStyle = '#fff'; g.fill();
      g.strokeStyle = '#E11D27'; g.lineWidth = 3; g.stroke();
    }
  }
}
