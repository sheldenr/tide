const _logs = [];
const _sampleDirs = [];
const _allTransforms = [];
const _channels = [];
let _cps = null;
const _origLog = console.log;
console.log = (...args) => {
  _logs.push(args.map(a => (typeof a === 'object' ? JSON.stringify(a) : String(a))).join(' '));
};

function __strudelChan(name, pat) {
  if (pat instanceof Pattern) {
    _channels.push(pat);
  } else if (pat !== undefined && pat !== null && pat !== false) {
    _channels.push(toPattern(pat));
  }
  return pat;
}

function samples(source, _base) {
  if (typeof source === 'string') {
    const trimmed = source.trim();
    if (
      !trimmed.startsWith('github:') &&
      !trimmed.startsWith('http://') &&
      !trimmed.startsWith('https://')
    ) {
      _sampleDirs.push(trimmed);
    }
  } else if (source && typeof source === 'object') {
    if (typeof _base === 'string' && !_base.startsWith('http') && !_base.startsWith('github:')) {
      _sampleDirs.push(_base);
    }
  }
}

function register(name, fn) {
  if (typeof name === 'string' && typeof fn === 'function') {
    Pattern.prototype[name] = function (...args) {
      return fn(...args, this);
    };
    if (!(name in globalThis)) {
      globalThis[name] = makePatFn(name);
    }
  }
}

function setGainCurve() {}
function hush() { return Pattern.empty(); }
function all(fn) {
  if (typeof fn === 'function') {
    _allTransforms.push(fn);
    return fn;
  }
  return (p) => p;
}
function slider(val = 0.5) { return Number(val); }
function sliderWithLabels(val = 0.5) { return Number(val); }

function irand(n) {
  const max = Math.max(1, Number(n) || 1);
  return new Pattern((cycle) => {
    const steps = 16;
    const out = [];
    for (let i = 0; i < steps; i++) {
      const v = Math.floor(Math.abs(Math.sin((cycle * steps + i + 1) * 12.9898) * 43758.5453) % max);
      out.push(new Hap(i / steps, (i + 1) / steps, v));
    }
    return out;
  });
}

function choose(...xs) {
  const flat = xs.flat();
  return new Pattern((cycle) => {
    if (flat.length === 0) return [];
    const idx = Math.floor(Math.abs(Math.sin((cycle + 1) * 78.233) * 43758.5453)) % flat.length;
    return [new Hap(0, 1, flat[idx])];
  });
}

function wchoose(...pairs) {
  const flat = pairs.flat().map(p => (Array.isArray(p) ? p[0] : p));
  return choose(...flat);
}

function choose2(...xs) { return choose(...xs); }
const chooseCycles = choose;
const randcat = choose;
const wrandcat = wchoose;
function brand() { return irand(2); }
function brandBy(prob = 0.5) {
  const p = Number(prob) || 0.5;
  return new Pattern((cycle) => {
    const steps = 16;
    const out = [];
    for (let i = 0; i < steps; i++) {
      const r = Math.abs(Math.sin((cycle * steps + i + 1) * 12.9898) * 43758.5453) % 1;
      out.push(new Hap(i / steps, (i + 1) / steps, r < p ? 1 : 0));
    }
    return out;
  });
}

function noteToMidi(s) {
  if (typeof s === 'number') return Number.isFinite(s) ? s : null;
  const str = String(s).trim().toLowerCase();
  const m = /^([a-g])([#sb]*)(-?\d*)$/.exec(str);
  if (!m) {
    const num = Number(str);
    return Number.isFinite(num) && str !== '' ? num : null;
  }
  const baseMap = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 };
  let acc = 0;
  for (const ch of m[2]) {
    if (ch === '#' || ch === 's') acc += 1;
    else if (ch === 'b') acc -= 1;
  }
  const oct = m[3] === '' ? 3 : parseInt(m[3], 10);
  return (oct + 1) * 12 + baseMap[m[1]] + acc;
}

function midiToFreq(midi) {
  return 440 * Math.pow(2, (midi - 69) / 12);
}

function noteToFreq(s) {
  const midi = noteToMidi(s);
  return midi !== null ? midiToFreq(midi) : null;
}

const SCALES = {
  'major': [0, 2, 4, 5, 7, 9, 11],
  'ionian': [0, 2, 4, 5, 7, 9, 11],
  'minor': [0, 2, 3, 5, 7, 8, 10],
  'aeolian': [0, 2, 3, 5, 7, 8, 10],
  'natural:minor': [0, 2, 3, 5, 7, 8, 10],
  'dorian': [0, 2, 3, 5, 7, 9, 10],
  'phrygian': [0, 1, 3, 5, 7, 8, 10],
  'lydian': [0, 2, 4, 6, 7, 9, 11],
  'mixolydian': [0, 2, 4, 5, 7, 9, 10],
  'locrian': [0, 1, 3, 5, 6, 8, 10],
  'minor:pentatonic': [0, 3, 5, 7, 10],
  'pentatonic:minor': [0, 3, 5, 7, 10],
  'major:pentatonic': [0, 2, 4, 7, 9],
  'pentatonic:major': [0, 2, 4, 7, 9],
  'pentatonic': [0, 2, 4, 7, 9],
  'harmonic:minor': [0, 2, 3, 5, 7, 8, 11],
  'melodic:minor': [0, 2, 3, 5, 7, 9, 11],
  'blues': [0, 3, 5, 6, 7, 10],
  'chromatic': [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
  'whole:tone': [0, 2, 4, 6, 8, 10],
  'wholetone': [0, 2, 4, 6, 8, 10],
  'hirajoshi': [0, 2, 3, 7, 8],
  'insen': [0, 1, 5, 7, 10],
  'iwato': [0, 1, 5, 6, 10],
  'kumoi': [0, 2, 3, 7, 9],
  'egyptian': [0, 2, 5, 7, 10],
  'bebop': [0, 2, 4, 5, 7, 9, 10, 11],
  'diminished': [0, 2, 3, 5, 6, 8, 9, 11],
  'whole:half': [0, 2, 3, 5, 6, 8, 9, 11],
};

function parseScaleSpec(spec) {
  const str = String(spec || 'c3:major').trim().toLowerCase().replace(/\s+/g, ':');
  const parts = str.split(':').filter(Boolean);
  let rootMidi = noteToMidi(parts[0] || 'c3');
  let scaleKey = parts.slice(1).join(':');
  if (rootMidi === null) {
    rootMidi = 48; // c3
    scaleKey = parts.join(':');
  }
  const intervals = SCALES[scaleKey] || SCALES[scaleKey.replace(/s$/, '')] || SCALES.major;
  return { rootMidi, intervals };
}

class Hap {
  constructor(start, end, val, ctx = {}, wholeStart = null, wholeEnd = null) {
    this.start = start;
    this.end = end;
    this.val = val;
    this.wholeStart = wholeStart !== null ? wholeStart : start;
    this.wholeEnd = wholeEnd !== null ? wholeEnd : end;
    this.ctx = {
      sound: ctx.sound ?? null,
      sampleIndex: ctx.sampleIndex ?? 0,
      freq: ctx.freq ?? null,
      gain: ctx.gain ?? 0.8,
      postgain: ctx.postgain ?? 1.0,
      pan: ctx.pan ?? 0.0,
      lpf: ctx.lpf ?? null,
      hpf: ctx.hpf ?? null,
      attack: ctx.attack ?? 0.005,
      decay: ctx.decay ?? 0.15,
      release: ctx.release ?? 0.1,
      begin: ctx.begin ?? 0.0,
      sampleEnd: ctx.sampleEnd ?? 1.0,
      speed: ctx.speed ?? 1.0,
    };
  }
  hasOnset() {
    return Math.abs(this.start - this.wholeStart) < 1e-6;
  }
  clone(patch = {}) {
    return new Hap(
      patch.start ?? this.start,
      patch.end ?? this.end,
      patch.val !== undefined ? patch.val : this.val,
      { ...this.ctx, ...(patch.ctx || {}) },
      patch.wholeStart !== undefined ? patch.wholeStart : this.wholeStart,
      patch.wholeEnd !== undefined ? patch.wholeEnd : this.wholeEnd
    );
  }
}

function isTruthyVal(val) {
  return val !== 0 && val !== '0' && val !== '~' && val !== '-' && val !== false && val !== null && val !== undefined && val !== '';
}

function evalArgAt(arg, cycle, t) {
  if (arg instanceof Pattern) {
    if (typeof arg._sampleAt === 'function') {
      return arg._sampleAt(cycle + t);
    }
    const haps = arg.query(cycle);
    const hit = haps.find(h => t >= h.start && t < h.end) || haps[0];
    return hit ? Number(hit.val) : 0;
  }
  if (typeof arg === 'string') {
    const num = Number(arg);
    if (Number.isFinite(num) && arg.trim() !== '') return num;
    const haps = toPattern(arg).query(cycle);
    const hit = haps.find(h => t >= h.start && t < h.end) || haps[0];
    return hit ? Number(hit.val) : 0;
  }
  return Number(arg);
}

function evalRawAt(arg, cycle, t) {
  if (arg instanceof Pattern) {
    if (typeof arg._sampleAt === 'function') {
      return arg._sampleAt(cycle + t);
    }
    const haps = arg.query(cycle);
    const hit = haps.find(h => t >= h.start && t < h.end) || haps[0];
    return hit ? hit.val : null;
  }
  return arg;
}

function bresenhamEuclid(k, n, offset = 0) {
  const pulses = Math.max(0, Math.floor(Number(k) || 0));
  const steps = Math.max(1, Math.floor(Number(n) || 1));
  const rot = Math.floor(Number(offset) || 0);
  const arr = [];
  for (let i = 0; i < steps; i++) {
    const cur = Math.floor((i * pulses) / steps);
    const nxt = Math.floor(((i + 1) * pulses) / steps);
    arr.push(nxt > cur || (pulses >= steps) ? 1 : 0);
  }
  if (pulses > 0 && pulses < steps) {
    // Rotate so index 0 is a hit (standard Euclidean starting on beat 1)
    const firstOne = arr.indexOf(1);
    if (firstOne > 0) {
      const shifted = arr.slice(firstOne).concat(arr.slice(0, firstOne));
      for (let i = 0; i < steps; i++) arr[i] = shifted[i];
    }
  }
  if (rot !== 0) {
    const r = ((rot % steps) + steps) % steps;
    return arr.slice(steps - r).concat(arr.slice(0, steps - r));
  }
  return arr;
}

class Pattern {
  constructor(queryFn) {
    this._query = queryFn;
  }
  query(cycle) {
    return this._query(cycle) || [];
  }
  static empty() {
    return new Pattern(() => []);
  }
  static pure(val, ctx = {}) {
    return new Pattern(() => [new Hap(0, 1, val, ctx)]);
  }
  static signal(fn) {
    const p = new Pattern((cycle) => {
      const steps = 16;
      const out = [];
      for (let i = 0; i < steps; i++) {
        const t = cycle + (i + 0.5) / steps;
        out.push(new Hap(i / steps, (i + 1) / steps, fn(t)));
      }
      return out;
    });
    p._sampleAt = fn;
    return p;
  }
  range(min, max) {
    const lo = Number(min) || 0;
    const hi = Number(max) || 1;
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => lo + fn(t) * (hi - lo));
    }
    return this.fmap((v) => lo + Number(v) * (hi - lo));
  }
  rangex(min, max) {
    const lo = Math.max(0.0001, Number(min) || 1);
    const hi = Math.max(0.0001, Number(max) || 1);
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => lo * Math.pow(hi / lo, fn(t)));
    }
    return this.fmap((v) => lo * Math.pow(hi / lo, Number(v)));
  }
  segment(n) {
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return new Pattern((cycle) => {
        const steps = Math.max(1, Math.floor(evalArgAt(n, cycle, 0) || 1));
        const out = [];
        for (let i = 0; i < steps; i++) {
          out.push(new Hap(i / steps, (i + 1) / steps, fn(cycle + i / steps)));
        }
        return out;
      });
    }
    return new Pattern((cycle) => {
      const steps = Math.max(1, Math.floor(evalArgAt(n, cycle, 0) || 1));
      const src = this.query(cycle);
      const out = [];
      for (let i = 0; i < steps; i++) {
        const s0 = i / steps;
        const s1 = (i + 1) / steps;
        const mid = (s0 + s1) * 0.5;
        for (const h of src) {
          if (h.start <= mid + 1e-9 && h.end > mid - 1e-9) {
            out.push(h.clone({ start: s0, end: s1, wholeStart: s0, wholeEnd: s1 }));
          }
        }
      }
      return out;
    });
  }
  seg(n) { return this.segment(n); }
  add(x) { return this._binOp(x, (a, b) => a + b); }
  sub(x) { return this._binOp(x, (a, b) => a - b); }
  mul(x) { return this._binOp(x, (a, b) => a * b); }
  div(x) { return this._binOp(x, (a, b) => (b === 0 ? a : a / b)); }
  _binOp(x, op) {
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => op(fn(t), x instanceof Pattern && x._sampleAt ? x._sampleAt(t) : Number(x)));
    }
    return this.fmap((v) => op(Number(v), Number(x)));
  }
  fmap(fn) {
    return new Pattern((cycle) =>
      this.query(cycle).map((h) => h.clone({ val: fn(h.val, h) }))
    );
  }
  withValue(fn) { return this.fmap(fn); }
  innerJoin() {
    return new Pattern((cycle) => {
      const out = [];
      for (const outer of this.query(cycle)) {
        const innerPat = toPattern(outer.val);
        for (const inner of innerPat.query(cycle)) {
          const s = Math.max(outer.start, inner.start);
          const e = Math.min(outer.end, inner.end);
          if (e > s + 1e-9) {
            out.push(inner.clone({ start: s, end: e }));
          }
        }
      }
      return out;
    });
  }
  squeezeJoin() {
    return new Pattern((cycle) => {
      const out = [];
      for (const outer of this.query(cycle)) {
        const innerPat = toPattern(outer.val);
        const span = outer.end - outer.start;
        for (const inner of innerPat.query(cycle)) {
          const s = outer.start + inner.start * span;
          const e = outer.start + inner.end * span;
          const ws = outer.start + inner.wholeStart * span;
          const we = outer.start + inner.wholeEnd * span;
          if (e > s + 1e-9) {
            out.push(inner.clone({ start: s, end: e, wholeStart: ws, wholeEnd: we }));
          }
        }
      }
      return out;
    });
  }
  outerJoin() { return this.innerJoin(); }
  join() { return this.innerJoin(); }
  _fastNum(factor) {
    const f = Math.max(0.01, Number(factor) || 1);
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => fn(t * f));
    }
    return new Pattern((cycle) => {
      const startAbs = cycle * f;
      const endAbs = (cycle + 1) * f;
      const c0 = Math.floor(startAbs);
      const c1 = Math.ceil(endAbs) - 1;
      const out = [];
      for (let sc = c0; sc <= c1; sc++) {
        for (const h of this.query(sc)) {
          const ws = (sc + h.wholeStart - startAbs) / f;
          const we = (sc + h.wholeEnd - startAbs) / f;
          const s = Math.max(0, (sc + h.start - startAbs) / f);
          const e = Math.min(1, (sc + h.end - startAbs) / f);
          if (e > s + 1e-9) {
            out.push(h.clone({ start: s, end: e, wholeStart: ws, wholeEnd: we }));
          }
        }
      }
      return out;
    });
  }
  fast(f) {
    if (typeof f === 'number') return this._fastNum(f);
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => fn(t * (evalArgAt(f, Math.floor(t), t - Math.floor(t)) || 1)));
    }
    const fp = toPattern(f);
    return new Pattern((cycle) => {
      const fhaps = fp.query(cycle);
      if (fhaps.length === 1 && fhaps[0].start <= 1e-9 && fhaps[0].end >= 1 - 1e-9) {
        return this._fastNum(Number(fhaps[0].val) || 1).query(cycle);
      }
      const out = [];
      for (const fh of fhaps) {
        const sub = this._fastNum(Number(fh.val) || 1).query(cycle);
        for (const h of sub) {
          const s = Math.max(fh.start, h.start);
          const e = Math.min(fh.end, h.end);
          if (e > s + 1e-9) {
            out.push(h.clone({ start: s, end: e }));
          }
        }
      }
      return out;
    });
  }
  _slowNum(factor) {
    const f = Math.max(0.01, Number(factor) || 1);
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => fn(t / f));
    }
    return new Pattern((cycle) => {
      const sub = Math.floor(cycle / f);
      const phase = (cycle / f) - sub;
      const win = 1.0 / f;
      const out = [];
      for (const h of this.query(sub)) {
        if (h.end > phase + 1e-9 && h.start < phase + win - 1e-9) {
          const ws = (h.wholeStart - phase) / win;
          const we = (h.wholeEnd - phase) / win;
          const s = Math.max(0, Math.min(1, (h.start - phase) / win));
          const e = Math.max(0, Math.min(1, (h.end - phase) / win));
          if (e > s + 1e-9) {
            out.push(h.clone({ start: s, end: e, wholeStart: ws, wholeEnd: we }));
          }
        }
      }
      return out;
    });
  }
  slow(f) {
    if (typeof f === 'number') return this._slowNum(f);
    if (this._sampleAt) {
      const fn = this._sampleAt;
      return Pattern.signal((t) => fn(t / (evalArgAt(f, Math.floor(t), t - Math.floor(t)) || 1)));
    }
    const fp = toPattern(f);
    return new Pattern((cycle) => {
      const fhaps = fp.query(cycle);
      if (fhaps.length === 1 && fhaps[0].start <= 1e-9 && fhaps[0].end >= 1 - 1e-9) {
        return this._slowNum(Number(fhaps[0].val) || 1).query(cycle);
      }
      const out = [];
      for (const fh of fhaps) {
        const sub = this._slowNum(Number(fh.val) || 1).query(cycle);
        for (const h of sub) {
          const s = Math.max(fh.start, h.start);
          const e = Math.min(fh.end, h.end);
          if (e > s + 1e-9) {
            out.push(h.clone({ start: s, end: e }));
          }
        }
      }
      return out;
    });
  }
  rev() {
    return new Pattern((cycle) => {
      const out = this.query(cycle).map((h) =>
        h.clone({
          start: Math.max(0, 1 - h.end),
          end: Math.min(1, 1 - h.start),
          wholeStart: 1 - h.wholeEnd,
          wholeEnd: 1 - h.wholeStart,
        })
      );
      out.sort((a, b) => a.start - b.start);
      return out;
    });
  }
  restart() { return this; }
  reset() { return this; }
  speed(v) { return this._mapCtx((_, h, cy) => ({ speed: evalArgAt(v, cy, h.start) || 1 })); }
  begin(v) { return this._mapCtx((_, h, cy) => ({ begin: Math.max(0, Math.min(1, evalArgAt(v, cy, h.start))) })); }
  end(v) { return this._mapCtx((_, h, cy) => ({ sampleEnd: Math.max(0, Math.min(1, evalArgAt(v, cy, h.start))) })); }
  early(t) {
    return new Pattern((cycle) => {
      const off = Number(evalArgAt(t, cycle, 0)) || 0;
      return this.query(cycle + off);
    });
  }
  late(t) {
    return new Pattern((cycle) => {
      const off = Number(evalArgAt(t, cycle, 0)) || 0;
      return this.query(Math.max(0, cycle - off));
    });
  }
  gain(g) { return this._mapCtx((c, h, cy) => ({ gain: c.gain * evalArgAt(g, cy, h.start) })); }
  postgain(g) { return this._mapCtx((c, h, cy) => ({ postgain: c.postgain * evalArgAt(g, cy, h.start) })); }
  velocity(v) { return this.gain(v); }
  amp(v) { return this.gain(v); }
  pan(p) { return this._mapCtx((_, h, cy) => ({ pan: Math.max(-1, Math.min(1, evalArgAt(p, cy, h.start))) })); }
  lpf(f) { return this._mapCtx((_, h, cy) => ({ lpf: evalArgAt(f, cy, h.start) })); }
  cutoff(f) { return this.lpf(f); }
  hpf(f) { return this._mapCtx((_, h, cy) => ({ hpf: evalArgAt(f, cy, h.start) })); }
  bpf() { return this; }
  lpq() { return this; }
  hpq() { return this; }
  bpq() { return this; }
  resonance() { return this; }
  lpenv() { return this; }
  lpa() { return this; }
  lpd() { return this; }
  lps() { return this; }
  lpr() { return this; }
  attack(a) { return this._mapCtx((_, h, cy) => ({ attack: evalArgAt(a, cy, h.start) })); }
  att(a) { return this.attack(a); }
  decay(d) { return this._mapCtx((_, h, cy) => ({ decay: evalArgAt(d, cy, h.start) })); }
  dec(d) { return this.decay(d); }
  sustain() { return this; }
  sus() { return this; }
  release(r) { return this._mapCtx((_, h, cy) => ({ release: evalArgAt(r, cy, h.start) })); }
  rel(r) { return this.release(r); }
  clip() { return this; }
  legato() { return this; }
  cut() { return this; }
  n(v) {
    const np = toPattern(v, 'raw');
    return new Pattern((cycle) => {
      const nhaps = np.query(cycle);
      const out = [];
      for (const h of this.query(cycle)) {
        for (const nh of nhaps) {
          const s = Math.max(h.start, nh.start);
          const e = Math.min(h.end, nh.end);
          if (e > s + 1e-9) {
            const idx = Math.max(0, Math.floor(Number(nh.val) || 0));
            const ws = h.hasOnset() ? Math.max(h.wholeStart, nh.wholeStart) : h.wholeStart;
            const we = Math.min(h.wholeEnd, nh.wholeEnd);
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
              ctx: { sampleIndex: idx },
            }));
          }
        }
      }
      return out;
    });
  }
  s(arg) {
    const sp = toPattern(arg, 's');
    return new Pattern((cycle) => {
      const shaps = sp.query(cycle);
      const out = [];
      for (const h of this.query(cycle)) {
        for (const sh of shaps) {
          const s = Math.max(h.start, sh.start);
          const e = Math.min(h.end, sh.end);
          if (e > s + 1e-9) {
            const fallbackIdx = (h.ctx.freq == null && typeof h.val === 'number' && Number.isFinite(h.val))
              ? Math.max(0, Math.floor(h.val))
              : h.ctx.sampleIndex;
            const ws = h.hasOnset() ? Math.max(h.wholeStart, sh.wholeStart) : h.wholeStart;
            const we = Math.min(h.wholeEnd, sh.wholeEnd);
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
              ctx: {
                sound: sh.ctx.sound,
                sampleIndex: sh.ctx.sampleIndex || fallbackIdx,
              },
            }));
          }
        }
      }
      return out;
    });
  }
  sound(name) { return this.s(name); }
  note(v) {
    const np = toPattern(v, 'note');
    return new Pattern((cycle) => {
      const nhaps = np.query(cycle);
      const out = [];
      for (const h of this.query(cycle)) {
        for (const nh of nhaps) {
          const s = Math.max(h.start, nh.start);
          const e = Math.min(h.end, nh.end);
          if (e > s + 1e-9) {
            const ws = h.hasOnset() ? Math.max(h.wholeStart, nh.wholeStart) : h.wholeStart;
            const we = Math.min(h.wholeEnd, nh.wholeEnd);
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
              ctx: {
                freq: nh.ctx.freq ?? h.ctx.freq,
                sound: h.ctx.sound ?? 'saw',
              },
            }));
          }
        }
      }
      return out;
    });
  }
  scale(spec) {
    const sp = toPattern(spec, 'raw');
    return new Pattern((cycle) => {
      const shaps = sp.query(cycle);
      const out = [];
      for (const h of this.query(cycle)) {
        const hit = shaps.find(sh => h.start >= sh.start && h.start < sh.end) || shaps[0];
        if (!hit) continue;
        const { rootMidi, intervals } = parseScaleSpec(hit.val);
        const deg = Math.floor(Number(h.val));
        if (!Number.isFinite(deg)) {
          out.push(h);
          continue;
        }
        const len = intervals.length;
        const oct = Math.floor(deg / len);
        const idx = ((deg % len) + len) % len;
        const midi = rootMidi + oct * 12 + intervals[idx];
        out.push(h.clone({
          ctx: {
            freq: midiToFreq(midi),
            sound: h.ctx.sound ?? 'saw',
          },
        }));
      }
      return out;
    });
  }
  trans(semi) {
    const tp = toPattern(semi, 'raw');
    return new Pattern((cycle) => {
      const thaps = tp.query(cycle);
      const out = [];
      for (const h of this.query(cycle)) {
        for (const th of thaps) {
          const s = Math.max(h.start, th.start);
          const e = Math.min(h.end, th.end);
          if (e > s + 1e-9) {
            const delta = Number(th.val) || 0;
            const newFreq = h.ctx.freq != null ? h.ctx.freq * Math.pow(2, delta / 12) : h.ctx.freq;
            const ws = h.hasOnset() ? Math.max(h.wholeStart, th.wholeStart) : h.wholeStart;
            const we = Math.min(h.wholeEnd, th.wholeEnd);
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
              ctx: { freq: newFreq },
            }));
          }
        }
      }
      return out;
    });
  }
  transpose(semi) { return this.trans(semi); }
  chord() { return this; }
  voicing() { return this; }
  bank() { return this; }
  room() { return this; }
  roomsize() { return this; }
  rsize() { return this; }
  size() { return this; }
  rfade() { return this; }
  roomfade() { return this; }
  roomlp() { return this; }
  roomdim() { return this; }
  delay() { return this; }
  delaytime() { return this; }
  dt() { return this; }
  delayfeedback() { return this; }
  dfb() { return this; }
  orbit() { return this; }
  o() { return this; }
  duck() { return this; }
  duckdepth() { return this; }
  duckattack() { return this; }
  compressor() { return this; }
  crush() { return this; }
  coarse() { return this; }
  shape() { return this; }
  distort() { return this; }
  dist() { return this; }
  vowel() { return this; }
  phaser() { return this; }
  tremolo() { return this; }
  fm() { return this; }
  fmh() { return this; }
  fit() { return this; }
  loopAt(n) { return this.slow(n); }
  loop(n) { return this.slow(n); }
  chop(n) {
    return new Pattern((cycle) => {
      const count = Math.max(1, Math.floor(evalArgAt(n, cycle, 0) || 1));
      const out = [];
      for (const h of this.query(cycle)) {
        const wSpan = h.wholeEnd - h.wholeStart;
        if (wSpan <= 1e-9) continue;
        const b0 = h.ctx.begin ?? 0;
        const e0 = h.ctx.sampleEnd ?? 1;
        const sliceSpan = wSpan / count;
        for (let i = 0; i < count; i++) {
          const ws = h.wholeStart + i * sliceSpan;
          const we = h.wholeStart + (i + 1) * sliceSpan;
          const s = Math.max(h.start, ws);
          const e = Math.min(h.end, we);
          if (e > s + 1e-9) {
            const subBegin = b0 + (e0 - b0) * (i / count);
            const subEnd = b0 + (e0 - b0) * ((i + 1) / count);
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
              ctx: { begin: subBegin, sampleEnd: subEnd },
            }));
          }
        }
      }
      return out;
    });
  }
  striate(n) { return this.chop(n); }
  slice(n, pat) {
    const count = Math.max(1, Math.floor(Number(n) || 1));
    const idxPat = toPattern(pat, 'raw');
    return new Pattern((cycle) => {
      const idxHaps = idxPat.query(cycle);
      const srcHaps = this.query(cycle);
      const out = [];
      for (const ih of idxHaps) {
        const rawIdx = Math.floor(Number(ih.val));
        if (!Number.isFinite(rawIdx)) continue;
        const idx = ((rawIdx % count) + count) % count;
        const subBegin = idx / count;
        const subEnd = (idx + 1) / count;
        for (const h of srcHaps) {
          const s = Math.max(h.start, ih.start);
          const e = Math.min(h.end, ih.end);
          if (e > s + 1e-9) {
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ih.wholeStart,
              wholeEnd: ih.wholeEnd,
              ctx: { begin: subBegin, sampleEnd: subEnd },
            }));
          }
        }
      }
      return out;
    });
  }
  splice(n, pat) { return this.slice(n, pat); }
  ply(n) {
    return new Pattern((cycle) => {
      const count = Math.max(1, Math.floor(evalArgAt(n, cycle, 0) || 1));
      const out = [];
      for (const h of this.query(cycle)) {
        const wSpan = h.wholeEnd - h.wholeStart;
        if (wSpan <= 1e-9) continue;
        const step = wSpan / count;
        for (let i = 0; i < count; i++) {
          const ws = h.wholeStart + i * step;
          const we = h.wholeStart + (i + 1) * step;
          const s = Math.max(h.start, ws);
          const e = Math.min(h.end, we);
          if (e > s + 1e-9) {
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: ws,
              wholeEnd: we,
            }));
          }
        }
      }
      return out;
    });
  }
  ribbon(offset, cycles) {
    return new Pattern((cycle) => {
      const off = Number(evalArgAt(offset, cycle, 0)) || 0;
      const len = Math.max(0.01, Number(evalArgAt(cycles, cycle, 0)) || 1);
      const targetCycle = off + (cycle % len);
      return this.query(targetCycle);
    });
  }
  jux(fn) {
    return typeof fn === 'function' ? stack(this.pan(-0.5), fn(this).pan(0.5)) : this;
  }
  every(n, fn) {
    const step = Math.max(1, Math.floor(n) || 1);
    return new Pattern((cycle) => (cycle % step === 0 && typeof fn === 'function' ? fn(this) : this).query(cycle));
  }
  sometimesBy(prob, fn) {
    const p = Number(prob) || 0;
    return new Pattern((cycle) => (Math.random() < p && typeof fn === 'function' ? fn(this) : this).query(cycle));
  }
  sometimes(fn) { return this.sometimesBy(0.5, fn); }
  often(fn) { return this.sometimesBy(0.75, fn); }
  rarely(fn) { return this.sometimesBy(0.25, fn); }
  almostNever(fn) { return this.sometimesBy(0.1, fn); }
  almostAlways(fn) { return this.sometimesBy(0.9, fn); }
  never(fn) { return this.sometimesBy(0, fn); }
  always(fn) { return this.sometimesBy(1, fn); }
  degradeBy(prob = 0.5) {
    const p = Number(prob) || 0.5;
    return new Pattern((cycle) => this.query(cycle).filter(() => Math.random() >= p));
  }
  degrade() { return this.degradeBy(0.5); }
  superimpose(fn) { return typeof fn === 'function' ? stack(this, fn(this)) : this; }
  layer(...fns) { return stack(...fns.map(fn => (typeof fn === 'function' ? fn(this) : this))); }
  off(t, fn) { return typeof fn === 'function' ? stack(this, fn(this).late(t)) : this; }
  euclid(k, n, o = 0) {
    const bits = bresenhamEuclid(k, n, o);
    const pat = seq(...bits.map(b => (b ? Pattern.pure(1) : Pattern.empty())));
    return this.struct(pat);
  }
  euclidRot(k, n, o = 0) { return this.euclid(k, n, o); }
  euclidLegato(k, n, o = 0) { return this.euclid(k, n, o); }
  pick(dict) { return pick(dict, this); }
  pickRestart(dict) { return pick(dict, this); }
  cps(v) { _cps = Math.max(0.05, Math.min(10, Number(v))); return this; }
  cpm(v) { _cps = Math.max(0.05, Math.min(10, Number(v) / 60)); return this; }
  mask(other) {
    const mp = toPattern(other);
    return new Pattern((cycle) => {
      const mhaps = mp.query(cycle).filter(h => isTruthyVal(h.val));
      const out = [];
      for (const h of this.query(cycle)) {
        for (const m of mhaps) {
          const s = Math.max(h.start, m.start);
          const e = Math.min(h.end, m.end);
          if (e > s + 1e-9) {
            out.push(h.clone({ start: s, end: e }));
          }
        }
      }
      return out;
    });
  }
  struct(other) {
    const mp = toPattern(other);
    return new Pattern((cycle) => {
      const mhaps = mp.query(cycle).filter(h => isTruthyVal(h.val));
      const src = this.query(cycle);
      const out = [];
      for (const m of mhaps) {
        for (const h of src) {
          const s = Math.max(h.start, m.start);
          const e = Math.min(h.end, m.end);
          if (e > s + 1e-9) {
            out.push(h.clone({
              start: s,
              end: e,
              wholeStart: m.wholeStart,
              wholeEnd: m.wholeEnd,
            }));
          }
        }
      }
      return out;
    });
  }
  punchcard() { return this; }
  pianoroll() { return this; }
  spiral() { return this; }
  scope() { return this; }
  spectrum() { return this; }
  fscope() { return this; }
  pitchwheel() { return this; }
  color() { return this; }
  markcss() { return this; }
  theme() { return this; }
  _punchcard() { return this; }
  _pianoroll() { return this; }
  _spiral() { return this; }
  _scope() { return this; }
  _spectrum() { return this; }
  _mapCtx(fn) {
    return new Pattern((cycle) =>
      this.query(cycle).map((h) => h.clone({ ctx: fn(h.ctx, h, cycle) }))
    );
  }
}

let _choiceSalt = 0;

function tokenizeMini(str) {
  const toks = [];
  let i = 0;
  while (i < str.length) {
    const ch = str[i];
    if (/\s/.test(ch)) { i++; continue; }
    if ('[]<>{},|:()'.includes(ch)) { toks.push({ t: ch }); i++; continue; }
    if ('*/@!?%'.includes(ch)) {
      i++;
      const start = i;
      while (i < str.length && /[\d.]/.test(str[i])) i++;
      const rawNum = str.slice(start, i);
      toks.push({
        t: ch,
        v: rawNum === '' ? null : parseFloat(rawNum),
      });
      continue;
    }
    const start = i;
    while (i < str.length && !/[\s\[\]<>{},|:()*/@!?%]/.test(str[i])) i++;
    toks.push({ t: 'w', v: str.slice(start, i) });
  }
  return toks;
}

function weightedSeq(items) {
  const valid = items.filter(it => it.weight > 0);
  const total = valid.reduce((acc, it) => acc + it.weight, 0);
  if (valid.length === 0 || total <= 0) return Pattern.empty();
  if (valid.length === 1) return valid[0].pat;
  return new Pattern((cycle) => {
    const out = [];
    let acc = 0;
    for (const it of valid) {
      const s0 = acc / total;
      const span = it.weight / total;
      acc += it.weight;
      for (const h of it.pat.query(cycle)) {
        out.push(h.clone({
          start: s0 + h.start * span,
          end: s0 + h.end * span,
          wholeStart: s0 + h.wholeStart * span,
          wholeEnd: s0 + h.wholeEnd * span,
        }));
      }
    }
    return out;
  });
}

function weightedAlt(items) {
  const valid = items.filter(it => it.weight > 0);
  const total = valid.reduce((acc, it) => acc + it.weight, 0);
  if (valid.length === 0 || total <= 0) return Pattern.empty();
  if (valid.length === 1) return valid[0].pat;
  const spans = [];
  let acc = 0;
  for (const it of valid) {
    spans.push({ pat: it.pat, start: acc, end: acc + it.weight });
    acc += it.weight;
  }
  return new Pattern((cycle) => {
    const out = [];
    let cur = 0;
    let guard = 0;
    while (cur < 1 - 1e-9 && guard++ < 64) {
      const absT = cycle + cur;
      const modT = ((absT % total) + total) % total;
      let entry = spans.find(sp => modT >= sp.start - 1e-9 && modT < sp.end - 1e-9);
      if (!entry) entry = spans[0];
      const rem = Math.max(1e-6, entry.end - modT);
      const step = Math.min(1 - cur, rem);
      const winStart = cur;
      const winEnd = cur + step;
      for (const h of entry.pat.query(cycle)) {
        const s = Math.max(winStart, h.start);
        const e = Math.min(winEnd, h.end);
        if (e > s + 1e-9) {
          out.push(h.clone({
            start: s,
            end: e,
            wholeStart: h.wholeStart >= winStart - 1e-6 && h.wholeStart <= winEnd + 1e-6 ? h.wholeStart : h.wholeStart,
            wholeEnd: h.wholeEnd,
          }));
        }
      }
      cur = winEnd;
    }
    return out;
  });
}

function makeWordPattern(w, mode) {
  if (w === '~' || w === '-') {
    return Pattern.empty();
  }
  const rangeMatch = /^(-?\d+)\.\.(-?\d+)$/.exec(w);
  if (rangeMatch) {
    const a = parseInt(rangeMatch[1], 10);
    const b = parseInt(rangeMatch[2], 10);
    const dir = a <= b ? 1 : -1;
    const vals = [];
    for (let k = a; dir > 0 ? k <= b : k >= b; k += dir) {
      vals.push(makeWordPattern(String(k), mode));
    }
    return seq(...vals);
  }
  if (mode === 's') {
    const [base, idxStr] = w.split(':');
    const idx = idxStr ? parseInt(idxStr, 10) || 0 : 0;
    return Pattern.pure(w, { sound: base, sampleIndex: idx });
  }
  if (mode === 'note') {
    const f = noteToFreq(w);
    return f !== null ? Pattern.pure(w, { sound: 'saw', freq: f }) : Pattern.pure(w);
  }
  const num = Number(w);
  return Pattern.pure(Number.isFinite(num) && w !== '' ? num : w);
}

function combineColonPattern(basePat, idxPat, mode) {
  return new Pattern((cycle) => {
    const bh = basePat.query(cycle);
    const ih = idxPat.query(cycle);
    const out = [];
    for (const b of bh) {
      for (const idx of ih) {
        const s = Math.max(b.start, idx.start);
        const e = Math.min(b.end, idx.end);
        if (e > s + 1e-9) {
          const baseName = String(b.ctx.sound || b.val);
          const idxStr = String(idx.val).trim();
          const idxNum = parseInt(idxStr, 10) || 0;
          const combined = baseName + ':' + idxStr;
          out.push(b.clone({
            start: s,
            end: e,
            val: combined,
            ctx: mode === 's' ? { sound: baseName, sampleIndex: idxNum } : {},
          }));
        }
      }
    }
    return out;
  });
}

function parseMini(input, mode) {
  const toks = tokenizeMini(String(input));
  const state = { pos: 0 };

  function parseAtom() {
    if (state.pos >= toks.length) return { pat: Pattern.empty(), altItems: [] };
    const tok = toks[state.pos];
    let pat;
    let altItems = null;

    if (tok.t === '[') {
      state.pos++;
      const res = parseLayers(']');
      pat = res.pat;
      altItems = res.altItems;
    } else if (tok.t === '<') {
      state.pos++;
      const res = parseLayers('>');
      pat = res.altItems.length > 0 ? weightedAlt(res.altItems) : res.pat;
    } else if (tok.t === '{') {
      state.pos++;
      const res = parseLayers('}');
      let stepsPerCycle = null;
      if (state.pos < toks.length && toks[state.pos].t === '%') {
        stepsPerCycle = toks[state.pos].v ?? 1;
        state.pos++;
      }
      const layers = res.layers;
      if (layers.length === 0) {
        pat = Pattern.empty();
      } else {
        const firstW = layers[0].reduce((a, b) => a + b.weight, 0);
        const target = stepsPerCycle !== null ? stepsPerCycle : firstW;
        const scaled = layers.map(layer => {
          const w = layer.reduce((a, b) => a + b.weight, 0);
          if (w <= 0 || target <= 0) return Pattern.empty();
          return weightedSeq(layer).slow(w / target);
        });
        pat = scaled.length === 1 ? scaled[0] : stack(...scaled);
      }
    } else if (tok.t === 'w') {
      state.pos++;
      pat = makeWordPattern(tok.v, mode);
    } else {
      state.pos++;
      pat = Pattern.empty();
    }

    if (state.pos < toks.length && toks[state.pos].t === ':') {
      state.pos++;
      const idxAtom = parseAtom();
      pat = combineColonPattern(pat, idxAtom.pat, mode);
      altItems = null;
    }

    return { pat, altItems };
  }

  function parseItem() {
    const atom = parseAtom();
    let pat = atom.pat;
    let weight = 1;
    let repeat = 1;

    while (state.pos < toks.length) {
      const nxt = toks[state.pos];
      if (nxt.t === '*') {
        state.pos++;
        const factor = nxt.v !== null ? nxt.v : parseAtom().pat;
        pat = pat.fast(factor);
      } else if (nxt.t === '/') {
        state.pos++;
        const factor = nxt.v !== null ? nxt.v : parseAtom().pat;
        pat = pat.slow(factor);
      } else if (nxt.t === '@') {
        state.pos++;
        weight = nxt.v !== null ? nxt.v : 1;
      } else if (nxt.t === '!') {
        state.pos++;
        repeat = Math.max(1, Math.floor(nxt.v !== null ? nxt.v : 2));
      } else if (nxt.t === '?') {
        state.pos++;
        const prob = nxt.v !== null ? nxt.v : 0.5;
        pat = pat.degradeBy(prob);
      } else if (nxt.t === '(') {
        state.pos++;
        const args = [];
        let cur = '';
        while (state.pos < toks.length && toks[state.pos].t !== ')') {
          const t = toks[state.pos++];
          if (t.t === ',') {
            args.push(parseFloat(cur));
            cur = '';
          } else if (t.t === 'w') {
            cur += t.v;
          }
        }
        if (state.pos < toks.length && toks[state.pos].t === ')') state.pos++;
        if (cur !== '') args.push(parseFloat(cur));
        if (args.length >= 2) {
          pat = pat.euclid(args[0] || 0, args[1] || 1, args[2] || 0);
        }
      } else {
        break;
      }
    }

    return { pat, weight, repeat };
  }

  function parseLayers(stop) {
    // Each layer is an array of pipe-separated branches; each branch is an array of weighted items
    const layerBranches = [[[]]];
    while (state.pos < toks.length) {
      const tok = toks[state.pos];
      if (stop && tok.t === stop) { state.pos++; break; }
      if (tok.t === ',') {
        state.pos++;
        layerBranches.push([[]]);
        continue;
      }
      if (tok.t === '|') {
        state.pos++;
        layerBranches[layerBranches.length - 1].push([]);
        continue;
      }
      const item = parseItem();
      const curBranch = layerBranches[layerBranches.length - 1];
      const list = curBranch[curBranch.length - 1];
      for (let r = 0; r < item.repeat; r++) {
        list.push({ pat: item.pat, weight: item.weight });
      }
    }

    const compiledLayers = [];
    const compiledLayerPats = [];
    let firstBranchItems = [];

    for (let li = 0; li < layerBranches.length; li++) {
      const branches = layerBranches[li];
      if (branches.length === 1) {
        const items = branches[0];
        if (li === 0) firstBranchItems = items;
        compiledLayers.push(items);
        compiledLayerPats.push(weightedSeq(items));
      } else {
        const branchPats = branches.map(b => weightedSeq(b));
        const salt = ++_choiceSalt;
        const cPat = new Pattern((cycle) => {
          const idx = Math.floor(Math.abs(Math.sin((cycle + 1) * 12.9898 + salt * 78.233) * 43758.5453)) % branchPats.length;
          return branchPats[idx].query(cycle);
        });
        compiledLayers.push([{ pat: cPat, weight: 1 }]);
        compiledLayerPats.push(cPat);
        if (li === 0) firstBranchItems = [{ pat: cPat, weight: 1 }];
      }
    }

    const pat = compiledLayerPats.length === 1 ? compiledLayerPats[0] : stack(...compiledLayerPats);
    return {
      pat,
      layers: compiledLayers,
      altItems: firstBranchItems,
    };
  }

  return parseLayers(null).pat;
}

function asSoundPattern(pat) {
  return new Pattern((cycle) =>
    pat.query(cycle).map((h) => {
      if (h.ctx.sound != null) return h;
      const raw = String(h.val).trim();
      if (!isTruthyVal(raw)) return null;
      const [base, idxStr] = raw.split(':');
      const idx = idxStr ? parseInt(idxStr, 10) || 0 : 0;
      return h.clone({ ctx: { sound: base, sampleIndex: idx } });
    }).filter(Boolean)
  );
}

function asNotePattern(pat) {
  return new Pattern((cycle) =>
    pat.query(cycle).map((h) => {
      if (h.ctx.freq != null) return h;
      const f = noteToFreq(h.val);
      if (f === null) return h;
      return h.clone({ ctx: { freq: f, sound: h.ctx.sound ?? 'saw' } });
    })
  );
}

function toPattern(x, mode = 'raw') {
  if (x instanceof Pattern) {
    if (mode === 's') return asSoundPattern(x);
    if (mode === 'note') return asNotePattern(x);
    return x;
  }
  if (x === undefined || x === null || x === false) return Pattern.empty();
  if (typeof x === 'string') return parseMini(x, mode);
  if (Array.isArray(x)) return stack(...x.map(v => toPattern(v, mode)));
  if (mode === 'note') {
    const f = noteToFreq(x);
    return f !== null ? Pattern.pure(x, { sound: 'saw', freq: f }) : Pattern.pure(x);
  }
  if (mode === 's') {
    return Pattern.pure(x, { sound: String(x), sampleIndex: 0 });
  }
  return Pattern.pure(x);
}

function seq(...pats) {
  const list = pats.flat().filter(p => p !== undefined && p !== null && p !== false).map(p => toPattern(p));
  if (list.length === 0) return Pattern.empty();
  return new Pattern((cycle) => {
    const n = list.length;
    const out = [];
    for (let i = 0; i < n; i++) {
      const s0 = i / n;
      const span = 1 / n;
      for (const h of list[i].query(cycle)) {
        out.push(h.clone({
          start: s0 + h.start * span,
          end: s0 + h.end * span,
          wholeStart: s0 + h.wholeStart * span,
          wholeEnd: s0 + h.wholeEnd * span,
        }));
      }
    }
    return out;
  });
}

function stack(...pats) {
  const list = pats.flat().filter(p => p !== undefined && p !== null && p !== false).map(p => toPattern(p));
  if (list.length === 0) return Pattern.empty();
  return new Pattern((cycle) => list.flatMap(p => p.query(cycle)));
}

function alt(...pats) {
  const list = pats.flat().filter(p => p !== undefined && p !== null && p !== false).map(p => toPattern(p));
  if (list.length === 0) return Pattern.empty();
  return new Pattern((cycle) => list[cycle % list.length].query(cycle));
}

function arrange(...pairs) {
  const entries = pairs.map(([len, pat]) => [Math.max(1, Math.floor(Number(len) || 1)), toPattern(pat)]);
  const total = entries.reduce((acc, [len]) => acc + len, 0);
  if (total === 0) return Pattern.empty();
  return new Pattern((cycle) => {
    let rem = cycle % total;
    for (const [len, pat] of entries) {
      if (rem < len) return pat.query(cycle);
      rem -= len;
    }
    return [];
  });
}

function timeCat(...pairs) {
  return weightedSeq(pairs.map(([len, pat]) => ({ pat: toPattern(pat), weight: Math.max(0, Number(len) || 0) })));
}
const timecat = timeCat;

function pick(dict, pat) {
  if (!dict || typeof dict !== 'object') return Pattern.empty();
  const idxPat = toPattern(pat, 'raw');
  return idxPat.fmap((v) => {
    const key = Array.isArray(dict) ? Math.floor(Number(v)) : v;
    const item = dict[key];
    return item !== undefined ? toPattern(item) : Pattern.empty();
  }).innerJoin();
}
const pickRestart = pick;

function run(n) {
  const count = Math.max(1, Math.floor(Number(n) || 1));
  return seq(...Array.from({ length: count }, (_, i) => Pattern.pure(i)));
}
const scan = run;

// Built-in continuous signals
const sine = Pattern.signal((t) => (Math.sin(t * Math.PI * 2) + 1) * 0.5);
const cosine = Pattern.signal((t) => (Math.cos(t * Math.PI * 2) + 1) * 0.5);
const saw = Pattern.signal((t) => t - Math.floor(t));
const sawtooth = saw;
const tri = Pattern.signal((t) => 1 - Math.abs(((t % 1) + 1) % 1 * 2 - 1));
const triangle = tri;
const square = Pattern.signal((t) => (((t % 1) + 1) % 1 < 0.5 ? 1 : 0));
const rand = Pattern.signal((t) => Math.abs(Math.sin((t + 1) * 12.9898) * 43758.5453) % 1);
const perlin = sine;
const sine2 = Pattern.signal((t) => Math.sin(t * Math.PI * 2));
const cosine2 = Pattern.signal((t) => Math.cos(t * Math.PI * 2));
const saw2 = Pattern.signal((t) => (t - Math.floor(t)) * 2 - 1);
const tri2 = Pattern.signal((t) => 1 - 2 * Math.abs(((t % 1) + 1) % 1 * 2 - 1));
const square2 = Pattern.signal((t) => (((t % 1) + 1) % 1 < 0.5 ? 1 : -1));

const cat = alt;
const slowcat = alt;
const fastcat = seq;
const sequence = seq;
const silence = Pattern.empty();
const pure = (v) => Pattern.pure(v);
const reify = (v) => toPattern(v);
const s = (v) => (typeof v === 'string' ? parseMini(v, 's') : toPattern(v, 's'));
const sound = s;
const note = (v) => (typeof v === 'string' ? parseMini(v, 'note') : toPattern(v, 'note'));
const n = (v) => (typeof v === 'string' ? parseMini(v, 'raw') : toPattern(v, 'raw'));
const setcps = (v) => { _cps = Math.max(0.05, Math.min(10, Number(v))); };
const setCps = setcps;
const setcpm = (v) => { _cps = Math.max(0.05, Math.min(10, Number(v) / 60)); };
const setCpm = setcpm;
const setbpm = setcpm;
const setBpm = setcpm;
const chord = (v) => note(v);
const voicing = () => (p) => p;
const freq = (v) => toPattern(v)._mapCtx((_, h) => ({ freq: Number(h.val) || 220, sound: h.ctx.sound ?? 'saw' }));

function makePatFn(methodName) {
  return function (...args) {
    if (args.length >= 2 && args[args.length - 1] instanceof Pattern) {
      const pat = args[args.length - 1];
      return pat[methodName](...args.slice(0, -1));
    }
    return (p) => toPattern(p)[methodName](...args);
  };
}

function rev(p) { return toPattern(p).rev(); }
function fit(p) { return p !== undefined ? toPattern(p).fit() : (x) => toPattern(x).fit(); }

const _curriedNames = [
  'fast', 'slow', 'gain', 'postgain', 'velocity', 'amp', 'pan', 'lpf', 'cutoff', 'hpf', 'bpf',
  'lpq', 'hpq', 'bpq', 'resonance', 'attack', 'att', 'decay', 'dec', 'sustain', 'sus',
  'release', 'rel', 'clip', 'legato', 'cut', 'room', 'rfade', 'roomfade', 'roomsize', 'rsize',
  'size', 'roomlp', 'roomdim', 'delay', 'delaytime', 'dt', 'delayfeedback', 'dfb', 'orbit', 'o',
  'duck', 'duckdepth', 'duckattack', 'crush', 'coarse', 'shape', 'distort', 'dist', 'vowel',
  'speed', 'begin', 'end', 'mask', 'struct', 'trans', 'transpose', 'scale', 'ply', 'chop',
  'striate', 'slice', 'splice', 'loopAt', 'loop', 'seg', 'segment', 'jux', 'bank', 'every',
  'sometimesBy', 'sometimes', 'often', 'rarely', 'almostNever', 'almostAlways', 'never', 'always',
  'degradeBy', 'superimpose', 'off', 'early', 'late', 'restart', 'reset', 'ribbon', 'euclid',
  'color', 'theme', 'punchcard', 'pianoroll', 'spiral', 'scope', 'spectrum', 'fscope',
];

for (const name of _curriedNames) {
  if (!(name in globalThis)) {
    globalThis[name] = makePatFn(name);
  }
}

// Attach Pattern methods to String.prototype so Strudel mini-notation strings can chain methods directly (e.g. "1 0".slow(16))
for (const key of Object.getOwnPropertyNames(Pattern.prototype)) {
  if (key === 'constructor' || key.startsWith('_')) continue;
  if (key in String.prototype) continue;
  const fn = Pattern.prototype[key];
  if (typeof fn === 'function') {
    String.prototype[key] = function (...args) {
      return fn.apply(toPattern(String(this)), args);
    };
  }
}
