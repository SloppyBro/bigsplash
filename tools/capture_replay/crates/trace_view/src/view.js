'use strict';
(function () {
  const D = JSON.parse(document.getElementById('trace-data').textContent);
  const $ = (id) => document.getElementById(id);
  const OPS = ['load', 'store', 'atomic'];
  const SPACES = ['global', 'buffer', 'lds', 'scalar'];
  const FMTS = ['hex', 'u', 's', 'f'];
  const NAMED = { vcc_lo: 106, vcc_hi: 107, m0: 124, exec_lo: 126, exec_hi: 127 };
  const dv = new DataView(new ArrayBuffer(4));

  function esc(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  }
  function hex(v, w) { return '0x' + (v >>> 0).toString(16).padStart(w || 8, '0'); }
  function hex64(lo, hi) { return '0x' + (hi >>> 0).toString(16).padStart(8, '0') + (lo >>> 0).toString(16).padStart(8, '0'); }
  function pcHex(pc) { return (pc >>> 0).toString(16).padStart(4, '0'); }
  function popcnt(x) { x = x >>> 0; let n = 0; while (x) { x &= x - 1; n++; } return n; }

  function regName(file, idx) {
    if (file === 1) return 'v' + idx;
    if (file === 2) return 'scc';
    for (const k in NAMED) if (NAMED[k] === idx) return k;
    if (idx >= 108 && idx <= 123) return 'ttmp' + (idx - 108);
    return 's' + idx;
  }
  function parseReg(name) {
    name = String(name).trim().toLowerCase();
    let m;
    if ((m = /^v(\d+)$/.exec(name)) && +m[1] < 256) return { file: 1, idx: +m[1] };
    if ((m = /^s(\d+)$/.exec(name)) && +m[1] < 106) return { file: 0, idx: +m[1] };
    if ((m = /^ttmp(\d+)$/.exec(name)) && +m[1] < 16) return { file: 0, idx: 108 + +m[1] };
    if (name === 'exec') return { file: 0, idx: 126 };
    if (name === 'vcc') return { file: 0, idx: 106 };
    if (Object.prototype.hasOwnProperty.call(NAMED, name)) return { file: 0, idx: NAMED[name] };
    if (name === 'scc') return { file: 2, idx: 0 };
    return null;
  }

  function fmtVal(v) {
    if (v === undefined || v === null) return '?';
    v = v >>> 0;
    switch (S.fmt) {
      case 'u': return String(v);
      case 's': return String(v | 0);
      case 'f': {
        dv.setUint32(0, v);
        const f = dv.getFloat32(0);
        if (Object.is(f, -0)) return '-0.0';
        if (Number.isInteger(f) && Math.abs(f) < 1e9) return f.toFixed(1);
        return Number.isFinite(f) ? String(Number(f.toPrecision(9))) : String(f);
      }
      default: return hex(v);
    }
  }

  function prep(t) {
    const waves = t.streams.map(() => []);
    const pos = new Int32Array(t.recs.length);
    for (let i = 0; i < t.recs.length; i++) {
      const w = waves[t.recs[i][0]];
      pos[i] = w.length;
      w.push(i);
    }
    t.waves = waves;
    t.pos = pos;
    t.keyIdx = new Map();
    t.streams.forEach((s, i) => t.keyIdx.set(s.join(','), i));
    t.text = new Map();
    t.listing.forEach((l) => t.text.set(l[0], l[1]));
    t.counts = new Map();
    t.groups = new Set(t.streams.map((s) => s.slice(0, 3).join(','))).size;
    return t;
  }

  const T = D.traces.map(prep);
  const two = T.length > 1;
  const S = { t: 0, rec: -1, reg: null, fmt: 'hex', follow: true };

  const cur = () => T[S.t];
  const streamLabel = (s) => `group (${s[0]},${s[1]},${s[2]}) wave ${s[3]}`;
  const lanesOf = (w) => (w[0] === 1 ? D.pool[w[2]] : w[2]);
  const laneVal = (v, l) => (typeof v === 'number' ? v : v[l]);
  const isActive = (r, l) => ((l < 32 ? r[3] >>> l : r[4] >>> (l - 32)) & 1) === 1;
  const sameReg = (a, b) => a && b && a.file === b.file && a.idx === b.idx;

  function counts(t, s) {
    let c = t.counts.get(s);
    if (!c) {
      c = new Map();
      for (const i of t.waves[s]) {
        const pc = t.recs[i][1];
        c.set(pc, (c.get(pc) || 0) + 1);
      }
      t.counts.set(s, c);
    }
    return c;
  }

  function findWrite(r, reg) {
    let f = null;
    for (const w of r[5]) if (w[0] === reg.file && w[1] === reg.idx) f = w;
    return f;
  }

  // Value of `reg` after record `ri` executed: the latest write at or before it in the same wave.
  function valueAsOf(t, ri, reg) {
    const r = t.recs[ri];
    if (reg.file === 0 && (reg.idx === 126 || reg.idx === 127)) {
      const w = findWrite(r, reg);
      if (w) return { v: lanesOf(w), at: ri };
      return { v: reg.idx === 126 ? r[3] : r[4], at: -1 };
    }
    const list = t.waves[r[0]];
    for (let p = t.pos[ri]; p >= 0; p--) {
      const w = findWrite(t.recs[list[p]], reg);
      if (w) return { v: lanesOf(w), at: list[p] };
    }
    return null;
  }

  // Record of the other trace at the same step of the same (group, wave) stream.
  function aligned(ri) {
    if (!two || ri < 0) return null;
    const t = cur();
    const o = T[1 - S.t];
    const si = o.keyIdx.get(t.streams[t.recs[ri][0]].join(','));
    if (si === undefined) {
      return { ri: -1, t: o, why: o.shown < o.total ? `wave not in the embedded part of trace ${o.label}` : `wave not present in trace ${o.label}` };
    }
    const oi = o.waves[si][t.pos[ri]];
    if (oi === undefined) {
      return { ri: -1, t: o, why: o.shown < o.total ? `step beyond the embedded part of trace ${o.label}` : `trace ${o.label} ended early for this wave` };
    }
    return { ri: oi, t: o };
  }

  function valuesDiffer(a, b, r, activeOnly) {
    if (!a || !b) return !!a !== !!b;
    if (typeof a.v === 'number' && typeof b.v === 'number') return a.v !== b.v;
    for (let l = 0; l < 64; l++) {
      if (activeOnly && !isActive(r, l)) continue;
      if (laneVal(a.v, l) !== laneVal(b.v, l)) return true;
    }
    return false;
  }

  let msgTimer = 0;
  function flash(text) {
    $('msg').textContent = text;
    clearTimeout(msgTimer);
    msgTimer = setTimeout(() => { $('msg').textContent = ''; }, 2500);
  }

  // ---- header -------------------------------------------------------------------------------
  function renderHeader() {
    $('title').textContent = T.map((t) => t.name || '(unnamed)').join('  vs  ');
    $('summary').innerHTML = T.map((t) =>
      `<div><b>${esc(t.label)}</b> ${esc(t.name)}: ${t.total} records` +
      `${t.shown < t.total ? ` (first ${t.shown} embedded)` : ''}, ${t.groups} group(s), ${t.streams.length} wave(s), ` +
      `${t.listing.length} listing lines, wave size ${t.waveSize}</div>`).join('');
    const notes = [];
    for (const t of T) {
      if (t.shown < t.total) {
        notes.push(`Trace ${esc(t.label)} truncated: showing the first ${t.shown} of ${t.total} records (--max-records ${D.maxRecords}).`);
      }
    }
    if (D.programDiffers) notes.push('Warning: the two traces were produced from different program code; records are still compared.');
    $('notes').innerHTML = notes.map((n) => `<div class="note">${n}</div>`).join('');
    const b = $('banner');
    if (two) {
      b.hidden = false;
      if (D.diff) {
        const reach = D.diff.ia !== null || D.diff.ib !== null;
        b.innerHTML = `<b>First difference</b> (${esc(D.diff.kind)}): <code>${esc(D.diff.text)}</code>` +
          (reach ? '<button id="banner-go">go (d)</button>' : ' <i>(beyond the embedded records)</i>');
        $('b-diff').hidden = !reach;
        if (reach) $('banner-go').addEventListener('click', gotoDiff);
      } else {
        b.className = 'same';
        b.innerHTML = '<b>Traces are identical</b> (aligned per group/wave).';
      }
    }
    if (two) {
      $('trace-pick-wrap').hidden = false;
      $('trace-pick').innerHTML = T.map((t, i) => `<option value="${i}">${esc(t.label)}: ${esc(t.name)}</option>`).join('');
    }
    const names = [];
    for (let i = 0; i < 256; i++) names.push('v' + i);
    for (let i = 0; i < 106; i++) names.push('s' + i);
    names.push('vcc_lo', 'vcc_hi', 'exec_lo', 'exec_hi', 'm0', 'scc');
    for (let i = 0; i < 16; i++) names.push('ttmp' + i);
    $('reg-names').innerHTML = names.map((n) => `<option value="${n}">`).join('');
  }

  function rebuildWavePick() {
    const t = cur();
    $('wave-pick').innerHTML = t.streams.map((s, i) => `<option value="${i}">${streamLabel(s)} (${t.waves[i].length})</option>`).join('');
  }

  // ---- listing ------------------------------------------------------------------------------
  let listingKey = '';
  let rowByPc = new Map();
  let curRow = null;
  function diffStreamMatches(t, s) {
    const d = D.diff;
    if (!d || d.tag === 'code' || s < 0) return false;
    const k = t.streams[s];
    return k[0] === d.group[0] && k[1] === d.group[1] && k[2] === d.group[2] && k[3] === d.wave;
  }
  function renderListing() {
    const t = cur();
    const s = S.rec >= 0 ? t.recs[S.rec][0] : -1;
    const key = S.t + ':' + s;
    if (key === listingKey) return;
    listingKey = key;
    const c = s >= 0 ? counts(t, s) : new Map();
    const pcs = new Set(t.listing.map((l) => l[0]));
    for (const pc of c.keys()) pcs.add(pc);
    const dpc = diffStreamMatches(t, s) ? D.diff.pc : -1;
    const rows = Array.from(pcs).sort((x, y) => x - y).map((pc) => {
      const n = c.get(pc) || 0;
      const txt = t.text.has(pc) ? t.text.get(pc) : '(not in listing)';
      const cls = 'row' + (n ? '' : ' unexec') + (pc === dpc ? ' dpc' : '');
      return `<div class="${cls}" data-pc="${pc}"><span class="pc">${pcHex(pc)}</span><span class="cnt">${n}</span><span class="txt">${esc(txt)}</span></div>`;
    });
    $('listing').innerHTML = rows.join('');
    rowByPc = new Map();
    for (const el of $('listing').children) rowByPc.set(+el.dataset.pc, el);
    curRow = null;
  }
  function highlightPc() {
    if (curRow) curRow.classList.remove('cur');
    curRow = S.rec >= 0 ? rowByPc.get(cur().recs[S.rec][1]) || null : null;
    if (curRow) {
      curRow.classList.add('cur');
      const box = $('listing');
      const top = curRow.offsetTop - box.offsetTop;
      if (top < box.scrollTop || top + curRow.offsetHeight > box.scrollTop + box.clientHeight) {
        box.scrollTop = Math.max(0, top - box.clientHeight / 3);
      }
    }
  }

  // ---- record details ------------------------------------------------------------------------
  function recLink(ri, text) { return `<span class="reglink" data-rec="${ri}">${esc(text)}</span>`; }

  function renderRecInfo() {
    const t = cur();
    const el = $('rec-info');
    if (S.rec < 0) { el.innerHTML = '<span class="empty">no records</span>'; return; }
    const r = t.recs[S.rec];
    const list = t.waves[r[0]];
    let h = `<div>trace ${esc(t.label)}, record #${S.rec} of ${t.shown}, ${streamLabel(t.streams[r[0]])}, ` +
      `step ${t.pos[S.rec]} of ${list.length}</div>` +
      `<div class="dis">${pcHex(r[1])}: ${esc(t.text.has(r[1]) ? t.text.get(r[1]) : '(not in listing)')}</div>` +
      `<div>visit ${r[2]} (of ${counts(t, r[0]).get(r[1])} in this wave), EXEC ${hex64(r[3], r[4])} (${popcnt(r[3]) + popcnt(r[4])} active)</div>`;
    const al = aligned(S.rec);
    if (al) {
      if (al.ri < 0) {
        h += `<div class="bad">${esc(al.why)}</div>`;
      } else {
        const o = al.t.recs[al.ri];
        h += `<div class="other">aligned: trace ${esc(al.t.label)} record #${al.ri}, pc ${pcHex(o[1])} visit ${o[2]}, EXEC ${hex64(o[3], o[4])}</div>`;
        if (o[1] !== r[1] || o[2] !== r[2]) h += '<div class="bad">control flow differs at this step</div>';
        else if (o[3] !== r[3] || o[4] !== r[4]) h += '<div class="bad">EXEC differs at this step</div>';
      }
    }
    el.innerHTML = h;
  }

  function renderWrites() {
    const t = cur();
    const el = $('writes');
    if (S.rec < 0) { el.innerHTML = ''; return; }
    const r = t.recs[S.rec];
    if (!r[5].length) { el.innerHTML = '<span class="empty">no register writes</span>'; return; }
    const al = aligned(S.rec);
    let h = `<table><tr><th>register</th><th>value</th>${two ? `<th>vs ${esc(T[1 - S.t].label)}</th>` : ''}</tr>`;
    for (const w of r[5]) {
      const reg = { file: w[0], idx: w[1] };
      const name = regName(w[0], w[1]);
      const v = lanesOf(w);
      let val;
      if (w[0] !== 1) val = fmtVal(v);
      else if (typeof v === 'number') val = `all lanes ${fmtVal(v)}`;
      else val = `64 lanes (lane0 ${fmtVal(v[0])})`;
      let cmp = '';
      let cls = '';
      if (two) {
        if (!al || al.ri < 0) cmp = 'n/a';
        else {
          const o = valueAsOf(al.t, al.ri, reg);
          const d = valuesDiffer({ v }, o, r, true);
          cmp = !o ? 'never written' : d ? (w[0] === 1 ? 'differs' : fmtVal(o.v)) : 'same';
          if (d) cls = ' class="diff"';
        }
      }
      h += `<tr${cls}><td><span class="reglink${sameReg(reg, S.reg) ? ' sel' : ''}" data-reg="${name}">${name}</span></td>` +
        `<td>${val}</td>${two ? `<td>${cmp}</td>` : ''}</tr>`;
    }
    el.innerHTML = h + '</table>';
  }

  function renderGrid() {
    const t = cur();
    const el = $('grid');
    if (S.rec < 0 || !S.reg) {
      $('grid-title').textContent = 'register';
      el.innerHTML = '<span class="empty">choose a register</span>';
      return;
    }
    const name = regName(S.reg.file, S.reg.idx);
    $('grid-title').textContent = `${name} as of this record`;
    const r = t.recs[S.rec];
    const a = valueAsOf(t, S.rec, S.reg);
    const al = aligned(S.rec);
    const o = al && al.ri >= 0 ? valueAsOf(al.t, al.ri, S.reg) : null;
    let other = '';
    if (al) {
      if (al.ri < 0) other = esc(al.why);
      else if (!o) other = `trace ${esc(al.t.label)}: never written`;
      else if (!a) other = `trace ${esc(al.t.label)}: written`;
      else if (valuesDiffer(a, o, r, false)) {
        if (S.reg.file === 1) {
          let n = 0;
          for (let l = 0; l < 64; l++) if (laneVal(a.v, l) !== laneVal(o.v, l)) n++;
          other = `trace ${esc(al.t.label)}: ${n} lane(s) differ (highlighted; hover for the other value)`;
        } else other = `trace ${esc(al.t.label)}: ${fmtVal(o.v)}`;
      } else other = `trace ${esc(al.t.label)}: same`;
    }
    if (!a) {
      el.innerHTML = `<span class="empty">never written in this wave up to this record</span>${other ? `<div class="origin">${other}</div>` : ''}`;
      return;
    }
    let origin;
    if (a.at === S.rec) origin = 'written by this record';
    else if (a.at >= 0) {
      const w = t.recs[a.at];
      origin = `last written by ${recLink(a.at, `record #${a.at}`)} (pc ${pcHex(w[1])}, visit ${w[2]})`;
    } else origin = 'EXEC before this instruction (not written by it)';
    const d = D.diff;
    const hitLane = d && d.lane !== null && d.reg === name && ((S.t === 0 && d.ia === S.rec) || (S.t === 1 && d.ib === S.rec)) ? d.lane : -1;
    let h;
    if (S.reg.file === 1) {
      h = '<table>';
      for (let row = 0; row < 8; row++) {
        h += '<tr>';
        for (let col = 0; col < 8; col++) {
          const l = row * 8 + col;
          const v = laneVal(a.v, l);
          const cls = [];
          if (!isActive(r, l)) cls.push('off');
          let title = `lane ${l}${isActive(r, l) ? '' : ' (inactive)'}: ${hex(v)}`;
          if (o && laneVal(o.v, l) !== v) {
            cls.push('diff');
            title += `; trace ${al.t.label}: ${fmtVal(laneVal(o.v, l))}`;
          }
          if (l === hitLane) cls.push('lane-hit');
          h += `<td class="${cls.join(' ')}" title="${esc(title)}"><span class="ln">${l}</span><span class="val">${fmtVal(v)}</span></td>`;
        }
        h += '</tr>';
      }
      h += '</table>';
    } else {
      const differs = o && o.v !== a.v;
      h = `<span class="scalar${differs ? ' diff' : ''}">${name} = ${fmtVal(a.v)}</span>`;
    }
    el.innerHTML = `${h}<div class="origin">${origin}</div>${other ? `<div class="origin">${other}</div>` : ''}`;
  }

  function renderMem() {
    const t = cur();
    const el = $('mem');
    if (S.rec < 0) { el.innerHTML = ''; return; }
    const m = t.recs[S.rec][6];
    if (!m.length) { el.innerHTML = '<span class="empty">no memory accesses</span>'; return; }
    const al = aligned(S.rec);
    const om = al && al.ri >= 0 ? al.t.recs[al.ri][6] : null;
    let h = '<table><tr><th>#</th><th>op</th><th>space</th><th>lane</th><th>size</th><th>address</th><th>value</th></tr>';
    m.forEach((a, i) => {
      const differs = two && (!om || !om[i] || om[i].join() !== a.join());
      const val = a[3] <= 4 ? fmtVal(parseInt(a[5], 16)) : '0x' + a[5].padStart(16, '0');
      let title = '';
      if (differs && om && om[i]) title = ` title="${esc(`trace ${al.t.label}: ${OPS[om[i][0]]} ${SPACES[om[i][1]]} lane ${om[i][2]} size ${om[i][3]} addr 0x${om[i][4]} value 0x${om[i][5]}`)}"`;
      h += `<tr${differs ? ' class="diff"' : ''}${title}><td>${i}</td><td>${OPS[a[0]] || a[0]}</td><td>${SPACES[a[1]] || a[1]}</td>` +
        `<td>${a[2] === 255 ? 'scalar' : a[2]}</td><td>${a[3]}</td><td>0x${a[4]}</td><td>${val}</td></tr>`;
    });
    if (om && om.length > m.length) h += `<tr class="diff"><td colspan="7">trace ${esc(al.t.label)} has ${om.length - m.length} more access(es)</td></tr>`;
    el.innerHTML = h + '</table>';
  }

  function render() {
    renderListing();
    highlightPc();
    if (S.rec >= 0) {
      $('wave-pick').value = String(cur().recs[S.rec][0]);
      $('goto').value = String(S.rec);
    }
    $('trace-pick').value = String(S.t);
    $('reg').value = S.reg ? regName(S.reg.file, S.reg.idx) : '';
    $('fmt').value = S.fmt;
    renderRecInfo();
    renderWrites();
    renderGrid();
    renderMem();
  }

  // ---- navigation ----------------------------------------------------------------------------
  function setRec(ri, keepReg) {
    S.rec = ri;
    if (!keepReg && S.follow && ri >= 0) {
      const ws = cur().recs[ri][5];
      if (ws.length) S.reg = { file: ws[0][0], idx: ws[0][1] };
    }
  }
  function go(ri, keepReg) { setRec(ri, keepReg); render(); }
  function waveList() { const t = cur(); return S.rec >= 0 ? t.waves[t.recs[S.rec][0]] : []; }
  function step(d) {
    if (S.rec < 0) return;
    const p = cur().pos[S.rec] + d;
    const list = waveList();
    if (p >= 0 && p < list.length) go(list[p]);
    else flash(d > 0 ? 'last instruction of this wave' : 'first instruction of this wave');
  }
  function stepVisit(d) {
    if (S.rec < 0) return;
    const t = cur();
    const list = waveList();
    const pc = t.recs[S.rec][1];
    for (let p = t.pos[S.rec] + d; p >= 0 && p < list.length; p += d) {
      if (t.recs[list[p]][1] === pc) return go(list[p]);
    }
    flash(d > 0 ? 'no later visit of this pc' : 'no earlier visit of this pc');
  }
  function edge(last) {
    const list = waveList();
    if (list.length) go(last ? list[list.length - 1] : list[0]);
  }
  function jumpToPc(pc) {
    const t = cur();
    for (const i of waveList()) if (t.recs[i][1] === pc) return go(i);
    flash(`pc ${pcHex(pc)} is not executed by this wave`);
  }
  function switchTrace(nt) {
    if (nt === S.t || !T[nt]) return;
    const al = aligned(S.rec);
    S.t = nt;
    rebuildWavePick();
    listingKey = '';
    if (al && al.ri >= 0) go(al.ri, true);
    else go(T[nt].recs.length ? 0 : -1, true);
  }
  function gotoDiff() {
    const d = D.diff;
    if (!d) return;
    let nt;
    let ri;
    if (d.ia !== null) { nt = 0; ri = d.ia; } else if (d.ib !== null) { nt = 1; ri = d.ib; } else { flash('first difference is not in the embedded records'); return; }
    if (nt !== S.t) { S.t = nt; rebuildWavePick(); listingKey = ''; }
    if (d.reg) {
      const reg = parseReg(d.reg === 'exec' ? (d.lane !== null && d.lane >= 32 ? 'exec_hi' : 'exec_lo') : d.reg);
      if (reg) { S.reg = reg; S.follow = false; $('follow').checked = false; }
    }
    go(ri, true);
  }

  // ---- events --------------------------------------------------------------------------------
  $('b-first').addEventListener('click', () => edge(false));
  $('b-last').addEventListener('click', () => edge(true));
  $('b-prev').addEventListener('click', () => step(-1));
  $('b-next').addEventListener('click', () => step(1));
  $('b-prev-visit').addEventListener('click', () => stepVisit(-1));
  $('b-next-visit').addEventListener('click', () => stepVisit(1));
  $('b-diff').addEventListener('click', gotoDiff);
  $('wave-pick').addEventListener('change', (e) => {
    const list = cur().waves[+e.target.value];
    if (list && list.length) go(list[0]);
    e.target.blur();
  });
  $('trace-pick').addEventListener('change', (e) => { switchTrace(+e.target.value); e.target.blur(); });
  $('fmt').addEventListener('change', (e) => { S.fmt = e.target.value; render(); e.target.blur(); });
  $('follow').addEventListener('change', (e) => { S.follow = e.target.checked; });
  $('goto').addEventListener('change', (e) => {
    const n = Math.floor(+e.target.value);
    if (n >= 0 && n < cur().recs.length) go(n);
    else flash('no such record');
  });
  $('reg').addEventListener('change', (e) => {
    const reg = parseReg(e.target.value);
    if (!reg) { flash(`unknown register "${e.target.value}"`); return; }
    S.reg = reg;
    S.follow = false;
    $('follow').checked = false;
    render();
  });
  $('listing').addEventListener('click', (e) => {
    const row = e.target.closest('.row');
    if (row) jumpToPc(+row.dataset.pc);
  });
  const onLink = (e) => {
    const el = e.target.closest('.reglink');
    if (!el) return;
    if (el.dataset.reg) {
      S.reg = parseReg(el.dataset.reg);
      render();
    } else if (el.dataset.rec) go(+el.dataset.rec, true);
  };
  $('writes').addEventListener('click', onLink);
  $('grid').addEventListener('click', onLink);
  document.addEventListener('keydown', (e) => {
    const tag = e.target && e.target.tagName;
    if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA') return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    let handled = true;
    switch (e.key) {
      case 'ArrowRight': case 'l': step(1); break;
      case 'ArrowLeft': case 'h': step(-1); break;
      case 'ArrowDown': case 'j': stepVisit(1); break;
      case 'ArrowUp': case 'k': stepVisit(-1); break;
      case 'Home': edge(false); break;
      case 'End': edge(true); break;
      case 'd': gotoDiff(); break;
      case 't': if (two) switchTrace(1 - S.t); break;
      case 'f': S.fmt = FMTS[(FMTS.indexOf(S.fmt) + 1) % FMTS.length]; render(); break;
      default: handled = false;
    }
    if (handled) e.preventDefault();
  });

  renderHeader();
  rebuildWavePick();
  setRec(cur().recs.length ? 0 : -1);
  render();
})();
