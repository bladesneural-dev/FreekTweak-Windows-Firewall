// FreekTweak frontend. Talks to the Rust core through Tauri's invoke bridge.
const TAURI = window.__TAURI__ || {};
const invoke = TAURI.core ? TAURI.core.invoke : async () => { throw new Error("Tauri not available"); };
const dialog = TAURI.dialog;

// ---------- i18n ----------
let STRINGS = {};
let LANG = localStorage.getItem("wg.lang") || "ru";

async function loadLang(lang) {
  const res = await fetch(`locales/${lang}.json`);
  STRINGS = await res.json();
  LANG = lang;
  localStorage.setItem("wg.lang", lang);
  applyI18n();
}
function t(key) {
  return STRINGS[key] || key;
}
function applyI18n() {
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.getAttribute("data-i18n"));
  });
  document.querySelectorAll("[data-i18n-title]").forEach((el) => {
    el.title = t(el.getAttribute("data-i18n-title"));
  });
  document.querySelectorAll(".lang-btn").forEach((b) =>
    b.classList.toggle("active", b.dataset.lang === LANG)
  );
}

// ---------- helpers ----------
// Skip polling/rendering while the window is hidden or minimized to tray —
// the webview keeps running timers otherwise and burns CPU for nothing.
let PAGE_HIDDEN = document.hidden;
document.addEventListener("visibilitychange", () => {
  PAGE_HIDDEN = document.hidden;
});

let toastTimer = null;
function toast(msg, kind = "ok") {
  const el = document.getElementById("toast");
  el.textContent = msg;
  el.className = `toast ${kind}`;
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.add("hidden"), 2600);
}

async function call(cmd, args) {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    const msg = String(e || "");
    if (msg.toLowerCase().includes("administrator") || msg.includes("access")) {
      toast(t("toast.needAdmin"), "err");
    } else {
      toast(`${t("toast.error")}: ${msg}`, "err");
    }
    throw e;
  }
}

function stateClass(s) {
  if (s === "on") return "ok";
  if (s === "off") return "bad";
  return "warn";
}
function esc(s) {
  return String(s).replace(/[&<>"]/g, (c) =>
    ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c])
  );
}

function fmtRate(bytesPerSec) {
  const b = Math.max(0, bytesPerSec);
  if (b < 1024) return `${b.toFixed(0)} B/s`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB/s`;
  if (b < 1024 * 1024 * 1024) return `${(b / 1024 / 1024).toFixed(2)} MB/s`;
  return `${(b / 1024 / 1024 / 1024).toFixed(2)} GB/s`;
}
function fmtBytes(b) {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  if (b < 1024 * 1024 * 1024) return `${(b / 1024 / 1024).toFixed(1)} MB`;
  return `${(b / 1024 / 1024 / 1024).toFixed(2)} GB`;
}

// ---------- Live traffic graph (GlassWire-style) ----------
const DL = { line: "#5b8cff", top: "rgba(91,140,255,0.42)", bot: "rgba(91,140,255,0.03)" };
const UL = { line: "#e0459a", top: "rgba(224,69,154,0.38)", bot: "rgba(224,69,154,0.02)" };

function hhmmss(ts) {
  const d = new Date(ts);
  const p = (n) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}
function hhmm(ts) {
  const d = new Date(ts);
  const p = (n) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}`;
}

class GlassGraph {
  constructor(main, nav) {
    this.main = main;
    this.nav = nav;
    this.mctx = main.getContext("2d");
    this.nctx = nav.getContext("2d");
    this.maxHist = 3600;          // up to 1h of 1s samples
    this.samples = [];            // {t, d, u}
    this.windowSec = 300;         // visible window (5 min default)
    this.offsetSec = 0;          // 0 = live (right edge = now)
    this.prev = null;
    this.timer = null;
    this.raf = null;
    this.onStats = null;
    this.onScale = null;
    this.drag = null;
    this._bindNav();
    this._resizeAll();
    this._ro = new ResizeObserver(() => this._resizeAll());
    this._ro.observe(main);
    this._ro.observe(nav);
  }
  _fit(canvas, ctx) {
    const dpr = window.devicePixelRatio || 1;
    const r = canvas.getBoundingClientRect();
    canvas.width = Math.max(1, r.width * dpr);
    canvas.height = Math.max(1, r.height * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return { w: r.width, h: r.height };
  }
  _resizeAll() {
    const m = this._fit(this.main, this.mctx);
    this.mw = m.w; this.mh = m.h;
    const n = this._fit(this.nav, this.nctx);
    this.nw = n.w; this.nh = n.h;
  }
  setWindow(sec) {
    this.windowSec = sec;
    this.offsetSec = 0; // snap to live
  }
  _now() {
    return this.samples.length ? this.samples[this.samples.length - 1].t : Date.now();
  }
  async start() {
    const sample = async () => {
      try {
        const c = await invoke("net_counters");
        const now = performance.now();
        if (this.prev) {
          const dt = (now - this.prev.t) / 1000;
          const d = Math.max(0, (c.rx - this.prev.rx) / dt);
          const u = Math.max(0, (c.tx - this.prev.tx) / dt);
          this.samples.push({ t: Date.now(), d, u });
          if (this.samples.length > this.maxHist) this.samples.shift();
          if (this.onStats) this.onStats(d, u, c.rx, c.tx);
        }
        this.prev = { rx: c.rx, tx: c.tx, t: now };
      } catch {}
    };
    await sample();
    this.timer = setInterval(sample, 1000);
    const loop = () => {
      if (!PAGE_HIDDEN) this._draw(); // sampling continues; painting pauses
      this.raf = requestAnimationFrame(loop);
    };
    loop();
  }
  stop() {
    if (this.timer) clearInterval(this.timer);
    if (this.raf) cancelAnimationFrame(this.raf);
    if (this._ro) this._ro.disconnect();
    if (this._navHandlers) {
      window.removeEventListener("mousemove", this._navHandlers.move);
      window.removeEventListener("mouseup", this._navHandlers.up);
      window.removeEventListener("touchmove", this._navHandlers.move);
      window.removeEventListener("touchend", this._navHandlers.up);
    }
    this.timer = this.raf = null;
  }
  // window [t0,t1] currently shown in the main graph
  _window() {
    const now = Date.now();
    const t1 = now - this.offsetSec * 1000;
    const t0 = t1 - this.windowSec * 1000;
    return [t0, t1];
  }
  _spline(ctx, pts, w, h, max, col, fill) {
    if (pts.length < 2) return;
    const y = (v) => h - (v / max) * (h - 10) - 3;
    const line = () => {
      ctx.beginPath();
      ctx.moveTo(pts[0].x, y(pts[0].v));
      for (let i = 1; i < pts.length; i++) {
        const cx = (pts[i - 1].x + pts[i].x) / 2;
        ctx.bezierCurveTo(cx, y(pts[i - 1].v), cx, y(pts[i].v), pts[i].x, y(pts[i].v));
      }
    };
    line();
    ctx.lineTo(pts[pts.length - 1].x, h);
    ctx.lineTo(pts[0].x, h);
    ctx.closePath();
    const g = ctx.createLinearGradient(0, 0, 0, h);
    g.addColorStop(0, fill.top);
    g.addColorStop(1, fill.bot);
    ctx.fillStyle = g;
    ctx.fill();
    line();
    ctx.lineWidth = 1.8;
    ctx.strokeStyle = col;
    ctx.stroke();
  }
  _draw() {
    this._drawMain();
    this._drawNav();
  }
  _drawMain() {
    const ctx = this.mctx, w = this.mw, h = this.mh;
    ctx.clearRect(0, 0, w, h);
    const [t0, t1] = this._window();
    const span = t1 - t0;
    const inWin = this.samples.filter((s) => s.t >= t0 - 2000 && s.t <= t1 + 2000);
    let max = 1024;
    inWin.forEach((s) => { max = Math.max(max, s.d, s.u); });
    max *= 1.15;
    // horizontal grid
    ctx.strokeStyle = "rgba(255,255,255,0.045)";
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i++) {
      const gy = (h / 4) * i;
      ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(w, gy); ctx.stroke();
    }
    // time ticks (vertical) + labels
    ctx.fillStyle = "rgba(180,190,205,0.55)";
    ctx.font = "11px 'Segoe UI', sans-serif";
    ctx.textAlign = "center";
    const ticks = 5;
    for (let i = 1; i < ticks; i++) {
      const gx = (w / ticks) * i;
      ctx.strokeStyle = "rgba(255,255,255,0.045)";
      ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, h - 16); ctx.stroke();
      const tt = t0 + (span * i) / ticks;
      ctx.fillText(span <= 10 * 60 * 1000 ? hhmmss(tt) : hhmm(tt), gx, h - 3);
    }
    const toPts = (key) =>
      inWin.map((s) => ({ x: ((s.t - t0) / span) * w, v: s[key] }));
    this._spline(ctx, toPts("u"), w, h - 16, max, UL.line, UL);
    this._spline(ctx, toPts("d"), w, h - 16, max, DL.line, DL);
    if (this.onScale) this.onScale(max / 1.15);
  }
  _drawNav() {
    const ctx = this.nctx, w = this.nw, h = this.nh;
    ctx.clearRect(0, 0, w, h);
    if (this.samples.length < 2) return;
    const t0 = this.samples[0].t;
    const t1 = this.samples[this.samples.length - 1].t;
    const span = Math.max(1, t1 - t0);
    let max = 1024;
    this.samples.forEach((s) => { max = Math.max(max, s.d, s.u); });
    max *= 1.15;
    const toPts = (key) =>
      this.samples.map((s) => ({ x: ((s.t - t0) / span) * w, v: s[key] }));
    this._spline(ctx, toPts("u"), w, h, max, UL.line, UL);
    this._spline(ctx, toPts("d"), w, h, max, DL.line, DL);
    // selection window rectangle
    const [wt0, wt1] = this._window();
    const sx = Math.max(0, ((wt0 - t0) / span) * w);
    const ex = Math.min(w, ((wt1 - t0) / span) * w);
    ctx.fillStyle = "rgba(91,140,255,0.12)";
    ctx.fillRect(sx, 0, Math.max(2, ex - sx), h);
    ctx.strokeStyle = "rgba(160,180,220,0.6)";
    ctx.lineWidth = 1;
    ctx.strokeRect(sx + 0.5, 0.5, Math.max(2, ex - sx) - 1, h - 1);
    // handles
    ctx.fillStyle = "rgba(200,210,230,0.85)";
    [sx, ex].forEach((x) => {
      ctx.beginPath();
      ctx.arc(x, h / 2, 5, 0, Math.PI * 2);
      ctx.fill();
    });
    this._nav = { t0, t1, span, sx, ex };
  }
  _bindNav() {
    const pos = (e) => {
      const r = this.nav.getBoundingClientRect();
      return (e.touches ? e.touches[0].clientX : e.clientX) - r.left;
    };
    const down = (e) => {
      if (!this._nav) return;
      const x = pos(e);
      const { sx, ex } = this._nav;
      let mode = "pan";
      if (Math.abs(x - sx) < 8) mode = "left";
      else if (Math.abs(x - ex) < 8) mode = "right";
      else if (x < sx || x > ex) mode = "jump";
      this.drag = { mode, x };
      this._applyDrag(x);
      e.preventDefault();
    };
    const move = (e) => { if (this.drag) this._applyDrag(pos(e)); };
    const up = () => { this.drag = null; };
    this.nav.addEventListener("mousedown", down);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    this.nav.addEventListener("touchstart", down, { passive: false });
    window.addEventListener("touchmove", move, { passive: false });
    window.addEventListener("touchend", up);
    this._navHandlers = { move, up };
  }
  _applyDrag(x) {
    if (!this._nav || !this.drag) return;
    const { t0, t1, span, sx, ex } = this._nav;
    const w = this.nw;
    const tAt = (px) => t0 + (px / w) * span;
    const now = Date.now();
    if (this.drag.mode === "left") {
      const nt0 = Math.min(tAt(x), tAt(ex) - 5000);
      this.windowSec = (tAt(ex) - nt0) / 1000;
      this.offsetSec = (now - tAt(ex)) / 1000;
    } else if (this.drag.mode === "right") {
      const nt1 = Math.max(tAt(x), tAt(sx) + 5000);
      this.windowSec = (nt1 - tAt(sx)) / 1000;
      this.offsetSec = Math.max(0, (now - nt1) / 1000);
    } else {
      // pan / jump: center window on x
      const half = (this.windowSec * 1000) / 2;
      const center = tAt(x);
      const nt1 = Math.min(t1, center + half);
      this.offsetSec = Math.max(0, (now - nt1) / 1000);
    }
  }
}

let graph = null;
function stopGraph() {
  if (graph) {
    graph.stop();
    graph = null;
  }
}

// ---------- views ----------
const views = {};

// Dashboard = GlassWire-style graph screen
const RANGES = [
  { key: "unlim", sec: Infinity },
  { key: "month", sec: 2592000 },
  { key: "week", sec: 604800 },
  { key: "d1", sec: 86400 },
  { key: "h3", sec: 10800 },
  { key: "m5", sec: 300 },
];
let curRange = "m5";
let curSub = "all";

views.dashboard = async (root) => {
  const rangeBtns = RANGES.map(
    (r) =>
      `<button class="range-btn ${r.key === curRange ? "active" : ""}" data-range="${r.key}">${t("range." + r.key)}</button>`
  ).join("");

  root.innerHTML = `
    <div class="gw">
      <div class="gw-subtabs">
        <button class="sub ${curSub === "all" ? "active" : ""}" data-sub="all">${t("sub.all")}</button>
        <button class="sub ${curSub === "apps" ? "active" : ""}" data-sub="apps">${t("sub.apps")}</button>
        <button class="sub ${curSub === "conns" ? "active" : ""}" data-sub="conns">${t("nav.monitor")}</button>
        <button class="sub ${curSub === "traffic" ? "active" : ""}" data-sub="traffic">${t("sub.traffic")}</button>
        <div class="spacer"></div>
        <div class="ranges ${curSub === "all" ? "" : "hidden"}" id="rangesBar">${rangeBtns}</div>
      </div>

      <div class="gw-body" id="gwBody"></div>
    </div>
  `;

  const body = root.querySelector("#gwBody");

  const drawGraph = async () => {
    body.innerHTML = `
      <div class="graph-wrap">
        <div class="yscale" id="yscale">—</div>
        <canvas id="traffic" class="traffic"></canvas>
        <div class="legend">
          <span class="lg lg-down"><span class="lg-dot"></span>${t("graph.down")} <b id="dVal">0 B/s</b></span>
          <span class="lg lg-up"><span class="lg-dot"></span>${t("graph.up")} <b id="uVal">0 B/s</b></span>
          <span class="lg-total" id="tVal">↓ 0 B · ↑ 0 B</span>
        </div>
      </div>
      <div class="nav-wrap">
        <canvas id="navcanvas" class="navcanvas"></canvas>
      </div>
    `;
    stopGraph();
    graph = new GlassGraph(
      body.querySelector("#traffic"),
      body.querySelector("#navcanvas")
    );
    graph.setWindow(RANGES.find((r) => r.key === curRange).sec);
    const dVal = body.querySelector("#dVal");
    const uVal = body.querySelector("#uVal");
    const tVal = body.querySelector("#tVal");
    const yscale = body.querySelector("#yscale");
    graph.onStats = (dr, ur, rx, tx) => {
      dVal.textContent = fmtRate(dr);
      uVal.textContent = fmtRate(ur);
      tVal.textContent = `↓ ${fmtBytes(rx)} · ↑ ${fmtBytes(tx)}`;
    };
    graph.onScale = (peak) => { yscale.textContent = fmtRate(peak); };
    await graph.start();
  };

  const drawTraffic = async () => {
    const c = await invoke("net_counters").catch(() => ({ rx: 0, tx: 0 }));
    const conns = await invoke("monitor_snapshot").catch(() => []);
    const est = conns.filter((x) => x.state === "ESTABLISHED").length;
    body.innerHTML = `
      <div class="chips">
        <div class="chip"><div class="chip-ico info">↓</div><div class="chip-body">
          <span class="chip-val info">${fmtBytes(c.rx)}</span><span class="chip-lbl">${t("graph.down")}</span></div></div>
        <div class="chip"><div class="chip-ico" style="color:var(--up);background:rgba(224,69,154,.12)">↑</div><div class="chip-body">
          <span class="chip-val" style="color:var(--up)">${fmtBytes(c.tx)}</span><span class="chip-lbl">${t("graph.up")}</span></div></div>
        <div class="chip"><div class="chip-ico ok">◉</div><div class="chip-body">
          <span class="chip-val ok">${est}</span><span class="chip-lbl">${t("dash.connections")}</span></div></div>
        <div class="chip"><div class="chip-ico warn">Σ</div><div class="chip-body">
          <span class="chip-val warn">${conns.length}</span><span class="chip-lbl">${t("sub.total")}</span></div></div>
      </div>
      <div class="card quick-card">
        <div><h3>${t("dash.quick")}</h3><p class="hint" style="margin-top:4px">${t("dash.quickDesc")}</p></div>
        <div class="toolbar" style="margin:0">
          <button class="btn primary" id="qPrivacy">${t("dash.quickPrivacy")}</button>
          <button class="btn" id="qHosts">${t("dash.quickHosts")}</button>
        </div>
      </div>`;
    body.querySelector("#qPrivacy").onclick = async () => {
      await call("privacy_recommended"); toast(t("toast.applied"));
    };
    body.querySelector("#qHosts").onclick = async () => {
      await call("hosts_apply", { telemetry: true, ads: true, trackers: true });
      toast(t("toast.applied"));
    };
  };

  const renderSub = () => {
    // clean up timers from the previous sub-tab
    stopGraph();
    if (monTimer) { clearInterval(monTimer); monTimer = null; }
    const rb = root.querySelector("#rangesBar");
    if (rb) rb.classList.toggle("hidden", curSub !== "all");
    if (curSub === "all") return drawGraph();
    if (curSub === "apps") return views.stats(body);
    if (curSub === "conns") return views.monitor(body);
    return drawTraffic();
  };

  root.querySelectorAll("[data-sub]").forEach((b) => {
    b.onclick = () => {
      curSub = b.dataset.sub;
      root.querySelectorAll("[data-sub]").forEach((x) =>
        x.classList.toggle("active", x === b)
      );
      renderSub();
    };
  });
  root.querySelectorAll("[data-range]").forEach((b) => {
    b.onclick = () => {
      curRange = b.dataset.range;
      root.querySelectorAll("[data-range]").forEach((x) =>
        x.classList.toggle("active", x === b)
      );
      if (graph && curSub === "all")
        graph.setWindow(RANGES.find((r) => r.key === curRange).sec);
    };
  });

  await renderSub();
};

// Firewall — GlassWire-style app list with flame block toggles
let fwFilter = "";
views.firewall = async (root) => {
  const [fwOn, rules, apps] = await Promise.all([
    invoke("firewall_enabled").catch(() => "unknown"),
    invoke("firewall_list").catch(() => []),
    invoke("app_stats").catch(() => []),
  ]);

  // Merge blocked rules + running apps, keyed by lowercase path (or name).
  const map = new Map();
  rules.forEach((r) => {
    const k = (r.path || r.name).toLowerCase();
    map.set(k, { name: r.name, path: r.path, blocked: r.block_out || r.block_in, active: false });
  });
  apps.forEach((a) => {
    if (!a.path) return;
    const k = a.path.toLowerCase();
    const e = map.get(k) || { name: a.process, path: a.path, blocked: false, active: false };
    e.active = a.active;
    e.name = a.process || e.name;
    map.set(k, e);
  });
  let list = [...map.values()];
  if (fwFilter) {
    const f = fwFilter.toLowerCase();
    list = list.filter((a) => a.name.toLowerCase().includes(f) || a.path.toLowerCase().includes(f));
  }
  const blocked = list.filter((a) => a.blocked).sort((a, b) => a.name.localeCompare(b.name));
  const allowed = list.filter((a) => !a.blocked).sort((a, b) => a.name.localeCompare(b.name));

  const rowHtml = (a) => `
    <div class="fw-row" data-path="${esc(a.path)}">
      <button class="flame ${a.blocked ? "on" : ""}" title="${a.blocked ? t("action.unblock") : t("action.block")}">🔥</button>
      <div class="fw-app">
        <span class="fw-name">${esc(a.name)}</span>
        <span class="fw-path">${esc(a.path)}</span>
      </div>
      ${a.active ? `<span class="pill est">${t("dash.active")}</span>` : ""}
    </div>`;

  root.innerHTML = `
    <div class="fw-top">
      <div class="fw-title">
        <span>${t("fw.title")}</span>
        <span class="fw-state ${fwOn === "on" ? "on" : "off"}" id="fwState">${fwOn === "on" ? "ON" : "OFF"}</span>
      </div>
      <div class="spacer"></div>
      <input class="search" id="fwSearch" placeholder="${t("fw.search")}" value="${esc(fwFilter)}">
      <button class="btn sm" id="addApp">${t("action.addApp")}</button>
      <button class="btn danger sm" id="clearRules">${t("action.clearRules")}</button>
    </div>
    <p class="hint" style="margin-bottom:14px">${t("fw.desc")}</p>

    <div class="section-title">${t("fw.blockedGroup")} <span class="count">${blocked.length}</span></div>
    ${blocked.length ? blocked.map(rowHtml).join("") : `<div class="empty sm">${t("fw.noBlocked")}</div>`}

    <div class="section-title">${t("fw.activeGroup")} <span class="count">${allowed.length}</span></div>
    ${allowed.length ? allowed.map(rowHtml).join("") : `<div class="empty sm">${t("mon.empty")}</div>`}
  `;

  const toggleRow = async (path, nowBlocked) => {
    if (nowBlocked) {
      await call("firewall_unblock", { path, direction: "out" });
      await call("firewall_unblock", { path, direction: "in" });
    } else {
      await call("firewall_block", { path, direction: "out" });
    }
    render("firewall");
  };
  root.querySelectorAll(".fw-row .flame").forEach((b) => {
    b.onclick = () => {
      const row = b.closest(".fw-row");
      toggleRow(row.dataset.path, b.classList.contains("on"));
    };
  });
  root.querySelector("#fwState").onclick = async () => {
    await call("firewall_set", { enabled: fwOn !== "on" });
    render("firewall");
  };
  const search = root.querySelector("#fwSearch");
  let searchTimer = null;
  search.oninput = () => {
    // debounce: one re-render per pause in typing, not per keystroke
    clearTimeout(searchTimer);
    const pos = search.selectionStart;
    searchTimer = setTimeout(() => {
      fwFilter = search.value;
      render("firewall").then(() => {
        const s = document.querySelector("#fwSearch");
        if (s) { s.focus(); s.setSelectionRange(pos, pos); }
      });
    }, 180);
  };
  root.querySelector("#clearRules").onclick = async () => {
    await call("firewall_clear");
    toast(t("toast.applied"));
    render("firewall");
  };
  root.querySelector("#addApp").onclick = async () => {
    if (!dialog) return;
    const file = await dialog.open({
      multiple: false,
      filters: [{ name: "Executable", extensions: ["exe"] }],
    });
    if (!file) return;
    await call("firewall_block", { path: file, direction: "out" });
    toast(t("toast.applied"));
    render("firewall");
  };
};

// Statistics — per-app real-time activity
views.stats = async (root) => {
  root.innerHTML = `
    <div class="gw-subtabs" style="border:none;margin-bottom:8px">
      <div class="fw-title"><span>${t("stats.title")}</span></div>
      <div class="spacer"></div>
      <input class="search" id="stSearch" placeholder="${t("fw.search")}">
      <label class="checkline" style="padding:0"><input type="checkbox" id="stAuto" checked> ${t("mon.auto")}</label>
    </div>
    <p class="hint" style="margin-bottom:12px">${t("stats.desc")}</p>
    <div id="stBody"></div>
  `;
  const body = root.querySelector("#stBody");
  const search = root.querySelector("#stSearch");
  const auto = root.querySelector("#stAuto");
  let filter = "";

  let lastKey = "";
  const draw = async () => {
    if (PAGE_HIDDEN) return;
    let apps = await invoke("app_stats").catch(() => []);
    if (filter) {
      const f = filter.toLowerCase();
      apps = apps.filter((a) => a.process.toLowerCase().includes(f));
    }
    const key = JSON.stringify(apps);
    if (key === lastKey) return; // unchanged — don't touch the DOM
    lastKey = key;
    if (!apps.length) { body.innerHTML = `<div class="empty">${t("mon.empty")}</div>`; return; }
    body.innerHTML = apps.map((a) => `
      <div class="st-row">
        <div class="st-main">
          <span class="st-name">${esc(a.process)} ${a.active ? '<span class="dot-live"></span>' : ""}</span>
          <span class="st-path">${esc(a.path || "—")}</span>
        </div>
        <div class="st-nums">
          <span class="st-num"><b>${a.established}</b><i>${t("sub.established")}</i></span>
          <span class="st-num"><b>${a.total}</b><i>${t("sub.total")}</i></span>
          <span class="st-num"><b>${a.remotes.length}</b><i>${t("stats.hosts")}</i></span>
        </div>
        <button class="btn danger sm" data-block="${esc(a.path)}" ${a.path ? "" : "disabled"}>${t("mon.block")}</button>
      </div>
      ${a.remotes.length ? `<div class="st-remotes">${a.remotes.slice(0, 10).map((r) => `<span class="pill">${esc(r)}</span>`).join("")}</div>` : ""}
    `).join("");
    body.querySelectorAll("[data-block]").forEach((b) => {
      b.onclick = async () => {
        if (!b.dataset.block) return;
        await call("firewall_block", { path: b.dataset.block, direction: "out" });
        toast(t("toast.applied"));
      };
    });
  };
  search.oninput = () => { filter = search.value; draw(); };
  await draw();
  if (monTimer) clearInterval(monTimer);
  monTimer = setInterval(() => { if (auto.checked) draw(); }, 2000);
};

// Packet debugger (WinDivert when present, raw-socket otherwise)
let dbgTimer = null;
views.debugger = async (root) => {
  const [running, engine, conns] = await Promise.all([
    invoke("debugger_running").catch(() => false),
    invoke("debugger_engine").catch(() => "rawsock"),
    invoke("monitor_snapshot").catch(() => []),
  ]);

  // Unique (pid, process) pairs for the filter dropdown.
  const seen = new Map();
  conns.forEach((c) => { if (!seen.has(c.pid)) seen.set(c.pid, c.process); });
  const procOpts = [...seen.entries()]
    .map(([pid, name]) => `<option value="${pid}">${esc(name)} · ${pid}</option>`)
    .join("");

  root.innerHTML = `
    <div class="fw-top">
      <div class="fw-title"><span>${t("dbg.title")}</span>
        <span class="fw-state ${running ? "on" : "off"}">${running ? "REC" : "OFF"}</span>
        <span class="pill">${engine === "windivert" ? "WinDivert" : "raw socket"}</span></div>
      <div class="spacer"></div>
      <select class="search" id="dbgPid"><option value="0">${t("dbg.allProcs")}</option>${procOpts}</select>
      <button class="btn primary sm" id="dbgStart" ${running ? "disabled" : ""}>${t("dbg.start")}</button>
      <button class="btn danger sm" id="dbgStop" ${running ? "" : "disabled"}>${t("dbg.stop")}</button>
      <button class="btn sm" id="dbgClear">${t("action.clear")}</button>
    </div>
    <p class="hint" style="margin-bottom:12px">${t("dbg.hint")}</p>
    <div id="dbgBody"><div class="empty">${t("dbg.empty")}</div></div>
  `;

  const body = root.querySelector("#dbgBody");
  let lastKey = "";
  const draw = async () => {
    if (PAGE_HIDDEN) return;
    const pk = await invoke("debugger_packets").catch(() => []);
    const key = pk.length + ":" + (pk.length ? pk[pk.length - 1].ts + pk[pk.length - 1].info : "");
    if (key === lastKey) return; // nothing new — skip the DOM rebuild
    lastKey = key;
    if (!pk.length) { body.innerHTML = `<div class="empty">${t("dbg.empty")}</div>`; return; }
    body.innerHTML = `<table class="table"><thead><tr>
      <th></th><th>${t("mon.col.process")}</th><th>${t("dbg.col.proto")}</th>
      <th>${t("dbg.col.dst")}</th><th>${t("dbg.col.info")}</th><th>${t("dbg.col.size")}</th>
    </tr></thead><tbody>${pk.slice().reverse().map((p) => `<tr>
      <td>${p.direction === "out" ? "↑" : "↓"}</td>
      <td>${esc(p.process || ("PID " + p.pid))}</td>
      <td><span class="pill ${p.proto === "ERR" ? "err" : p.proto === "SYS" ? "lis" : p.proto === "HTTP" || p.proto === "HTTPS" ? "est" : ""}">${esc(p.proto)}</span></td>
      <td class="mono">${esc(p.direction === "out" ? p.dst : p.src)}</td>
      <td class="mono" title="${esc(p.info)}">${esc(p.info)}</td>
      <td class="mono">${p.size}</td>
    </tr>`).join("")}</tbody></table>`;
  };

  root.querySelector("#dbgStart").onclick = async () => {
    const pid = parseInt(root.querySelector("#dbgPid").value, 10) || 0;
    await call("debugger_start", { pid });
    render("debugger");
  };
  root.querySelector("#dbgStop").onclick = async () => { await call("debugger_stop"); render("debugger"); };
  root.querySelector("#dbgClear").onclick = async () => { await call("debugger_clear"); lastKey = ""; draw(); };

  await draw();
  if (dbgTimer) clearInterval(dbgTimer);
  if (running) dbgTimer = setInterval(draw, 1500);
};

// Settings
const THEMES = [
  ["obsidian", "linear-gradient(135deg,#0f131e 55%,#5b8cff 55%)"],
  ["neon", "linear-gradient(135deg,#070a12 55%,#22d3ee 55%)"],
  ["glacier", "linear-gradient(135deg,#ffffff 55%,#3b6fe0 55%)"],
];
function applyTheme(id) {
  document.documentElement.dataset.theme = id;
  localStorage.setItem("wg_theme", id);
}
function currentTheme() {
  return document.documentElement.dataset.theme || "obsidian";
}

views.settings = async (root) => {
  const s = await invoke("settings_get").catch(() => null);
  if (!s) { root.innerHTML = `<div class="empty">${t("toast.error")}</div>`; return; }

  const toggle = (id, label, desc, checked, risky) => `
    <div class="row">
      <div class="row-main">
        <div class="row-title">${label}</div>
        <div class="row-desc">${desc}</div>
      </div>
      <label class="switch"><input type="checkbox" data-opt="${id}" ${checked ? "checked" : ""}><span class="slider"></span></label>
    </div>`;

  const alertRows = Object.keys(s.alerts).map((id) =>
    toggle("alert:" + id, t("alert." + id + ".title"), t("alert." + id + ".desc"), s.alerts[id])
  ).join("");

  root.innerHTML = `
    <div class="fw-title" style="margin-bottom:14px"><span>${t("settings.title")}</span></div>
    <div class="section-title">${t("settings.general")}</div>
    ${toggle("autostart", t("settings.autostart"), t("settings.autostartDesc"), s.autostart)}
    ${toggle("start_minimized", t("settings.startMin"), t("settings.startMinDesc"), s.start_minimized)}
    ${toggle("minimize_to_tray", t("settings.toTray"), t("settings.toTrayDesc"), s.minimize_to_tray)}
    ${toggle("notifications", t("settings.notify"), t("settings.notifyDesc"), s.notifications)}
    <div class="section-title">${t("settings.alerts")}</div>
    ${alertRows}
    <div class="section-title">${t("settings.theme")}</div>
    <div class="theme-row">
      ${THEMES.map(
        ([id, sw]) => `
        <button class="theme-card ${currentTheme() === id ? "on" : ""}" data-theme="${id}">
          <div class="theme-swatch" style="background:${sw}"></div>
          <b>${t("theme." + id)}</b><i>${t("theme." + id + "D")}</i>
        </button>`
      ).join("")}
    </div>
    <div class="buildline" id="buildline"></div>
  `;

  root.querySelectorAll(".theme-card").forEach((c) => {
    c.onclick = () => {
      applyTheme(c.dataset.theme);
      root.querySelectorAll(".theme-card").forEach((x) => x.classList.toggle("on", x === c));
    };
  });

  invoke("app_info").then(([ver, ts]) => {
    const el = root.querySelector("#buildline");
    if (el)
      el.textContent = `FreekTweak v${ver} · ${t("settings.build")} ${ts ? new Date(ts * 1000).toLocaleString() : "—"}`;
  }).catch(() => {});

  const collect = () => {
    const out = JSON.parse(JSON.stringify(s));
    root.querySelectorAll("input[data-opt]").forEach((el) => {
      const k = el.dataset.opt;
      if (k.startsWith("alert:")) out.alerts[k.slice(6)] = el.checked;
      else out[k] = el.checked;
    });
    return out;
  };
  root.querySelectorAll("input[data-opt]").forEach((el) => {
    el.onchange = async () => {
      const ns = collect();
      Object.assign(s, ns);
      try { await call("settings_set", { settings: ns }); toast(t("toast.applied")); }
      catch { el.checked = !el.checked; }
    };
  });
};

// Monitor — GlassWire-style: processes grouped, each expandable to all of
// its connections (direction, state, resolved hostname, service, marks).
let monTimer = null;
const iconCache = new Map();   // exe path -> data url | null
const iconWanted = new Set();  // paths with a fetch in flight or done
const monExpanded = new Set(); // "pid|name" keys the user opened
let monTouched = false;        // user toggled a group → stop auto-expanding

function iconTag(path, name) {
  const letter = `<span class="proc-letter">${esc((name || "?").charAt(0).toUpperCase())}</span>`;
  if (!path || iconCache.get(path) === null) return letter;
  const url = iconCache.get(path);
  if (url) return `<img class="proc-ico" src="${url}" alt="">`;
  return `<img class="proc-ico" data-icon="${encodeURIComponent(path)}" alt="" style="visibility:hidden">`;
}

async function fillIcons(body) {
  body.querySelectorAll("img[data-icon]").forEach((img) => {
    const path = decodeURIComponent(img.dataset.icon);
    if (iconWanted.has(path)) return;
    iconWanted.add(path);
    invoke("proc_icon", { path })
      .then((url) => {
        iconCache.set(path, url || null);
        if (!url) return;
        body.querySelectorAll(`img[data-icon="${img.dataset.icon}"]`).forEach((i) => {
          i.src = url;
          i.style.visibility = "";
        });
      })
      .catch(() => iconCache.set(path, null));
  });
}

const dirArrow = { out: "↑", in: "↓", listen: "⇄", "": "·" };
const flagTag = { lan: "LAN", loopback: "127.x", dns: "DNS", bcast: "BCAST" };
const stateCls = (s) =>
  s === "ESTABLISHED" ? "est" : s === "LISTENING" || s === "BOUND" ? "lis" : "";

views.monitor = async (root) => {
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">◉</div>
        <div><h3>${t("mon.title")}</h3><div class="hint">${t("mon.desc")}</div></div>
      </div>
      <div class="hero-right">
        <input class="search" id="monQ" placeholder="${t("mon.search")}">
        <label class="checkline"><input type="checkbox" id="auto" checked> ${t("mon.auto")}</label>
      </div>
    </div>
    <div id="monBody"></div>
  `;

  const body = root.querySelector("#monBody");
  const q = root.querySelector("#monQ");
  let lastKey = "";
  let lastData = [];

  const connRow = (c) => {
    const flags = c.flags
      .map((f) => flagTag[f] ? `<span class="tag flag">${flagTag[f]}</span>` : "")
      .join("");
    const hostLine = c.host
      ? `<div class="host" title="${esc(c.host)}">${esc(c.host)}</div>`
      : "";
    const svc = c.service ? `<span class="tag svc">${esc(c.service)}</span>` : "";
    return `<tr>
      <td class="dir" title="${c.direction}">${dirArrow[c.direction] || "·"}</td>
      <td><span class="pill proto">${c.proto}</span></td>
      <td><span class="pill ${stateCls(c.state)}">${c.state}</span></td>
      <td class="mono">${esc(c.local)}</td>
      <td class="mono">${esc(c.remote || "—")}${hostLine}</td>
      <td>${svc}${flags}</td>
    </tr>`;
  };

  const draw = async (force) => {
    if (PAGE_HIDDEN && !force) return;
    const groups = await invoke("conn_detail").catch(() => []);
    const key = JSON.stringify(groups) + "|" + [...monExpanded].join(",");
    if (key === lastKey && !force) return;
    lastKey = key;
    lastData = groups;

    const needle = (q.value || "").trim().toLowerCase();
    const show = needle
      ? groups.filter(
          (g) =>
            g.name.toLowerCase().includes(needle) ||
            g.path.toLowerCase().includes(needle) ||
            g.conns.some(
              (c) =>
                c.remote.toLowerCase().includes(needle) ||
                c.host.toLowerCase().includes(needle) ||
                c.local.toLowerCase().includes(needle)
            )
        )
      : groups;

    if (!show.length) {
      body.innerHTML = `<div class="empty">${t("mon.empty")}</div>`;
      return;
    }

    body.innerHTML = show
      .map((g) => {
        const gkey = `${g.pid}|${g.name}`;
        const open = monExpanded.has(gkey) || (!monTouched && g.established > 0);
        const marks =
          (g.block_out ? `<span class="tag block">${t("mon.blocked")}</span>` : "") +
          (g.listening ? `<span class="tag lis">⇄ ${g.listening}</span>` : "") +
          (g.established ? `<span class="tag est">↑↓ ${g.established}</span>` : "") +
          `<span class="tag">${g.conns.length}</span>`;
        const sys = g.pid <= 4 ? `<span class="tag">SYS</span>` : "";
        return `<div class="proc" data-g="${esc(gkey)}">
          <div class="proc-head" data-tgl="${esc(gkey)}">
            ${iconTag(g.path, g.name)}
            <div class="proc-id">
              <div class="proc-name">${esc(g.name)}${sys}</div>
              <div class="proc-path">${esc(g.path || ("PID " + g.pid))}</div>
            </div>
            <div class="proc-marks">${marks}</div>
            ${
              g.path
                ? `<button class="btn danger sm" data-block="${esc(g.path)}" ${g.block_out ? "disabled" : ""}>${t("mon.block")}</button>`
                : ""
            }
            <span class="proc-arrow">${open ? "▾" : "▸"}</span>
          </div>
          ${
            open
              ? `<table class="table conn-table"><tbody>${g.conns.map(connRow).join("")}</tbody></table>`
              : ""
          }
        </div>`;
      })
      .join("");

    body.querySelectorAll("[data-tgl]").forEach((h) => {
      h.onclick = (e) => {
        if (e.target.closest("[data-block]")) return;
        monTouched = true;
        const k = h.dataset.tgl;
        if (monExpanded.has(k)) monExpanded.delete(k);
        else monExpanded.add(k);
        draw(true);
      };
    });
    body.querySelectorAll("[data-block]").forEach((b) => {
      b.onclick = async () => {
        await call("firewall_block", { path: b.dataset.block, direction: "out" });
        toast(t("toast.applied"));
        lastKey = "";
        draw();
      };
    });
    fillIcons(body);
  };

  let deb;
  q.oninput = () => {
    clearTimeout(deb);
    deb = setTimeout(() => draw(true), 150);
  };

  await draw(true);
  if (monTimer) clearInterval(monTimer);
  const auto = root.querySelector("#auto");
  monTimer = setInterval(() => {
    if (auto.checked) draw();
  }, 3000);
};

// Events — persistent journal of connections, blocks and system changes.
let evTimer = null;
let evFilter = "all";
views.events = async (root) => {
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">⧉</div>
        <div><h3>${t("ev.title")}</h3><div class="hint">${t("ev.desc")}</div></div>
      </div>
      <div class="hero-right">
        <input class="search" id="evQ" placeholder="${t("ev.search")}">
        <button class="btn sm" id="evClear">${t("ev.clear")}</button>
      </div>
    </div>
    <div class="fchips" id="evChips">
      ${["all", "conn", "block", "system"]
        .map((f) => `<button class="fchip ${evFilter === f ? "on" : ""}" data-f="${f}">${t("ev.f." + f)}</button>`)
        .join("")}
    </div>
    <div id="evBody"></div>
  `;

  const body = root.querySelector("#evBody");
  const q = root.querySelector("#evQ");
  let lastKey = "";

  const kindOf = (k) =>
    k === "block" || k === "unblock"
      ? "block"
      : k === "conn" || k === "app" || k.startsWith("new_")
        ? "conn"
        : "system";
  const kindLabel = (k) => ({ new_app: "app", new_connection: "conn" })[k] || k;
  const fmtTs = (ts) => {
    const d = new Date(ts * 1000);
    const today = new Date().toDateString() === d.toDateString();
    const hm = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    return today ? hm : d.toLocaleDateString() + " " + hm;
  };

  const draw = async (force) => {
    if (PAGE_HIDDEN && !force) return;
    const evs = await invoke("events_list", { limit: 400 }).catch(() => []);
    const needle = (q.value || "").trim().toLowerCase();
    const rows = evs.filter(
      (e) =>
        (evFilter === "all" || kindOf(e.kind) === evFilter) &&
        (!needle ||
          e.process.toLowerCase().includes(needle) ||
          e.remote.toLowerCase().includes(needle) ||
          e.host.toLowerCase().includes(needle) ||
          e.path.toLowerCase().includes(needle))
    );
    const key = JSON.stringify(rows.map((e) => [e.ts, e.kind, e.remote, e.host]));
    if (key === lastKey && !force) return;
    lastKey = key;

    if (!rows.length) {
      body.innerHTML = `<div class="empty">${t("ev.empty")}</div>`;
      return;
    }
    body.innerHTML = `<table class="table"><tbody>${rows
      .map(
        (e) => `<tr>
        <td class="mono ev-ts">${fmtTs(e.ts)}</td>
        <td><span class="pill k-${kindOf(e.kind)}">${esc(kindLabel(e.kind))}</span></td>
        <td class="ev-proc"><div class="ev-pwrap">${iconTag(e.path, e.process)}<div>
          <div class="ev-pname" title="${esc(e.path)}">${esc(e.process || "—")}</div>
          ${e.pid ? `<div class="ev-ppid">PID ${e.pid}</div>` : ""}
        </div></div></td>
        <td class="mono">${esc(e.remote || "—")}${e.host ? `<div class="host" title="${esc(e.host)}">${esc(e.host)}</div>` : ""}</td>
        <td class="hint">${esc(e.detail || "")}</td>
      </tr>`
      )
      .join("")}</tbody></table>`;
    fillIcons(body);
  };

  root.querySelectorAll("#evChips .fchip").forEach((c) => {
    c.onclick = () => {
      evFilter = c.dataset.f;
      root.querySelectorAll("#evChips .fchip").forEach((x) => x.classList.toggle("on", x === c));
      draw(true);
    };
  });
  let deb;
  q.oninput = () => {
    clearTimeout(deb);
    deb = setTimeout(() => draw(true), 150);
  };
  root.querySelector("#evClear").onclick = async () => {
    await call("events_clear");
    lastKey = "";
    draw(true);
  };

  await draw(true);
  if (evTimer) clearInterval(evTimer);
  evTimer = setInterval(() => draw(), 4000);
};

// Privacy
views.privacy = async (root) => {
  const tweaks = await invoke("privacy_list").catch(() => []);
  const cats = {};
  tweaks.forEach((tw) => {
    (cats[tw.category] = cats[tw.category] || []).push(tw);
  });

  const order = ["telemetry", "ads", "search", "input", "sync"];
  let html = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">◈</div>
        <div><h3>${t("priv.title")}</h3><div class="hint">${t("priv.desc")}</div></div>
      </div>
      <button class="btn primary" id="recommended">${t("action.applyRecommended")}</button>
    </div>`;

  order.forEach((cat) => {
    if (!cats[cat]) return;
    html += `<div class="section-title">${t("cat." + cat)}</div>`;
    cats[cat].forEach((tw) => {
      const checked = tw.state === "on" ? "checked" : "";
      html += `
        <div class="row">
          <div class="row-main">
            <div class="row-title">${t(tw.title_key)}
              ${tw.risky ? `<span class="tag risky">${t("tag.risky")}</span>` : ""}
            </div>
            <div class="row-desc">${t(tw.desc_key)}</div>
          </div>
          <label class="switch">
            <input type="checkbox" data-id="${tw.id}" ${checked}>
            <span class="slider"></span>
          </label>
        </div>`;
    });
  });
  root.innerHTML = html;

  root.querySelectorAll("input[data-id]").forEach((el) => {
    el.onchange = async () => {
      try {
        await call("privacy_set", { id: el.dataset.id, on: el.checked });
        toast(el.checked ? t("toast.applied") : t("toast.reverted"));
      } catch {
        el.checked = !el.checked; // revert UI on failure
      }
    };
  });
  root.querySelector("#recommended").onclick = async () => {
    await call("privacy_recommended");
    toast(t("toast.applied"));
    views.privacy(root);
  };
};

// Updates
views.updates = async (root) => {
  const status = await invoke("updates_status").catch(() => "unknown");
  const blocked = status === "on";
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">↻</div>
        <div><h3>${t("upd.title")}</h3><div class="hint">${t("upd.desc")}</div></div>
      </div>
      <label class="switch">
        <input type="checkbox" id="updToggle" ${blocked ? "checked" : ""}>
        <span class="slider"></span>
      </label>
    </div>
    <div class="card">
      <div class="stat">
        <span class="val ${blocked ? "ok" : "warn"}">${
          blocked ? t("upd.blockedMsg") : t("upd.activeMsg")
        }</span>
        <span class="lbl">${t("upd.status")}</span>
      </div>
      <p class="hint" style="margin-top:14px;color:var(--warn)">⚠ ${t("upd.warn")}</p>
    </div>
  `;
  root.querySelector("#updToggle").onchange = async (e) => {
    const el = e.target;
    if (el.checked) {
      if (!confirm(t("confirm.updates"))) {
        el.checked = false;
        return;
      }
      await call("updates_block").catch(() => (el.checked = false));
    } else {
      await call("updates_unblock").catch(() => (el.checked = true));
    }
    toast(t("toast.applied"));
    views.updates(root);
  };
};

// Hosts
views.hosts = async (root) => {
  const status = await invoke("hosts_status").catch(() => "unknown");
  const applied = status === "on";
  const sel = { telemetry: true, ads: true, trackers: true };

  const render2 = async () => {
    const count = await invoke("hosts_count", sel).catch(() => 0);
    root.querySelector("#hcount").textContent = count;
  };

  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">▨</div>
        <div><h3>${t("hosts.title")}</h3><div class="hint">${t("hosts.desc")}</div></div>
      </div>
      <span class="pill ${applied ? "est" : ""}">${
        applied ? t("hosts.applied") : t("hosts.notApplied")
      }</span>
    </div>
    <div class="card">
      <label class="checkline"><input type="checkbox" id="c-tel" checked> ${t("hosts.telemetry")}</label>
      <label class="checkline"><input type="checkbox" id="c-ads" checked> ${t("hosts.ads")}</label>
      <label class="checkline"><input type="checkbox" id="c-tr" checked> ${t("hosts.trackers")}</label>
      <p class="hint" style="margin-top:12px">${t("hosts.count")} <b id="hcount">—</b></p>
      <div class="toolbar" style="margin:16px 0 0">
        <button class="btn primary" id="applyHosts">${t("action.apply")}</button>
        <button class="btn danger" id="restoreHosts">${t("action.revert")}</button>
      </div>
    </div>
  `;

  const map = { "c-tel": "telemetry", "c-ads": "ads", "c-tr": "trackers" };
  Object.keys(map).forEach((id) => {
    root.querySelector("#" + id).onchange = (e) => {
      sel[map[id]] = e.target.checked;
      render2();
    };
  });
  root.querySelector("#applyHosts").onclick = async () => {
    await call("hosts_apply", sel);
    toast(t("toast.applied"));
    views.hosts(root);
  };
  root.querySelector("#restoreHosts").onclick = async () => {
    await call("hosts_restore");
    toast(t("toast.reverted"));
    views.hosts(root);
  };
  render2();
};

// Defender — reversible disable (policies + services + tasks)
views.defender = async (root) => {
  const status = await invoke("defender_status").catch(() => "unknown");
  const off = status === "on"; // "on" = hardening applied = Defender disabled
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">⛨</div>
        <div><h3>${t("def.title")}</h3><div class="hint">${t("def.desc")}</div></div>
      </div>
      <label class="switch">
        <input type="checkbox" id="defToggle" ${off ? "checked" : ""}>
        <span class="slider"></span>
      </label>
    </div>
    <div class="card">
      <div class="stat">
        <span class="val ${off ? "warn" : status === "unknown" ? "warn" : "ok"}">${
          off ? t("def.disabledMsg") : status === "unknown" ? t("def.partialMsg") : t("def.enabledMsg")
        }</span>
        <span class="lbl">${t("def.status")}</span>
      </div>
      <p class="hint warn-line">⚠ ${t("def.warn")}</p>
      <p class="hint">${t("def.tamper")}</p>
      <p class="hint">${t("def.reboot")}</p>
      <div class="section-title">${t("def.changes")}</div>
      <ul class="def-list">
        <li>${t("def.c1")}</li>
        <li>${t("def.c2")}</li>
        <li>${t("def.c3")}</li>
        <li>${t("def.c4")}</li>
      </ul>
    </div>
  `;
  root.querySelector("#defToggle").onchange = async (e) => {
    const el = e.target;
    if (el.checked) {
      if (!confirm(t("confirm.defender"))) {
        el.checked = false;
        return;
      }
      await call("defender_set", { disabled: true }).catch(() => (el.checked = false));
    } else {
      await call("defender_set", { disabled: false }).catch(() => (el.checked = true));
    }
    toast(t("toast.applied"));
    views.defender(root);
  };
};

// Bypass — DPI circumvention via zapret (winws) or ByeDPI (local proxy)
const BYEDPI_DEFAULT_ARGS = "--disorder 1 --auto=none";
views.bypass = async (root) => {
  const s = await invoke("bypass_status").catch(() => null);
  if (!s) { root.innerHTML = `<div class="empty">${t("toast.error")}</div>`; return; }
  const installed = s.zapret || s.byedpi;
  const running = s.engine !== "none";

  const enginePill = running
    ? `<span class="pill run">${t("bp.running")} ${s.engine}${s.detail ? " · " + esc(s.detail) : ""}</span>`
    : `<span class="pill">${t("bp.stopped")}</span>`;

  if (!installed) {
    root.innerHTML = `
      <div class="hero"><div class="hero-left">
        <div class="hero-ico">⤢</div>
        <div><h3>${t("bp.title")}</h3><div class="hint">${t("bp.desc")}</div></div>
      </div></div>
      <div class="card">
        <h3>${t("bp.needTools")}</h3>
        <p class="hint" style="margin:8px 0 12px;line-height:1.6">${t("bp.installHint")}</p>
        <div class="toolbar" style="margin:0">
          <button class="btn primary" id="bpInstall">${t("bp.download")}</button>
          <button class="btn" id="bpOpen">${t("bp.openDir")}</button>
        </div>
        <p class="hint" id="bpLog" style="margin-top:10px;white-space:pre-wrap"></p>
      </div>`;
    root.querySelector("#bpInstall").onclick = async (e) => {
      const b = e.target;
      b.disabled = true;
      b.textContent = t("bp.downloading");
      try {
        const log = await call("bypass_install");
        root.querySelector("#bpLog").textContent = log || "";
        toast(t("bp.installed"));
        views.bypass(root);
      } catch (err) {
        root.querySelector("#bpLog").textContent = String(err);
        b.disabled = false;
        b.textContent = t("bp.download");
      }
    };
    root.querySelector("#bpOpen").onclick = () => invoke("bypass_open_dir");
    return;
  }

  const zapretCard = s.zapret ? `
    <div class="card">
      <h3>zapret · winws</h3>
      <p class="hint" style="margin:4px 0 10px">${t("bp.zapretHint")}</p>
      <div class="toolbar" style="margin-bottom:0">
        <select class="search" id="bpBat" ${running ? "disabled" : ""}>
          ${s.strategies.map((b) => `<option ${s.detail === b ? "selected" : ""}>${esc(b)}</option>`).join("")}
        </select>
        <button class="btn primary sm" id="bpZStart" ${running || !s.strategies.length ? "disabled" : ""}>${t("dbg.start")}</button>
        <button class="btn danger sm" id="bpZStop" ${running ? "" : "disabled"}>${t("dbg.stop")}</button>
      </div>
      ${!s.windivert ? `<p class="hint warn-line">⚠ ${t("bp.noWindivert")}</p>` : ""}
    </div>` : "";

  const dpiArgs = localStorage.getItem("wg.byedpi.args") || BYEDPI_DEFAULT_ARGS;
  const byedpiCard = s.byedpi ? `
    <div class="card">
      <h3>ByeDPI · ciadpi</h3>
      <p class="hint" style="margin:4px 0 10px">${t("bp.byedpiHint")}</p>
      <input class="search wide" id="bpArgs" value="${esc(dpiArgs)}" ${running ? "disabled" : ""}>
      <div class="toolbar" style="margin-top:10px;margin-bottom:0">
        <button class="btn primary sm" id="bpBStart" ${running ? "disabled" : ""}>${t("dbg.start")}</button>
        <button class="btn danger sm" id="bpBStop" ${running ? "" : "disabled"}>${t("dbg.stop")}</button>
        <label class="checkline" style="padding:0"><input type="checkbox" id="bpProxy" ${s.proxy ? "checked" : ""}> ${t("bp.sysproxy")}</label>
      </div>
    </div>` : "";

  root.innerHTML = `
    <div class="hero"><div class="hero-left">
      <div class="hero-ico">⤢</div>
      <div><h3>${t("bp.title")}</h3><div class="hint">${t("bp.desc")}</div></div>
    </div>${enginePill}</div>
    ${zapretCard}
    ${byedpiCard}
    <div class="card">
      <div class="toolbar" style="margin:0">
        <button class="btn sm" id="bpOpen">${t("bp.openDir")}</button>
        <button class="btn sm" id="bpRe">${t("action.refresh")}</button>
        <button class="btn sm" id="bpUpdate">${t("bp.reinstall")}</button>
      </div>
      <p class="hint" style="margin-top:8px">${esc(s.tools_dir)}</p>
    </div>`;

  if (s.zapret) {
    root.querySelector("#bpZStart").onclick = async () => {
      const bat = root.querySelector("#bpBat").value;
      if (!bat) return;
      try {
        await call("bypass_start_zapret", { bat });
        toast(t("toast.applied"));
      } catch {}
      views.bypass(root);
    };
    root.querySelector("#bpZStop").onclick = async () => {
      await call("bypass_stop");
      toast(t("toast.applied"));
      views.bypass(root);
    };
  }
  if (s.byedpi) {
    root.querySelector("#bpBStart").onclick = async () => {
      const args = root.querySelector("#bpArgs").value.trim();
      localStorage.setItem("wg.byedpi.args", args);
      try {
        await call("bypass_start_byedpi", { args });
        toast(t("toast.applied"));
      } catch {}
      views.bypass(root);
    };
    root.querySelector("#bpBStop").onclick = async () => {
      await call("bypass_stop");
      toast(t("toast.applied"));
      views.bypass(root);
    };
    root.querySelector("#bpProxy").onchange = async (e) => {
      await call("bypass_set_proxy", { on: e.target.checked, addr: "127.0.0.1:1080" }).catch(() => {
        e.target.checked = !e.target.checked;
      });
    };
  }
  root.querySelector("#bpOpen").onclick = () => invoke("bypass_open_dir");
  root.querySelector("#bpRe").onclick = () => views.bypass(root);
  root.querySelector("#bpUpdate").onclick = async (e) => {
    e.target.disabled = true;
    try { await call("bypass_install"); toast(t("bp.installed")); } catch {}
    views.bypass(root);
  };
};

// Protect = grouped tweaks (privacy / updates / hosts / defender / bypass)
let curProtect = "privacy";
views.protect = async (root) => {
  const items = [
    { id: "privacy", label: t("nav.privacy") },
    { id: "updates", label: t("nav.updates") },
    { id: "hosts", label: t("nav.hosts") },
    { id: "defender", label: t("nav.defender") },
    { id: "bypass", label: t("nav.bypass") },
  ];
  root.innerHTML = `
    <div class="gw-subtabs">
      ${items.map((i) => `<button class="sub ${i.id === curProtect ? "active" : ""}" data-p="${i.id}">${i.label}</button>`).join("")}
    </div>
    <div id="pBody"></div>
  `;
  const body = root.querySelector("#pBody");
  const draw = () => views[curProtect](body);
  root.querySelectorAll("[data-p]").forEach((b) => {
    b.onclick = () => {
      curProtect = b.dataset.p;
      root.querySelectorAll("[data-p]").forEach((x) => x.classList.toggle("active", x === b));
      draw();
    };
  });
  await draw();
};

// ---------- navigation ----------
let current = "dashboard";
async function render(view) {
  current = view;
  document.querySelectorAll(".view").forEach((v) => v.classList.add("hidden"));
  document.querySelectorAll(".tab").forEach((n) =>
    n.classList.toggle("active", n.dataset.view === view)
  );
  if (view !== "dashboard" && monTimer) {
    clearInterval(monTimer);
    monTimer = null;
  }
  if (view !== "debugger" && dbgTimer) {
    clearInterval(dbgTimer);
    dbgTimer = null;
  }
  if (view !== "events" && evTimer) {
    clearInterval(evTimer);
    evTimer = null;
  }
  if (view !== "dashboard") stopGraph();
  const root = document.getElementById("view-" + view);
  root.classList.remove("hidden");
  try {
    await views[view](root);
  } catch (e) {
    root.innerHTML = `<div class="empty">${esc(String(e))}</div>`;
  }
}

// ---------- boot ----------
async function boot() {
  await loadLang(LANG);

  document.querySelectorAll(".tab").forEach((n) => {
    n.onclick = () => render(n.dataset.view);
  });
  document.querySelectorAll(".lang-btn").forEach((b) => {
    b.onclick = async () => {
      await loadLang(b.dataset.lang);
      render(current);
    };
  });
  document.getElementById("btnRestore").onclick = async () => {
    toast(t("toast.rpStarting"));
    try {
      await invoke("create_restore_point", { description: "FreekTweak" });
      toast(t("toast.restoreOk"));
    } catch {
      toast(t("toast.restoreFail"), "err");
    }
  };
  document.getElementById("btnSettings").onclick = () => render("settings");

  render("dashboard");
  startNotifier();
}

// ---------- new-connection notifications ----------
const notif = TAURI.notification;
let notifSettings = null;
async function osNotify(title, body) {
  if (!notif) return;
  try {
    let granted = await notif.isPermissionGranted();
    if (!granted) granted = (await notif.requestPermission()) === "granted";
    if (granted) notif.sendNotification({ title, body });
  } catch {}
}
async function startNotifier() {
  const refreshSettings = async () => {
    try { notifSettings = await invoke("settings_get"); } catch {}
  };
  await refreshSettings();
  let tick = 0;
  setInterval(async () => {
    tick++;
    if (tick % 8 === 0) await refreshSettings();
    let events = [];
    try { events = await invoke("net_events"); } catch { return; }
    if (!events.length || !notifSettings || !notifSettings.notifications) return;
    for (const e of events) {
      const allowed = notifSettings.alerts && notifSettings.alerts[e.kind];
      if (!allowed) continue;
      const title = e.kind === "new_app" ? t("notify.newApp") : t("notify.newConn");
      const body = `${e.process} → ${e.remote}`;
      toast(`${title}: ${body}`);
      osNotify(title, body);
    }
  }, 4000);
}

boot();
