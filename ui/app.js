import { CHANNELS, Stack, Trace, TrackMap, corners, units } from './charts.js';
import { best, bestsByCombo, combo, diff, filters, lapTime, place, sameTrack, search, tone, withLap, without } from './laps.js';

// ---------- helpers ----------
const $ = (id) => document.getElementById(id);

// Makes an element. Text always goes in as text, because names come from the network.
function h(tag, attrs, ...kids) {
  const [name, ...classes] = tag.split('.');
  const el = document.createElement(name || 'div');
  if (classes.length) el.className = classes.join(' ');
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k.startsWith('on')) el[k] = v;
    else if (v !== false && v != null) el.setAttribute(k, v === true ? '' : v);
  }
  el.append(...kids.flat().filter((x) => x != null && x !== false));
  return el;
}
function icon(name) {
  const paths = {
    home: 'M4 11l8-7 8 7v9h-5v-6H9v6H4z', live: 'M12 12l4-5M4 18a9 9 0 1 1 16 0', telemetry: 'M3 12h4l3-7 4 14 3-7h4',
    library: 'M4 5h16v14H4zM4 10h16M10 10v9', settings: 'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4',
  };
  const t = document.createElement('template');
  t.innerHTML = `<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="${paths[name]}"/></svg>`;
  return t.content.firstChild;
}
const when = (ms) => new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });

let toastTimer;
function toast(text) {
  $('toast').textContent = text;
  $('toast').classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('toast').classList.remove('on'), 3500);
}
async function api(path, options) {
  const r = await fetch('/api/' + path, options);
  if (!r.ok) throw new Error((await r.text()) || `The server returned status ${r.status}.`);
  return r.status === 204 ? null : r.json();
}

// ---------- shared state ----------
let laps = [];         // oldest first
let status = {};
let frame = null;
let page = {};         // the open page can have: onFrame, onLap, close
const cache = new Map();

async function loadLap(id) {
  if (!cache.has(id)) {
    if (cache.size > 12) cache.delete(cache.keys().next().value);
    cache.set(id, await api('laps/' + id));
  }
  const lap = cache.get(id);
  return new Trace({ meta: lap.meta, channels: { ...lap.channels } });
}

// ---------- parts ----------
function lapTable(list, { actions } = {}) {
  const pbs = bestsByCombo(laps);
  const open = (m) => { location.hash = `#/telemetry/${m.id}`; };
  return h('table', null,
    h('thead', null, h('tr', null, ...['Track', 'Car', 'Session'].map((t) => h('th', null, t)), h('th.n', null, 'Lap'), h('th.n', null, 'Time'), h('th', null, ''), h('th', null, 'Date'), actions && h('th', null, ''))),
    h('tbody', null, list.map((m) => h('tr.go', { tabindex: 0, onclick: () => open(m), onkeydown: (e) => { if (e.key === 'Enter' && e.target === e.currentTarget) open(m); } },
      h('td', null, place(m)), h('td', null, m.car), h('td', null, m.session), h('td.n', null, String(m.lap)), h('td.n', null, lapTime(m.time)),
      h('td', null, h('.row', null, pbs.get(combo(m)) === m && h('span.tag.pb', null, 'PB'), !m.valid && h('span.tag.bad', null, 'Invalid'), m.pit && h('span.tag', null, 'Pit'), m.imported && h('span.tag', null, m.driver ? `From ${m.driver}` : 'Imported'))),
      h('td.muted', null, when(m.recorded_at)), actions && h('td', { style: 'white-space:nowrap;text-align:right' }, actions(m))))));
}
function setupSteps() {
  return h('ol', null,
    h('li', null, 'In Automobilista 2, open ', h('b', null, 'Options → System'), '.'),
    h('li', null, 'Set ', h('b', null, 'UDP Frequency'), ' to a value from 1 to 3. The value 1 gives the most data.'),
    h('li', null, 'Set ', h('b', null, 'UDP Protocol Version'), ' to ', h('b', null, 'Project CARS 2'), '.'),
    h('li', null, `If this computer has a firewall, permit UDP port ${status.demo ? 5606 : status.udp_port ?? 5606}.`),
    h('li', null, 'Start this app before you go on track. Then the app gets the car name.'));
}
function empty(title, text) {
  return h('.empty', null, h('h2', null, title), h('p.sub', null, text), h('a.btn', { href: '#/settings' }, 'See the connection steps'));
}

// ---------- pages ----------
const pages = {
  home(root) {
    const draw = () => {
      const pbs = [...bestsByCombo(laps).values()].sort((a, b) => b.recorded_at - a.recorded_at);
      const last = laps.at(-1);
      const km = laps.filter((m) => !m.imported).reduce((s, m) => s + m.track_length, 0) / 1000;
      const tile = (name, value) => h('.card.tile', null, h('span.lbl', null, name), h('b', null, value));
      root.replaceChildren(h('.wrap', null,
        h('.row.spread', null,
          h('div', null, h('p.eyebrow', null, 'Automobilista 2'), h('h2', { style: 'font-size:46px;margin:8px 0' }, 'Find your next tenth.'),
            h('p.sub', null, 'The app records each lap. Compare a lap with your best lap to see where you lose time.')),
          h('.row', null, last && h('a.btn.cta', { href: `#/telemetry/${last.id}` }, 'Open the last lap'), h('a.btn', { href: '#/live' }, 'Live view'))),
        h('.tiles', null, tile('Laps', String(laps.length)), tile('Distance', units.mph ? `${(km * 0.621371).toFixed(0)} mi` : `${km.toFixed(0)} km`),
          tile('Tracks', String(new Set(laps.map(place)).size)), tile('Last lap', last ? lapTime(last.time) : '–')),
        h('.cols', null,
          h('.card', null, h('.row.spread', null, h('h3', null, 'Recent laps'), h('a.btn.small', { href: '#/library' }, 'All laps')),
            laps.length ? h('table', null, h('tbody', null, laps.slice(-8).reverse().map((m) => h('tr.go', { tabindex: 0, onclick: () => { location.hash = `#/telemetry/${m.id}`; }, onkeydown: (e) => { if (e.key === 'Enter') location.hash = `#/telemetry/${m.id}`; } },
              h('td', null, place(m), h('.muted', null, m.car)), h('td', null, !m.valid && h('span.tag.bad', null, 'Invalid')), h('td.n', null, lapTime(m.time))))))
              : h('p.muted', null, 'There are no laps. Drive 1 complete lap, from line to line.')),
          h('div', { style: 'display:grid;gap:16px' },
            h('.card', null, h('h3', null, 'Personal bests'), pbs.length ? h('table', null, h('tbody', null, pbs.slice(0, 6).map((m) => h('tr', null, h('td', null, place(m), h('.muted', null, m.car)), h('td.n', null, lapTime(m.time)))))) : h('p.muted', null, 'Your best valid laps will show here.')),
            !status.connected && h('.card', null, h('h3', null, 'Connect the game'), setupSteps())))));
    };
    draw();
    return { onLap: draw, onStatus: draw };
  },

  async telemetry(root, id, refId) {
    root.classList.add('fill');
    const meta = laps.find((m) => m.id === id) || laps.at(-1);
    if (!meta) { root.append(empty('No laps', 'Drive 1 complete lap. The app will then show it here.')); return {}; }
    const rivals = laps.filter((m) => m !== meta && sameTrack(m, meta)).sort((a, b) => a.time - b.time);
    // The default reference is the best lap with the same car. If this lap is the best, use the second best.
    const refMeta = refId === 'none' ? null : rivals.find((m) => m.id === refId) || best(rivals.filter((m) => m.car === meta.car));
    const [lap, ref] = await Promise.all([loadLap(meta.id), refMeta && loadLap(refMeta.id)]);
    lap.compare(ref);
    const turns = corners(ref || lap);

    const go = (a, b) => { location.hash = `#/telemetry/${a}${b ? '/' + b : ''}`; };
    const label = (m) => `${lapTime(m.time)} · lap ${m.lap} · ${when(m.recorded_at)}${m.valid ? '' : ' · invalid'}`;
    const groups = new Map(laps.map((m) => [combo(m), m]));  // newest lap of each combination
    const option = (m, text, on) => h('option', { value: m.id, selected: on }, text);
    const lapSelect = h('select', { 'aria-label': 'Lap', onchange: (e) => go(e.target.value, refId) });
    const refSelect = h('select', { 'aria-label': 'Reference lap', onchange: (e) => go(meta.id, e.target.value) });
    const fillSelects = () => {
      lapSelect.replaceChildren(...laps.filter((m) => combo(m) === combo(meta)).reverse().map((m) => option(m, label(m), m.id === meta.id)));
      refSelect.replaceChildren(h('option', { value: 'none', selected: !refMeta }, 'No reference'),
        ...laps.filter((m) => m.id !== meta.id && sameTrack(m, meta)).sort((a, b) => a.time - b.time)
          .map((m) => option(m, `${label(m)}${m.car === meta.car ? '' : ' · ' + m.car}${m.imported ? ' · ' + (m.driver || 'imported') : ''}`, m.id === refMeta?.id)));
    };
    fillSelects();

    let cursor = 0, playing = 0;
    const time = h('span.mono');
    const slider = h('input', { type: 'range', min: 0, max: lap.length, step: 'any', 'aria-label': 'Position in the lap', oninput: () => { stop(); setCursor(+slider.value); } });
    const play = h('button.btn', { onclick: () => (playing ? stop() : start()) }, 'Play');
    const setCursor = (d) => {
      cursor = Math.min(lap.length, Math.max(0, d));
      slider.value = cursor;
      slider.style.setProperty('--at', `${(cursor / lap.length) * 100}%`);
      time.textContent = `${lapTime(lap.timeAt(cursor) || 0.0001)} / ${lapTime(meta.time)} · ${cursor.toFixed(0)} m`;
      stack.setCursor(cursor);
      map.setCursor(cursor);
    };
    const stop = () => { cancelAnimationFrame(playing); playing = 0; play.textContent = 'Play'; };
    const start = () => {
      if (cursor >= lap.length) cursor = 0;
      let then = performance.now(), t = lap.timeAt(cursor);
      play.textContent = 'Pause';
      const step = (now) => {
        t += (now - then) / 1000; then = now;
        setCursor(lap.distAt(t));
        if (t >= meta.time) stop(); else playing = requestAnimationFrame(step);
      };
      playing = requestAnimationFrame(step);
    };

    const traces = h('div', { style: 'display:contents' });
    const reset = h('button.btn.small', { hidden: true, onclick: () => stack.zoom(null) }, 'Reset the zoom');
    const stack = new Stack(traces, { onCursor: (d) => { if (!playing) setCursor(d); } });
    stack.onZoom = (on) => { reset.hidden = !on; };
    const available = CHANNELS.filter((c) => ref || !c.needsRef);
    const chosen = new Set(JSON.parse(localStorage.channels || 'null') || CHANNELS.filter((c) => c.on).map((c) => c.id));
    const show = () => stack.setChannels(available.filter((c) => chosen.has(c.id)).map((c) => c.id));
    const chips = available.map((c) => h('button.chip', { 'aria-pressed': String(chosen.has(c.id)), onclick: (e) => {
      if (!chosen.delete(c.id)) chosen.add(c.id);
      e.currentTarget.setAttribute('aria-pressed', String(chosen.has(c.id)));
      localStorage.channels = JSON.stringify([...chosen]);
      show();
    } }, c.name));

    const canvas = h('canvas', { role: 'img', 'aria-label': 'Track map' });
    const map = new TrackMap(canvas, { onPick: (d) => { stop(); setCursor(d); } });
    const legend = h('span.muted', { style: 'letter-spacing:0;text-transform:none' });
    const setMode = (mode) => { map.mode = mode; legend.textContent = mode === 'delta' ? 'red: loss · blue: gain' : 'red: brake'; map.draw(); };

    const cornerRow = (c) => {
      const low = (t) => { let m = Infinity; t.ch.dist.forEach((d, i) => { if (d >= c.from && d <= c.to) m = Math.min(m, t.ch.speed[i]); }); return m; };
      const lost = ref && (lap.timeAt(c.to) - lap.timeAt(c.from)) - (ref.timeAt(c.to) - ref.timeAt(c.from));
      return h('tr.go', { tabindex: 0, onclick: () => { stop(); stack.zoom([c.from, c.to]); setCursor(c.apex); }, onkeydown: (e) => { if (e.key === 'Enter') e.currentTarget.click(); } },
        h('td', null, `Corner ${c.number}`), h('td.n', null, units.speed(low(lap)).toFixed(0)), ref && h('td.n.muted', null, units.speed(low(ref)).toFixed(0)), ref && h('td.n.' + (tone(lost) || 'x'), null, diff(lost)));
    };
    const sectorRow = (s, i) => h('tr', null, h('td', null, `Sector ${i + 1}`), h('td.n', null, s.toFixed(3)), ref && h('td.n.muted', null, ref.meta.sectors[i]?.toFixed(3) ?? '–'), ref && h('td.n.' + (tone(s - ref.meta.sectors[i]) || 'x'), null, ref.meta.sectors[i] ? diff(s - ref.meta.sectors[i]) : '–'));
    const heads = (a, b) => h('tr', null, h('th', null, a), h('th.n', null, b), ref && h('th.n', null, 'Ref'), ref && h('th.n', null, '±s'));

    root.append(h('.work', null,
      h('.row', null,
        h('select', { 'aria-label': 'Track and car', onchange: (e) => go(e.target.value) }, [...groups.values()].reverse().map((m) => option(m, `${place(m)} — ${m.car}`, combo(m) === combo(meta)))),
        lapSelect,
        h('span.muted', null, 'compared with'),
        refSelect,
        ref && h('span.mono.' + (tone(meta.time - refMeta.time) || 'x'), { style: 'font-weight:700;font-size:17px' }, `${diff(meta.time - refMeta.time)} s`)),
      h('.split', null,
        h('.side', null,
          h('.panel.map', null, h('.lbl', null, ref ? h('.chips', null, ...['inputs', 'delta'].map((m) => h('button.chip', { 'aria-pressed': String(m === 'inputs'), onclick: (e) => { for (const b of e.currentTarget.parentNode.children) b.setAttribute('aria-pressed', String(b === e.currentTarget)); setMode(m); } }, m === 'inputs' ? 'Pedals' : 'Time'))) : h('span', null, 'Track'), legend), canvas),
          h('.panel.scroll', null, h('table', null, h('thead', null, heads('Corner', `Min ${units.name}`)), h('tbody', null, turns.map(cornerRow)), meta.sectors.length > 0 && h('thead', null, heads('Sector', 'Time')), h('tbody', null, meta.sectors.map(sectorRow))))),
        h('.panel.traces', null,
          h('.tracehead', null, h('.chips', null, chips), h('.row', null, reset, ref && h('span.key', null, h('i'), 'This lap'), ref && h('span.key', null, h('i.ref'), 'Reference'))),
          traces)),
      h('.scrub', null, play, slider, time)));
    setMode('inputs');
    stack.setLaps(lap, ref);
    show();
    map.setLap(lap, turns);
    setCursor(0);
    const keys = (e) => {
      if (e.target.closest('select, input, button')) return;
      if (e.key === ' ') { e.preventDefault(); play.click(); }
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') { stop(); setCursor(cursor + (e.key === 'ArrowRight' ? 5 : -5)); }
    };
    addEventListener('keydown', keys);
    return { onLap: fillSelects, close: () => { stop(); removeEventListener('keydown', keys); } };
  },

  live(root) {
    root.classList.add('fill');
    const t = {}, text = (id, tag = 'b') => (t[id] = h(tag, null, '–'));
    const bar = (id, color) => h('.bar', null, (t[id] = h('i', { style: `background:${color}` })));
    const wheels = ['FL', 'FR', 'RL', 'RR'].map((w) => { const el = h('.wheel'); return { w, el }; });
    const traces = h('div', { style: 'display:contents' }), canvas = h('canvas', { role: 'img', 'aria-label': 'Track map with the car' });
    const refText = h('span.muted');
    root.append(h('.work', { style: 'grid-template-rows:auto minmax(0,1fr)' },
      h('.card.dash', null,
        (t.gear = h('.gear', null, 'N')),
        h('div', null, (t.speed = h('.big', null, '–')), h('.lbl', { style: 'margin:4px 0' }, (t.rpm = h('span', null, 'rpm'))), bar('rpmBar', 'var(--cyan)')),
        h('.times', null, h('div', null, h('span.lbl', null, 'Lap time'), text('time')), h('div', null, h('span.lbl', null, 'Delta to best'), text('delta')), h('div', null, h('span.lbl', null, 'Last'), text('last')), h('div', null, h('span.lbl', null, 'Session best'), text('best'))),
        h('.pedals', { style: 'width:210px' }, h('span.lbl', null, 'Thr'), bar('thr', 'var(--green)'), h('span.lbl', null, 'Brk'), bar('brk', 'var(--red-soft)'), h('span.lbl', null, 'Fuel'), text('fuel', 'span'))),
      h('.split', null,
        h('.side', { style: 'grid-template-rows:minmax(180px,1fr) auto' }, h('.panel.map', null, h('.lbl', null, h('span', null, 'Track')), canvas),
          h('.panel', null, h('.lbl', null, h('span', null, 'Tyre and brake')), h('.wheels', null, wheels.map((x) => x.el)))),
        h('.panel.traces', null, h('.tracehead', null, h('span.lbl', null, 'Current lap'), refText), traces))));
    const stack = new Stack(traces), map = new TrackMap(canvas);
    stack.setChannels(['delta', 'speed', 'throttle', 'brake', 'steer']);

    let lap = null, ref = null, key = null, number = null;
    const fresh = (f) => {
      const channels = Object.fromEntries(['time', 'dist', 'speed', 'throttle', 'brake', 'steer', 'x', 'z', ...(ref ? ['delta'] : [])].map((c) => [c, []]));
      lap = new Trace({ meta: { track_length: f.track_length, time: 0 }, channels });
      stack.setLaps(lap, ref);
      if (!ref) map.setLap(lap);
    };
    const loadRef = async (f) => {
      const mine = combo(f);
      // Do not compare with the best lap of the previous car or track.
      if (key !== mine) { key = mine; ref = lap = null; }
      const b = best(laps.filter((m) => combo(m) === mine));
      const loaded = b && await loadLap(b.id).catch(() => null);
      if (key !== mine || (ref && ref.meta.id === loaded?.meta.id)) return;
      ref = loaded;
      refText.textContent = ref ? `dashed: best lap ${lapTime(b.time)}` : 'There is no best lap for this car and track';
      if (ref) map.setLap(ref, corners(ref));
      // Keep the lap that is in progress.
      if (lap) { lap.compare(ref); stack.setLaps(lap, ref); }
    };
    const onFrame = (f) => {
      if (combo(f) !== key) loadRef(f);
      const now = lap?.ch.time.at(-1) ?? -1;
      if (!lap || f.lap !== number || f.time < now) { number = f.lap; fresh(f); }
      const running = f.time > 0 && f.playing;
      let delta = null;
      if (running && f.time > (lap.ch.time.at(-1) ?? -1) && f.dist >= (lap.ch.dist.at(-1) ?? 0)) {
        for (const c of ['time', 'dist', 'speed', 'throttle', 'brake', 'steer', 'x', 'z']) lap.ch[c].push(f[c]);
        if (ref) lap.ch.delta.push(f.time - ref.timeAt(f.dist));
        // Without a best lap, the map grows with the lap. Find its orientation again.
        else if (lap.ch.x.length % 30 === 0) map.setLap(lap);
      }
      if (ref) delta = lap.ch.delta.at(-1);
      stack.setCursor(f.dist);
      map.setCursor(f.dist, [f.x, f.z]);
      t.gear.textContent = f.gear < 0 ? 'R' : f.gear || 'N';
      t.speed.textContent = `${units.speed(f.speed).toFixed(0)} ${units.name}`;
      t.rpm.textContent = `${f.rpm} rpm`;
      t.rpmBar.style.transform = `scaleX(${Math.min(1, f.rpm / (f.max_rpm || 1))})`;
      t.thr.style.transform = `scaleX(${f.throttle / 100})`;
      t.brk.style.transform = `scaleX(${f.brake / 100})`;
      t.time.textContent = lapTime(f.time);
      t.time.className = f.valid ? '' : 'loss';
      t.last.textContent = lapTime(f.last);
      t.best.textContent = lapTime(f.best);
      t.delta.textContent = delta == null || !running ? '–' : diff(delta, 2);
      t.delta.className = delta == null ? '' : tone(delta);
      t.fuel.textContent = `${f.fuel.toFixed(1)} l`;
      wheels.forEach(({ w, el }, i) => el.replaceChildren(`${w} `, h('b', null, `${f.tyre_temp[i]}°`), h('div', null, `disc ${f.brake_temp[i]}° · wear ${(f.tyre_wear[i] * 100).toFixed(0)}%`)));
    };
    if (frame) onFrame(frame); else refText.textContent = 'Waiting for the game';
    return { onFrame, onLap: () => { if (frame) loadRef(frame); } };
  },

  library(root) {
    const filter = { track: '', car: '', session: '', text: '' };
    const count = h('p.sub'), body = h('.card', { style: 'padding:8px 10px;overflow-x:auto' }), selects = h('.row');
    const file = h('input', { type: 'file', accept: '.json,application/json', hidden: true, multiple: true, onchange: async () => {
      for (const f of file.files) {
        try {
          await api('laps', { method: 'POST', headers: { 'content-type': 'application/json' }, body: await f.text() });
          toast('The app imported the lap.');
        } catch (e) { toast(`${f.name}: ${e.message}`); }
      }
      file.value = '';
    } });
    const save = async (m) => {
      const blob = new Blob([JSON.stringify(await api('laps/' + m.id))], { type: 'application/json' });
      const a = h('a', { href: URL.createObjectURL(blob), download: `${m.track} ${m.car} ${lapTime(m.time)}.json`.replace(/[^\w.-]+/g, '-') });
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    };
    const remove = async (m) => {
      if (!confirm(`Delete lap ${m.lap}, ${lapTime(m.time)}? You cannot undo this.`)) return;
      try { await api('laps/' + m.id, { method: 'DELETE' }); } catch (e) { toast(e.message); return; }
      laps = without(laps, m.id);
      cache.delete(m.id);
      draw();
    };
    const stopRow = (f) => (e) => { e.stopPropagation(); f(); };
    const draw = () => {
      selects.replaceChildren(...Object.entries(filters).map(([k, get]) => h('select', { 'aria-label': k, onchange: (e) => { filter[k] = e.target.value; list(); } },
        h('option', { value: '' }, `All ${k}s`), [...new Set(laps.map(get))].sort().map((v) => h('option', { value: v, selected: filter[k] === v }, v)))));
      list();
    };
    const list = () => {
      const shown = search(laps, filter).reverse();
      // A best time has no meaning for a mix of tracks.
      const top = new Set(shown.map(place)).size === 1 && best(shown);
      count.textContent = `${shown.length} of ${laps.length} laps${top ? ` · best ${lapTime(top.time)}` : ''}`;
      body.replaceChildren(shown.length ? lapTable(shown.slice(0, 500), { actions: (m) => [h('button.btn.small', { onclick: stopRow(() => save(m).catch((e) => toast(e.message))) }, 'Export'), h('button.btn.small', { onclick: stopRow(() => remove(m)) }, 'Delete')] })
        : empty('No laps', 'No lap agrees with this filter.'), shown.length > 500 ? h('p.muted', { style: 'padding:10px' }, 'The table shows the 500 newest laps. Use a filter to find older laps.') : '');
    };
    const box = h('input', { type: 'search', placeholder: 'Search', 'aria-label': 'Search', oninput: () => { filter.text = box.value; list(); } });
    root.append(h('.wrap', null, h('.row.spread', null, h('div', null, h('p.eyebrow', null, 'Library'), h('h2', { style: 'margin:6px 0' }, 'Your laps'), count),
      h('.row', null, file, h('button.btn.cta', { onclick: () => file.click() }, 'Import a lap'))), h('.row', null, selects, box), body));
    draw();
    return { onLap: draw };
  },

  settings(root) {
    const kinds = ['Car data', 'Track', 'Drivers', 'Timing', 'Game state', 'Weather', 'Vehicle list', 'Lap times', 'Car names'];
    const info = h('.card');
    const draw = () => info.replaceChildren(h('h3', null, 'Connection'),
      h('p', null, status.connected ? `The app receives data from ${status.source}.` : `The app receives no data on UDP port ${status.udp_port}.`),
      h('table', { style: 'margin-top:10px' }, h('thead', null, h('tr', null, h('th', null, 'Packet type'), h('th.n', null, 'Received'))),
        h('tbody', null, kinds.map((k, i) => ![5, 6].includes(i) && h('tr', null, h('td', null, k), h('td.n', null, String(status.packets?.[i] ?? 0)))), h('tr', null, h('td', null, 'Not readable'), h('td.n', null, String(status.rejected ?? 0))))));
    const unit = (mph, name) => h('button.chip', { 'aria-pressed': String(units.mph === mph), onclick: () => { units.mph = mph; route(); } }, name);
    root.append(h('.wrap', null, h('div', null, h('p.eyebrow', null, 'Settings'), h('h2', { style: 'margin-top:6px' }, 'Connection and units')),
      h('.cols', null, h('div', { style: 'display:grid;gap:16px' }, h('.card', null, h('h3', null, 'Connect the game'), setupSteps()),
        h('.card', null, h('h3', null, 'Speed unit'), h('.chips', null, unit(false, 'km/h'), unit(true, 'mph'))),
        h('.card', null, h('h3', null, 'Lap folder'), h('p.mono', { style: 'overflow-wrap:anywhere' }, status.data_dir || ''))), info)));
    draw();
    return { onStatus: draw };
  },
};

// ---------- router and connection ----------
let routeId = 0;
async function route() {
  const mine = ++routeId;
  const [, name = 'home', ...args] = location.hash.split('/');
  const key = Object.hasOwn(pages, name) ? name : 'home';
  page.close?.();
  page = {};
  const root = $('page');
  root.className = '';
  root.replaceChildren();
  $('title').textContent = `AM Telemetry · ${key}`;
  document.title = `${key[0].toUpperCase()}${key.slice(1)} · AM Telemetry`;
  $('rail').replaceChildren(...Object.keys(pages).map((p) => h('a' + (p === key ? '.on' : ''), { href: `#/${p}`, 'aria-current': p === key && 'page' }, icon(p), p)));
  // Each page draws in its own element, so that a slow page cannot draw over a newer page.
  const host = h('div', { style: 'height:100%' });
  root.append(host);
  try {
    const opened = await pages[key](host, ...args);
    if (host.classList.contains('fill') && mine === routeId) { host.classList.remove('fill'); root.classList.add('fill'); }
    if (mine === routeId) page = opened; else opened.close?.();
  } catch (e) {
    if (mine === routeId) root.replaceChildren(h('.empty', null, h('h2', null, 'The page did not open'), h('p.sub', null, e.message)));
  }
}

function showStatus() {
  $('link').className = 'link' + (status.connected ? ' ok' : '');
  $('link').textContent = status.connected ? (status.demo ? 'Receiving the demo car' : 'Receiving Automobilista 2') : 'Standby · waiting for Automobilista 2';
  $('demo').hidden = !status.demo;
  $('now').textContent = status.connected && frame ? `${place(frame)} · ${frame.car} · lap ${frame.lap}` : `UDP ${status.udp_port ?? ''}`;
}
async function poll() {
  const was = status.connected;
  try {
    status = await api('status');
    showStatus();
  } catch {
    status = { ...status, connected: false };
    $('link').className = 'link';
    $('link').textContent = 'The app is not running';
  }
  if (was !== status.connected || location.hash === '#/settings') page.onStatus?.();
}
function connect() {
  const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/live`);
  ws.onmessage = (e) => {
    const { type, data } = JSON.parse(e.data);
    if (type === 'frame') { frame = data; page.onFrame?.(data); }
    if (type === 'lap' && !laps.some((m) => m.id === data.id)) {
      laps = withLap(laps, data);
      if (!data.imported) toast(`Lap ${data.lap}: ${lapTime(data.time)}${data.valid ? '' : ' (invalid)'}`);
      page.onLap?.(data);
    }
  };
  ws.onopen = async () => {
    // Laps can be new since the page loaded the list.
    const list = await api('laps').catch(() => laps);
    const known = new Set(laps.map((m) => m.id));
    const changed = list.length !== laps.length || list.some((m) => !known.has(m.id));
    laps = list;
    if (changed) page.onLap?.();
  };
  ws.onclose = () => setTimeout(connect, 2000);
}

await poll();
laps = await api('laps').catch(() => []);
connect();
setInterval(poll, 2000);
addEventListener('hashchange', route);
route();
