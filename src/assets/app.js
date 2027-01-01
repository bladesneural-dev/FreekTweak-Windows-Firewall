// FreekTweak frontend. Talks to the Rust core through Tauri's invoke bridge.
import { ico, flagSvg, countryName } from "./icons.js";
import { initWeb, openWeb } from "./web.js";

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
function toast(msg, kind = "ok", onclick) {
  const el = document.getElementById("toast");
  el.innerHTML = onclick
    ? `<span class="toast-msg">${esc(msg)}</span><span class="toast-act">${ico("web")}</span>`
    : `<span class="toast-msg">${esc(msg)}</span>`;
  el.className = `toast ${kind}`;
  el.onclick = onclick ? () => { el.classList.add("hidden"); onclick(); } : null;
  el.classList.toggle("clickable", !!onclick);
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.add("hidden"), onclick ? 5200 : 2800);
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

async function confirmAction(message) {
  try {
    if (dialog && typeof dialog.confirm === "function") {
      return await dialog.confirm(message, { title: "FreekTweak", kind: "warning" });
    }
    if (dialog && typeof dialog.ask === "function") {
      return await dialog.ask(message, { title: "FreekTweak", kind: "warning" });
    }
  } catch {}
  return false;
}

// ---------- right-click context menu ----------
let ctxMenuEl = null;
function closeCtxMenu() {
  if (ctxMenuEl) {
    ctxMenuEl.remove();
    ctxMenuEl = null;
  }
}
function showCtxMenu(x, y, items) {
  closeCtxMenu();
  const el = document.createElement("div");
  el.className = "ctxmenu";
  el.innerHTML = items
    .map((it, i) =>
      it.sep
        ? `<div class="ctx-sep"></div>`
        : `<button class="ctx-item ${it.danger ? "danger" : ""}" data-ci="${i}">${it.icon ? ico(it.icon) : ""}<span>${esc(it.label)}</span></button>`
    )
    .join("");
  document.body.appendChild(el);
  const r = el.getBoundingClientRect();
  el.style.left = Math.max(4, Math.min(x, window.innerWidth - r.width - 8)) + "px";
  el.style.top = Math.max(4, Math.min(y, window.innerHeight - r.height - 8)) + "px";
  el.querySelectorAll("[data-ci]").forEach((b) => {
    b.onclick = (ev) => {
      ev.stopPropagation();
      const it = items[+b.dataset.ci];
      closeCtxMenu();
      if (it && it.action) it.action();
    };
  });
  ctxMenuEl = el;
}
window.addEventListener("click", (e) => {
  if (ctxMenuEl && !ctxMenuEl.contains(e.target)) closeCtxMenu();
}, true);
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") closeCtxMenu();
});
window.addEventListener("blur", closeCtxMenu);
window.addEventListener("resize", closeCtxMenu);

// Build the standard per-application menu (web / mute / copy path).
// target: { path, proc, pid }; opts: { focusIp, onchange, extraCopy }
function appCtxItems(target, opts = {}) {
  const items = [];
  const name = target.proc || target.path || "";
  items.push({
    icon: "web",
    label: t("mon.web"),
    action: () =>
      openWeb({ pid: target.pid || 0, name: target.proc, path: target.path, focusIp: opts.focusIp || "" }),
  });
  if (muteTargetFor(target.path, target.proc)) {
    const muted = isMutedApp(target.path, target.proc);
    items.push({
      icon: muted ? "bell" : "bellOff",
      label: muted ? t("ctx.unmute") : t("ctx.mute"),
      action: async () => {
        const st = await toggleMuteApp(target.path, target.proc);
        if (st === null) return;
        toast(t(st ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", name));
        renderMutedAppsList();
        if (opts.onchange) opts.onchange();
      },
    });
  }
  if (opts.copyText) {
    items.push({
      icon: "copy",
      label: opts.copyLabel || t("ctx.copyAddr"),
      action: () => {
        navigator.clipboard?.writeText(opts.copyText).then(
          () => toast(t("toast.copied")),
          () => {}
        );
      },
    });
  }
  if (target.path) {
    items.push({
      icon: "copy",
      label: t("ctx.copyPath"),
      action: () => {
        navigator.clipboard?.writeText(target.path).then(
          () => toast(t("toast.copied")),
          () => {}
        );
      },
    });
  }
  return items;
}
function esc(s) {
  return String(s ?? "").replace(/[&<>"]/g, (c) =>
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

// ---------- Executable icons (race-free cache & monogram fallback) ----------
const iconCache = new Map();    // exe path -> data url | null
const iconInflight = new Map(); // exe path -> Promise<string | null>

function hueOf(name) {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) % 360;
  return h;
}

function getIconUrl(path) {
  const v = path ? iconCache.get(path) : null;
  return typeof v === "string" ? v : null;
}

function iconTag(path, name) {
  const letter = esc(((name || "?").trim().charAt(0) || "?").toUpperCase());
  const hue = hueOf(name || path || "?");
  if (!path || iconCache.get(path) === null) {
    return `<span class="proc-letter" style="--av-h:${hue}">${letter}</span>`;
  }
  const url = iconCache.get(path);
  if (url) return `<img class="proc-ico" src="${url}" alt="">`;
  return `<span class="proc-letter proc-slot" data-icon="${encodeURIComponent(path)}" style="--av-h:${hue}">${letter}</span>`;
}

function fetchIcon(path) {
  if (!path) return Promise.resolve(null);
  if (iconCache.has(path)) return Promise.resolve(iconCache.get(path));
  if (iconInflight.has(path)) return iconInflight.get(path);
  const p = invoke("proc_icon", { path })
    .then((url) => {
      const val = url || null;
      iconCache.set(path, val);
      iconInflight.delete(path);
      const enc = encodeURIComponent(path);
      document.querySelectorAll(`[data-icon="${enc}"]`).forEach((slot) => {
        if (val) {
          const img = document.createElement("img");
          img.className = "proc-ico";
          img.src = val;
          img.alt = "";
          slot.replaceWith(img);
        } else {
          slot.removeAttribute("data-icon");
          slot.classList.remove("proc-slot");
        }
      });
      return val;
    })
    .catch(() => {
      iconCache.set(path, null);
      iconInflight.delete(path);
      return null;
    });
  iconInflight.set(path, p);
  return p;
}

function fillIcons(root = document) {
  const paths = new Set();
  root.querySelectorAll("[data-icon]").forEach((el) => {
    const path = decodeURIComponent(el.dataset.icon);
    if (iconCache.has(path)) {
      const val = iconCache.get(path);
      if (val) {
        const img = document.createElement("img");
        img.className = "proc-ico";
        img.src = val;
        img.alt = "";
        el.replaceWith(img);
      } else {
        el.removeAttribute("data-icon");
      }
    } else {
      paths.add(path);
    }
  });
  paths.forEach((p) => fetchIcon(p));
}

// ---------- GeoIP country cache (offline DB + optional online ip-api) --------
const ccCache = new Map(); // ip -> "US" | "DE" | "LAN" | ""

function seedCc(ip, cc) {
  if (ip && cc) ccCache.set(ip.split(":")[0], cc);
}

async function ensureFlags(ips) {
  const clean = [...new Set(ips.map((i) => (i || "").split(":")[0].trim()))].filter(
    (i) => i && !i.startsWith("127.") && !i.startsWith("0.0.0") && i !== "::1"
  );
  const missing = clean.filter((i) => !ccCache.has(i));
  if (!missing.length) return;
  const got = await invoke("ip_flags", { ips: missing.slice(0, 120) }).catch(() => ({}));
  missing.slice(0, 120).forEach((i) => ccCache.set(i, got[i] || ""));
}

function ccOf(ep) {
  const ip = (ep || "").split(":")[0].trim();
  return ccCache.get(ip) || "";
}

function flagBadge(ep, showCode = false, explicitCc = "") {
  const cc = explicitCc || ccOf(ep);
  return cc ? flagSvg(cc, LANG, showCode) : "";
}

function openEventWeb(e) {
  if (!e || (!e.process && !e.path)) return render("events");
  openWeb({
    pid: e.pid || 0,
    name: e.process,
    path: e.path,
    focusIp: e.remote ? e.remote.split(":")[0] : "",
  });
}

// ---------- Live traffic graph (GlassWire-style, theme-aware) ----------------
function graphPalette() {
  const st = getComputedStyle(document.documentElement);
  const accent = st.getPropertyValue("--accent").trim() || "#5b8cff";
  const up = st.getPropertyValue("--up").trim() || "#e65fa8";
  const light = document.documentElement.dataset.theme === "glacier";
  return {
    dl: { line: accent, top: light ? "rgba(59,111,224,0.28)" : "rgba(91,140,255,0.40)", bot: "rgba(91,140,255,0.02)" },
    ul: { line: up, top: light ? "rgba(214,51,132,0.24)" : "rgba(230,95,168,0.34)", bot: "rgba(230,95,168,0.02)" },
    grid: light ? "rgba(20,40,80,0.08)" : "rgba(255,255,255,0.05)",
    label: light ? "rgba(74,88,120,0.75)" : "rgba(180,192,215,0.58)",
    selFill: light ? "rgba(59,111,224,0.14)" : "rgba(91,140,255,0.14)",
    selStroke: light ? "rgba(59,111,224,0.55)" : "rgba(160,185,235,0.6)",
  };
}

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
    this.maxHist = 3600;
    this.samples = [];
    this.windowSec = 300;
    this.offsetSec = 0;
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
    this.offsetSec = 0;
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
      if (!PAGE_HIDDEN) this._draw();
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
    ctx.lineWidth = 1.9;
    ctx.strokeStyle = col;
    ctx.stroke();
  }
  _draw() {
    const pal = graphPalette();
    this._drawMain(pal);
    this._drawNav(pal);
  }
  _drawMain(pal) {
    const ctx = this.mctx, w = this.mw, h = this.mh;
    ctx.clearRect(0, 0, w, h);
    const [t0, t1] = this._window();
    const span = t1 - t0;
    const inWin = this.samples.filter((s) => s.t >= t0 - 2000 && s.t <= t1 + 2000);
    let max = 1024;
    inWin.forEach((s) => { max = Math.max(max, s.d, s.u); });
    max *= 1.15;
    ctx.strokeStyle = pal.grid;
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i++) {
      const gy = (h / 4) * i;
      ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(w, gy); ctx.stroke();
    }
    ctx.fillStyle = pal.label;
    ctx.font = "11px 'Segoe UI', sans-serif";
    ctx.textAlign = "center";
    const ticks = w < 640 ? 4 : 5;
    for (let i = 1; i < ticks; i++) {
      const gx = (w / ticks) * i;
      ctx.strokeStyle = pal.grid;
      ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, h - 18); ctx.stroke();
      const tt = t0 + (span * i) / ticks;
      ctx.fillText(span <= 10 * 60 * 1000 ? hhmmss(tt) : hhmm(tt), gx, h - 4);
    }
    const toPts = (key) =>
      inWin.map((s) => ({ x: ((s.t - t0) / span) * w, v: s[key] }));
    this._spline(ctx, toPts("u"), w, h - 18, max, pal.ul.line, pal.ul);
    this._spline(ctx, toPts("d"), w, h - 18, max, pal.dl.line, pal.dl);
    if (this.onScale) this.onScale(max / 1.15);
  }
  _drawNav(pal) {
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
    this._spline(ctx, toPts("u"), w, h, max, pal.ul.line, pal.ul);
    this._spline(ctx, toPts("d"), w, h, max, pal.dl.line, pal.dl);
    const [wt0, wt1] = this._window();
    const sx = Math.max(0, ((wt0 - t0) / span) * w);
    const ex = Math.min(w, ((wt1 - t0) / span) * w);
    ctx.fillStyle = pal.selFill;
    ctx.fillRect(sx, 0, Math.max(2, ex - sx), h);
    ctx.strokeStyle = pal.selStroke;
    ctx.lineWidth = 1;
    ctx.strokeRect(sx + 0.5, 0.5, Math.max(2, ex - sx) - 1, h - 1);
    ctx.fillStyle = pal.dl.line;
    [sx, ex].forEach((x) => {
      ctx.beginPath();
      ctx.arc(x, h / 2, 4.5, 0, Math.PI * 2);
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

function searchBox(id, placeholder, value = "") {
  return `<div class="search-box">
    <span class="search-ico">${ico("search")}</span>
    <input class="search" id="${id}" placeholder="${esc(placeholder)}" value="${esc(value)}">
  </div>`;
}

// ---------- views ----------
const views = {};

// Dashboard = GlassWire-style graph + subtabs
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
  const subDefs = [
    ["all", "activity", t("sub.all")],
    ["apps", "apps", t("sub.apps")],
    ["conns", "monitor", t("nav.monitor")],
    ["devices", "devices", t("sub.devices")],
    ["traffic", "chart", t("sub.traffic")],
  ];
  const rangeBtns = RANGES.map(
    (r) =>
      `<button class="range-btn ${r.key === curRange ? "active" : ""}" data-range="${r.key}">${t("range." + r.key)}</button>`
  ).join("");

  root.innerHTML = `
    <div class="gw">
      <div class="gw-subtabs">
        <div class="subtab-strip">
          ${subDefs.map(([id, ic, lbl]) => `<button class="sub ${curSub === id ? "active" : ""}" data-sub="${id}">${ico(ic)}<span>${lbl}</span></button>`).join("")}
        </div>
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
    const [c, conns, apps] = await Promise.all([
      invoke("net_counters").catch(() => ({ rx: 0, tx: 0 })),
      invoke("monitor_snapshot").catch(() => []),
      invoke("app_stats").catch(() => []),
    ]);
    const est = conns.filter((x) => x.state === "ESTABLISHED").length;
    const topApps = apps.filter((a) => a.established > 0).slice(0, 8);
    await ensureFlags(topApps.flatMap((a) => a.remotes.slice(0, 6)));

    const topRows = topApps
      .map((a, idx) => {
        const ccs = [...new Set(a.remotes.map((r) => ccOf(r)).filter(Boolean))].slice(0, 5);
        return `
          <div class="tr-app" data-ta="${idx}">
            ${iconTag(a.path, a.process)}
            <div class="tr-app-main">
              <div class="tr-app-name"><span class="fw-name-text">${esc(a.process)}</span> <span class="dot-live"></span></div>
              <div class="tr-app-meta mono">${a.established} ${t("web.est")} · ${a.remotes.length} ${t("stats.hosts")}</div>
            </div>
            <div class="tr-app-flags">${ccs.map((cc) => flagSvg(cc, LANG, false)).join("")}</div>
            <button class="btn sm web-btn" data-taweb="${idx}" title="${t("mon.web")}">${ico("web")}<span>${t("web.btn")}</span></button>
          </div>`;
      })
      .join("");

    body.innerHTML = `
      <div class="chips">
        <div class="chip"><div class="chip-ico info">${ico("arrowDown")}</div><div class="chip-body">
          <span class="chip-val info">${fmtBytes(c.rx)}</span><span class="chip-lbl">${t("graph.down")}</span></div></div>
        <div class="chip"><div class="chip-ico up">${ico("arrowUp")}</div><div class="chip-body">
          <span class="chip-val up">${fmtBytes(c.tx)}</span><span class="chip-lbl">${t("graph.up")}</span></div></div>
        <div class="chip"><div class="chip-ico ok">${ico("activity")}</div><div class="chip-body">
          <span class="chip-val ok">${est}</span><span class="chip-lbl">${t("dash.connections")}</span></div></div>
        <div class="chip"><div class="chip-ico warn">${ico("monitor")}</div><div class="chip-body">
          <span class="chip-val warn">${conns.length}</span><span class="chip-lbl">${t("sub.total")}</span></div></div>
      </div>

      <div class="card quick-card">
        <div><h3>${t("dash.quick")}</h3><p class="hint" style="margin-top:4px">${t("dash.quickDesc")}</p></div>
        <div class="toolbar" style="margin:0">
          <button class="btn primary" id="qPrivacy">${ico("lock")}<span>${t("dash.quickPrivacy")}</span></button>
          <button class="btn" id="qHosts">${ico("hosts")}<span>${t("dash.quickHosts")}</span></button>
        </div>
      </div>

      <div class="section-title">${t("dash.topApps")} <span class="count">${topApps.length}</span></div>
      <div class="tr-grid">${topRows || `<div class="empty sm">${t("mon.empty")}</div>`}</div>`;

    fillIcons(body);
    body.querySelector("#qPrivacy").onclick = async () => {
      await call("privacy_recommended"); toast(t("toast.applied"));
    };
    body.querySelector("#qHosts").onclick = async () => {
      await call("hosts_apply", { telemetry: true, ads: true, trackers: true, aggressive: false });
      toast(t("toast.applied"));
    };
    body.querySelectorAll("[data-ta]").forEach((el) => {
      el.onclick = () => {
        const a = topApps[+el.dataset.ta];
        if (a) openWeb({ pid: a.pid, name: a.process, path: a.path });
      };
      el.oncontextmenu = (ev) => {
        ev.preventDefault();
        const a = topApps[+el.dataset.ta];
        if (!a) return;
        showCtxMenu(ev.clientX, ev.clientY, appCtxItems(
          { path: a.path, proc: a.process, pid: a.pid },
          { onchange: () => drawTraffic() }
        ));
      };
    });
  };

  const renderSub = () => {
    stopGraph();
    if (monTimer) { clearInterval(monTimer); monTimer = null; }
    const rb = root.querySelector("#rangesBar");
    if (rb) rb.classList.toggle("hidden", curSub !== "all");
    if (curSub === "all") return drawGraph();
    if (curSub === "apps") return views.stats(body);
    if (curSub === "conns") return views.monitor(body);
    if (curSub === "devices") return views.devices(body);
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

// Firewall — GlassWire-style app list with crisp vector block toggles + Web
let fwFilter = "";
views.firewall = async (root) => {
  const [fwOn, rules, apps, history] = await Promise.all([
    invoke("firewall_enabled").catch(() => "unknown"),
    invoke("firewall_list").catch(() => []),
    invoke("app_stats").catch(() => []),
    invoke("app_history").catch(() => []),
  ]);

  const normFwPath = (p) => String(p || "").replace(/\//g, "\\").toLowerCase();
  const fwTargetPath = (name, path, pid = 0) => {
    if (!path && pid === 4 && String(name || "").toLowerCase() === "system") return "System";
    return path || "";
  };
  const fwKey = (name, path, pid = 0) => {
    const p = fwTargetPath(name, path, pid);
    return p ? `p:${normFwPath(p)}` : `n:${String(name || "").toLowerCase()}`;
  };
  const blankFwEntry = (name, path, pid = 0) => ({
    name: name || (path ? String(path).split(/[\\/]/).pop() : "—"),
    path: fwTargetPath(name, path, pid),
    pid: pid || 0,
    blocked: false,
    blockOut: false,
    blockIn: false,
    active: false,
    eps: [],
    lastSeen: 0,
  });
  const map = new Map();
  const fwEntry = (name, path, pid = 0) => {
    const k = fwKey(name, path, pid);
    if (!map.has(k)) map.set(k, blankFwEntry(name, path, pid));
    return map.get(k);
  };

  rules.forEach((r) => {
    const e = fwEntry(r.name, r.path, 0);
    if (r.remote_ip) {
      if (!e.eps.includes(r.remote_ip)) e.eps.push(r.remote_ip);
    } else {
      e.blockOut = e.blockOut || r.block_out;
      e.blockIn = e.blockIn || r.block_in;
      e.blocked = e.blocked || r.block_out || r.block_in;
    }
    if (r.name) e.name = r.name;
  });
  history.forEach((h) => {
    const e = fwEntry(h.process, h.path, h.pid);
    e.lastSeen = Math.max(e.lastSeen, h.last_seen || 0);
    if (!e.pid) e.pid = h.pid || 0;
    if (!e.path && h.path) e.path = fwTargetPath(h.process, h.path, h.pid);
    if ((!e.name || e.name === "—") && h.process) e.name = h.process;
  });
  apps.forEach((a) => {
    const e = fwEntry(a.process, a.path, a.pid);
    e.active = a.active;
    e.pid = a.pid || e.pid;
    e.name = a.process || e.name;
    const target = fwTargetPath(a.process, a.path, a.pid);
    if (target) e.path = target;
  });
  for (const [key, e] of [...map.entries()]) {
    if (e.path) continue;
    const target = [...map.values()].find(
      (x) => x !== e && x.path && String(x.name || "").toLowerCase() === String(e.name || "").toLowerCase()
    );
    if (!target) continue;
    target.blocked = target.blocked || e.blocked;
    target.blockOut = target.blockOut || e.blockOut;
    target.blockIn = target.blockIn || e.blockIn;
    target.active = target.active || e.active;
    target.pid = target.pid || e.pid;
    target.lastSeen = Math.max(target.lastSeen, e.lastSeen);
    e.eps.forEach((ip) => { if (!target.eps.includes(ip)) target.eps.push(ip); });
    map.delete(key);
  }
  let list = [...map.values()];
  await ensureFlags(list.flatMap((a) => a.eps));

  if (fwFilter) {
    const f = fwFilter.toLowerCase();
    list = list.filter((a) =>
      String(a.name || "").toLowerCase().includes(f) ||
      String(a.path || "").toLowerCase().includes(f) ||
      (normFwPath(a.path) === "system" && t("fw.systemTarget").toLowerCase().includes(f))
    );
  }
  const blocked = list.filter((a) => a.blocked || a.eps.length).sort((a, b) => a.name.localeCompare(b.name));
  const allowed = list.filter((a) => !a.blocked && !a.eps.length).sort((a, b) => a.name.localeCompare(b.name));

  const rowHtml = (a) => {
    const isSystem = normFwPath(a.path) === "system";
    const shownName = isSystem && String(a.name || "").toLowerCase() === "system" ? "System" : a.name;
    const shownPath = isSystem ? t("fw.systemTarget") : (a.path || t("fw.noPath"));
    const canBlock = !!a.path;
    const blockTitle = canBlock
      ? (a.blocked ? t("action.unblock") : t("action.block"))
      : t("fw.noBlockPath");
    return `
    <div class="fw-row" data-path="${esc(a.path)}" data-name="${esc(shownName)}" data-pid="${a.pid || 0}">
      <button class="flame ${a.blocked ? "on" : ""}" title="${esc(blockTitle)}" ${canBlock ? "" : "disabled"}>
        ${ico(a.blocked ? "flame" : "shield")}
      </button>
      ${iconTag(isSystem ? "" : a.path, shownName)}
      <div class="fw-app">
        <span class="fw-name"><span class="fw-name-text">${esc(shownName)}</span>${a.active ? ' <span class="dot-live"></span>' : ""}</span>
        <span class="fw-path mono" title="${esc(shownPath)}">${esc(shownPath)}</span>
      </div>
      ${muteTargetFor(a.path, shownName) ? `<button class="icon-btn xs ev-mute fw-mute ${isMutedApp(a.path, shownName) ? "on" : ""}" data-fwmute title="${esc(isMutedApp(a.path, shownName) ? t("ev.unmuteApp") : t("ev.muteApp"))}">${ico(isMutedApp(a.path, shownName) ? "bell" : "bellOff")}</button>` : ""}
      <button class="btn sm web-btn" data-fwweb title="${t("mon.web")}">${ico("web")}<span>${t("web.btn")}</span></button>
      <div class="fw-tags">
        ${a.eps.slice(0, 5).map((ip) => `<button class="ep-chip" data-ep="${esc(ip)}" title="${t("fw.epBlock")}">${flagBadge(ip)}<span class="mono">${esc(ip)}</span></button>`).join("")}
        ${a.eps.length > 5 ? `<button class="ep-chip more-chip" title="${t("mon.web")}">+${a.eps.length - 5}</button>` : ""}
        ${a.active ? `<span class="pill est">${t("dash.active")}</span>` : ""}
      </div>
    </div>`;
  };

  root.innerHTML = `
    <div class="page-wrap">
      <div class="fw-top">
        <div class="fw-title">
          <span class="title-ico">${ico("shield")}</span>
          <span>${t("fw.title")}</span>
          <button class="fw-state ${fwOn === "on" ? "on" : "off"}" id="fwState">${fwOn === "on" ? "ON" : "OFF"}</button>
        </div>
        <div class="spacer"></div>
        ${searchBox("fwSearch", t("fw.search"), fwFilter)}
        <button class="btn sm" id="addApp">${ico("plus")}<span>${t("action.addApp")}</span></button>
        <button class="btn danger sm" id="clearRules">${ico("trash")}<span>${t("action.clearRules")}</span></button>
      </div>
      <p class="hint" style="margin-bottom:14px">${t("fw.desc")}</p>

      <div class="section-title">${t("fw.blockedGroup")} <span class="count">${blocked.length}</span></div>
      ${blocked.length ? blocked.map(rowHtml).join("") : `<div class="empty sm">${t("fw.noBlocked")}</div>`}

      <div class="section-title">${t("fw.activeGroup")} <span class="count">${allowed.length}</span></div>
      ${allowed.length ? allowed.map(rowHtml).join("") : `<div class="empty sm">${t("mon.empty")}</div>`}
    </div>
  `;
  fillIcons(root);

  const toggleRow = async (path, nowBlocked) => {
    if (!path) return;
    if (!nowBlocked && normFwPath(path) === "system" && !await confirmAction(t("confirm.blockSystem"))) return;
    if (nowBlocked) {
      const entry = map.get(`p:${normFwPath(path)}`) || {};
      if (entry.blockOut) await call("firewall_unblock", { path, direction: "out" });
      if (entry.blockIn) await call("firewall_unblock", { path, direction: "in" });
      for (const ip of entry.eps || []) await call("firewall_unblock", { path, direction: "out", remote: ip });
    } else {
      await call("firewall_block", { path, direction: "out" });
    }
    render("firewall");
  };
  root.querySelectorAll(".fw-row .flame").forEach((b) => {
    b.onclick = (e) => {
      e.stopPropagation();
      const row = b.closest(".fw-row");
      toggleRow(row.dataset.path, b.classList.contains("on"));
    };
  });
  root.querySelectorAll(".fw-row").forEach((row) => {
    row.onclick = (e) => {
      if (e.target.closest(".flame")) return;
      if (e.target.closest("[data-fwmute]")) return;
      const epBtn = e.target.closest("[data-ep]");
      openWeb({
        pid: +row.dataset.pid || 0,
        name: row.dataset.name,
        path: row.dataset.path,
        focusIp: epBtn ? epBtn.dataset.ep : "",
      });
    };
    const muteBtn = row.querySelector("[data-fwmute]");
    if (muteBtn) {
      muteBtn.onclick = async (e) => {
        e.stopPropagation();
        const st = await toggleMuteApp(row.dataset.path, row.dataset.name);
        if (st === null) return;
        toast(t(st ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", row.dataset.name));
        renderMutedAppsList();
        render("firewall");
      };
    }
    row.oncontextmenu = (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const epBtn = ev.target.closest ? ev.target.closest("[data-ep]") : null;
      showCtxMenu(ev.clientX, ev.clientY, appCtxItems(
        { path: row.dataset.path, proc: row.dataset.name, pid: +row.dataset.pid || 0 },
        {
          focusIp: epBtn ? epBtn.dataset.ep : "",
          onchange: () => render("firewall"),
        }
      ));
    };
  });
  root.querySelector("#fwState").onclick = async () => {
    await call("firewall_set", { enabled: fwOn !== "on" });
    render("firewall");
  };
  const search = root.querySelector("#fwSearch");
  let searchTimer = null;
  search.oninput = () => {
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

// Statistics — per-app real-time activity + country flags + Connection Web
views.stats = async (root) => {
  root.innerHTML = `
    <div class="gw-subtabs sub-inline">
      <div class="fw-title"><span class="title-ico">${ico("apps")}</span><span>${t("stats.title")}</span></div>
      <div class="spacer"></div>
      ${searchBox("stSearch", t("fw.search"))}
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

  const draw = async (force = false) => {
    if (PAGE_HIDDEN && !force) return;
    let apps = await invoke("app_stats").catch(() => []);
    if (filter) {
      const f = filter.toLowerCase();
      apps = apps.filter(
        (a) =>
          a.process.toLowerCase().includes(f) ||
          a.path.toLowerCase().includes(f) ||
          a.remotes.some((r) => r.toLowerCase().includes(f))
      );
    }
    await ensureFlags(apps.flatMap((a) => a.remotes.slice(0, 10)));
    const key = JSON.stringify(apps) + "|" + apps.flatMap((a) => a.remotes.slice(0, 10).map(ccOf)).join(",");
    if (key === lastKey && !force) return;
    lastKey = key;
    if (!apps.length) { body.innerHTML = `<div class="empty">${t("mon.empty")}</div>`; return; }

    body.innerHTML = apps
      .map(
        (a, idx) => `
      <div class="st-card">
        <div class="st-row" data-st="${idx}">
          ${iconTag(a.path, a.process)}
          <div class="st-main">
            <span class="st-name"><span class="fw-name-text">${esc(a.process)}</span> ${a.active ? '<span class="dot-live"></span>' : ""}</span>
            <span class="st-path mono" title="${esc(a.path || "")}">${esc(a.path || "—")}</span>
          </div>
          <div class="st-nums">
            <span class="st-num"><b>${a.established}</b><i>${t("sub.established")}</i></span>
            <span class="st-num"><b>${a.total}</b><i>${t("sub.total")}</i></span>
            <span class="st-num"><b>${a.remotes.length}</b><i>${t("stats.hosts")}</i></span>
          </div>
          <div class="st-acts">
            ${muteTargetFor(a.path, a.process) ? `<button class="icon-btn xs ev-mute ${isMutedApp(a.path, a.process) ? "on" : ""}" data-stmute="${idx}" title="${esc(isMutedApp(a.path, a.process) ? t("ev.unmuteApp") : t("ev.muteApp"))}">${ico(isMutedApp(a.path, a.process) ? "bell" : "bellOff")}</button>` : ""}
            <button class="btn sm web-btn" data-stweb="${idx}" title="${t("mon.web")}">${ico("web")}<span>${t("web.btn")}</span></button>
            <button class="btn danger sm" data-block="${esc(a.path)}" ${a.path ? "" : "disabled"}>${ico("ban")}<span>${t("mon.block")}</span></button>
          </div>
        </div>
        ${
          a.remotes.length
            ? `<div class="st-remotes">${a.remotes
                .slice(0, 10)
                .map(
                  (r) =>
                    `<button class="remote-pill mono" data-st="${idx}" data-ip="${esc(r.split(":")[0])}">${flagBadge(r)}<span>${esc(r)}</span></button>`
                )
                .join("")}${a.remotes.length > 10 ? `<button class="remote-pill more-pill" data-st="${idx}">+${a.remotes.length - 10}</button>` : ""}</div>`
            : ""
        }
      </div>`
      )
      .join("");

    fillIcons(body);
    body.querySelectorAll("[data-block]").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        if (!b.dataset.block) return;
        await call("firewall_block", { path: b.dataset.block, direction: "out" });
        toast(t("toast.applied"));
      };
    });
    body.querySelectorAll(".st-row[data-st]").forEach((row) => {
      row.onclick = (e) => {
        if (e.target.closest("[data-block]")) return;
        if (e.target.closest("[data-stmute]")) return;
        const a = apps[+row.dataset.st];
        if (a) openWeb({ pid: a.pid, name: a.process, path: a.path });
      };
      row.oncontextmenu = (ev) => {
        ev.preventDefault();
        const a = apps[+row.dataset.st];
        if (!a) return;
        showCtxMenu(ev.clientX, ev.clientY, appCtxItems(
          { path: a.path, proc: a.process, pid: a.pid },
          { onchange: () => draw(true) }
        ));
      };
    });
    body.querySelectorAll("[data-stmute]").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        const a = apps[+b.dataset.stmute];
        if (!a) return;
        const st = await toggleMuteApp(a.path, a.process);
        if (st === null) return;
        toast(t(st ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", a.process));
        renderMutedAppsList();
        draw(true);
      };
    });
    body.querySelectorAll(".remote-pill[data-st]").forEach((btn) => {
      btn.onclick = () => {
        const a = apps[+btn.dataset.st];
        if (a) openWeb({ pid: a.pid, name: a.process, path: a.path, focusIp: btn.dataset.ip || "" });
      };
    });
  };
  search.oninput = () => { filter = search.value; draw(true); };
  await draw(true);
  if (monTimer) clearInterval(monTimer);
  monTimer = setInterval(() => { if (auto.checked) draw(); }, 2500);
};

// Packet debugger (WinDivert when present, raw-socket otherwise)
let dbgTimer = null;
views.debugger = async (root) => {
  const [running, engine, conns] = await Promise.all([
    invoke("debugger_running").catch(() => false),
    invoke("debugger_engine").catch(() => "rawsock"),
    invoke("monitor_snapshot").catch(() => []),
  ]);

  const seen = new Map();
  conns.forEach((c) => { if (!seen.has(c.pid)) seen.set(c.pid, c.process); });
  const procOpts = [...seen.entries()]
    .map(([pid, name]) => `<option value="${pid}">${esc(name)} · ${pid}</option>`)
    .join("");

  root.innerHTML = `
    <div class="page-wrap">
      <div class="fw-top">
        <div class="fw-title">
          <span class="title-ico">${ico("radar")}</span>
          <span>${t("dbg.title")}</span>
          <span class="fw-state ${running ? "on" : "off"}">${running ? "REC" : "OFF"}</span>
          <span class="pill">${engine === "windivert" ? "WinDivert" : "raw socket"}</span>
        </div>
        <div class="spacer"></div>
        <select class="search" id="dbgPid"><option value="0">${t("dbg.allProcs")}</option>${procOpts}</select>
        <button class="btn primary sm" id="dbgStart" ${running ? "disabled" : ""}>${ico("play")}<span>${t("dbg.start")}</span></button>
        <button class="btn danger sm" id="dbgStop" ${running ? "" : "disabled"}>${ico("stop")}<span>${t("dbg.stop")}</span></button>
        <button class="btn sm" id="dbgClear">${ico("trash")}<span>${t("action.clear")}</span></button>
      </div>
      <p class="hint" style="margin-bottom:12px">${t("dbg.hint")}</p>
      <div id="dbgBody"><div class="empty">${t("dbg.empty")}</div></div>
    </div>
  `;

  const body = root.querySelector("#dbgBody");
  let lastKey = "";
  const draw = async () => {
    if (PAGE_HIDDEN) return;
    const pk = await invoke("debugger_packets").catch(() => []);
    const key = pk.length + ":" + (pk.length ? pk[pk.length - 1].ts + pk[pk.length - 1].info : "");
    if (key === lastKey) return;
    lastKey = key;
    if (!pk.length) { body.innerHTML = `<div class="empty">${t("dbg.empty")}</div>`; return; }

    const rev = pk.slice().reverse();
    await ensureFlags(rev.slice(0, 120).map((p) => (p.direction === "out" ? p.dst : p.src)));

    body.innerHTML = `<div class="table-wrap"><table class="table"><thead><tr>
      <th style="width:30px"></th>
      <th>${t("mon.col.process")}</th>
      <th>${t("dbg.col.proto")}</th>
      <th>${t("dbg.col.dst")}</th>
      <th>${t("dbg.col.info")}</th>
      <th>${t("dbg.col.size")}</th>
      <th style="width:38px"></th>
    </tr></thead><tbody>${rev
      .map((p, idx) => {
        const ep = p.direction === "out" ? p.dst : p.src;
        const canWeb = p.pid > 0 || (p.process && p.process !== "FreekTweak");
        return `<tr class="${canWeb ? "ev-click" : ""}" ${canWeb ? `data-pk="${idx}"` : ""}>
          <td class="dir ${p.direction}">${ico(p.direction === "out" ? "arrowUp" : "arrowDown")}</td>
          <td class="ev-proc"><div class="ev-pwrap">${iconTag(p.path, p.process || ("PID " + p.pid))}<div>
            <div class="ev-pname">${esc(p.process || ("PID " + p.pid))}</div>
            ${p.pid ? `<div class="ev-ppid mono">PID ${p.pid}</div>` : ""}
          </div></div></td>
          <td><span class="pill ${p.proto === "ERR" ? "err" : p.proto === "SYS" ? "lis" : p.proto === "HTTP" || p.proto === "HTTPS" ? "est" : ""}">${esc(p.proto)}</span></td>
          <td class="mono"><span class="ep-cell">${flagBadge(ep)}<span>${esc(ep || "—")}</span></span></td>
          <td class="mono dbg-info" title="${esc(p.info)}">${esc(p.info)}</td>
          <td class="mono">${p.size ? fmtBytes(p.size) : "—"}</td>
          <td>${canWeb ? `<button class="icon-btn xs" data-pkweb="${idx}" title="${t("mon.web")}">${ico("web")}</button>` : ""}</td>
        </tr>`;
      })
      .join("")}</tbody></table></div>`;

    fillIcons(body);
    body.querySelectorAll("[data-pk]").forEach((tr) => {
      tr.onclick = () => {
        const p = rev[+tr.dataset.pk];
        if (!p) return;
        const ep = p.direction === "out" ? p.dst : p.src;
        openWeb({ pid: p.pid, name: p.process, path: p.path, focusIp: ep ? ep.split(":")[0] : "" });
      };
      tr.oncontextmenu = (ev) => {
        ev.preventDefault();
        const p = rev[+tr.dataset.pk];
        if (!p || (!p.process && !p.path)) return;
        const ep = p.direction === "out" ? p.dst : p.src;
        showCtxMenu(ev.clientX, ev.clientY, appCtxItems(
          { path: p.path, proc: p.process, pid: p.pid },
          { focusIp: ep ? ep.split(":")[0] : "", copyText: ep || "", copyLabel: t("ctx.copyAddr") }
        ));
      };
    });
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
  ["glacier", "linear-gradient(135deg,#f3f6fc 55%,#3b6fe0 55%)"],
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

  const toggle = (id, label, desc, checked) => `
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
    <div class="page-wrap narrow">
      <div class="fw-title" style="margin-bottom:14px"><span class="title-ico">${ico("settings")}</span><span>${t("settings.title")}</span></div>
      <div class="section-title">${t("settings.general")}</div>
      ${toggle("autostart", t("settings.autostart"), t("settings.autostartDesc"), s.autostart)}
      <div class="hint" style="margin-bottom:8px">${t("settings.autostartUac")}</div>
      ${toggle("start_minimized", t("settings.startMin"), t("settings.startMinDesc"), s.start_minimized)}
      ${toggle("minimize_to_tray", t("settings.toTray"), t("settings.toTrayDesc"), s.minimize_to_tray)}
      ${toggle("notifications", t("settings.notify"), t("settings.notifyDesc"), s.notifications)}
      ${toggle("quiet_mode", t("settings.quietMode"), t("settings.quietModeDesc"), s.quiet_mode)}
      ${toggle("quiet_fullscreen", t("settings.quietFullscreen"), t("settings.quietFullscreenDesc"), s.quiet_fullscreen)}
      <div class="toolbar" style="margin:6px 0 2px; align-items:center">
        <button class="btn mini" id="notifyTest">${t("settings.notifyTest")}</button>
        <span class="hint" id="notifyTestStatus"></span>
      </div>
      <div class="muted-apps">
        <div class="muted-head">
          <div>
            <div class="row-title">${t("settings.mutedTitle")}</div>
            <div class="hint">${t("settings.mutedDesc")}</div>
          </div>
          <button class="btn mini" id="muteAdd">${t("settings.mutedAdd")}</button>
        </div>
        <div id="mutedAppsList"></div>
      </div>
      ${toggle("geoip_online", t("set.geoip"), t("set.geoipDesc"), s.geoip_online)}
      <div class="section-title">${t("settings.alerts")}</div>
      ${alertRows}
      <div class="section-title">${t("settings.updates")}</div>
      <div class="card">
        ${toggle("update_check", t("upd.auto"), t("upd.autoDesc"), s.update_check)}
        <div class="toolbar" style="margin:12px 0 0">
          <button class="btn" id="updCheck">${ico("updates")}<span>${t("upd.check")}</span></button>
          <button class="btn primary hidden" id="updInstall"></button>
        </div>
        <p class="hint" id="updStatus" style="margin-top:8px"></p>
      </div>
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
    </div>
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

  const notifyTest = root.querySelector("#notifyTest");
  const notifyTestStatus = root.querySelector("#notifyTestStatus");
  notifyTest.onclick = async () => {
    notifyTest.disabled = true;
    notifyTestStatus.textContent = "";
    try {
      await osNotify("FreekTweak", t("settings.notifyTestBody"));
      notifyTestStatus.textContent = t("settings.notifyTestOk");
    } catch (err) {
      notifyTestStatus.textContent = `${t("settings.notifyTestFail")}: ${err}`;
    }
    notifyTest.disabled = false;
  };

  renderMutedAppsList();
  const mutedAppsList = root.querySelector("#mutedAppsList");
  mutedAppsList.onclick = (e) => {
    const btn = e.target.closest("[data-unmute]");
    if (!btn || !mutedAppsList.contains(btn)) return;
    removeMutedApp(+btn.dataset.unmute).then(renderMutedAppsList);
  };
  root.querySelector("#muteAdd").onclick = async () => {
    if (!dialog) return;
    const file = await dialog.open({
      multiple: false,
      filters: [{ name: "Executable", extensions: ["exe"] }],
    });
    if (file && (await addMutedApp(file))) renderMutedAppsList();
  };

  const updStatus = root.querySelector("#updStatus");
  const updInstall = root.querySelector("#updInstall");
  root.querySelector("#updCheck").onclick = async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    updStatus.textContent = t("upd.checking");
    try {
      const info = await invoke("update_check_now");
      if (info.newer) {
        updStatus.textContent = `${t("upd.found").replace("%s", info.latest)} — ${info.asset}`;
        updInstall.textContent = t("upd.install").replace("%s", info.latest);
        updInstall.classList.remove("hidden");
      } else {
        updStatus.textContent = `${t("upd.latest")} (v${info.current})`;
        updInstall.classList.add("hidden");
      }
    } catch (err) {
      updStatus.textContent = String(err);
    }
    btn.disabled = false;
  };
  updInstall.onclick = async () => {
    if (!await confirmAction(t("confirm.update").replace("%s", updInstall.textContent))) return;
    try {
      await invoke("update_install");
    } catch (err) {
      updStatus.textContent = String(err);
    }
  };

  const collect = () => {
    const out = JSON.parse(JSON.stringify(s));
    root.querySelectorAll("input[data-opt]").forEach((el) => {
      const k = el.dataset.opt;
      if (k.startsWith("alert:")) out.alerts[k.slice(6)] = el.checked;
      else out[k] = el.type === "checkbox" ? el.checked : el.value;
    });
    return out;
  };
  root.querySelectorAll("input[data-opt]").forEach((el) => {
    el.onchange = async () => {
      const ns = collect();
      Object.assign(s, ns);
      try {
        await call("settings_set", { settings: ns });
        if (el.dataset.opt === "geoip_online") ccCache.clear();
        toast(t("toast.applied"));
      } catch {
        if (el.type === "checkbox") el.checked = !el.checked;
      }
    };
  });
};

// Monitor — GlassWire-style: processes grouped, vector flags + Connection Web
let monTimer = null;
const monExpanded = new Set();
let monTouched = false;

const dirIco = { out: "arrowUp", in: "arrowDown", listen: "listen", "": "monitor" };
const flagTag = { lan: "LAN", loopback: "127.x", dns: "DNS", bcast: "BCAST" };
const stateCls = (s) =>
  s === "ESTABLISHED" ? "est" : s === "LISTENING" || s === "BOUND" ? "lis" : "";

views.monitor = async (root) => {
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">${ico("monitor")}</div>
        <div><h3>${t("mon.title")}</h3><div class="hint">${t("mon.desc")}</div></div>
      </div>
      <div class="hero-right">
        ${searchBox("monQ", t("mon.search"))}
        <label class="checkline" style="padding:0"><input type="checkbox" id="auto" checked> ${t("mon.auto")}</label>
      </div>
    </div>
    <div id="monBody"></div>
  `;

  const body = root.querySelector("#monBody");
  const q = root.querySelector("#monQ");
  let lastKey = "";

  const connRow = (c, gIdx) => {
    const flags = c.flags
      .map((f) => flagTag[f] ? `<span class="tag flag">${flagTag[f]}</span>` : "")
      .join("");
    const hostLine = c.host
      ? `<div class="host" title="${esc(c.host)}">${esc(c.host)}</div>`
      : "";
    const svc = c.service ? `<span class="tag svc">${esc(c.service)}</span>` : "";
    const clsKeys = { telemetry: "tel.connBadge", ads: "tel.adsBadge", trackers: "tel.trackersBadge", aggressive: "tel.aggrBadge" };
    const clsBadge = c.cls && clsKeys[c.cls]
      ? `<span class="tag tel" title="${esc(c.host || c.remote)}">${t(clsKeys[c.cls])}</span>`
      : "";
    const rip = c.remote ? c.remote.split(":")[0] : "";
    const ccBadge = c.remote ? flagBadge(c.remote, false, c.cc) : "";
    return `<tr class="${rip ? "ev-click" : ""}" data-mg="${gIdx}" data-ip="${esc(rip)}">
      <td class="dir ${c.direction}" title="${c.direction}">${ico(dirIco[c.direction] || "monitor")}</td>
      <td><span class="pill proto">${c.proto}</span></td>
      <td><span class="pill ${stateCls(c.state)}">${c.state}</span></td>
      <td class="mono">${esc(c.local)}</td>
      <td class="mono"><span class="ep-cell">${ccBadge}<span>${esc(c.remote || "—")}</span></span>${hostLine}</td>
      <td>${svc}${clsBadge}${flags}</td>
    </tr>`;
  };

  const draw = async (force) => {
    if (PAGE_HIDDEN && !force) return;
    const groups = await invoke("conn_detail").catch(() => []);
    groups.forEach((g) => g.conns.forEach((c) => { if (c.remote && c.cc) seedCc(c.remote, c.cc); }));

    const needle = (q.value || "").trim().toLowerCase();
    const key = JSON.stringify(groups) + "|" + [...monExpanded].join(",") + "|" + needle;
    if (key === lastKey && !force) return;
    lastKey = key;

    const show = needle
      ? groups.filter(
          (g) =>
            g.name.toLowerCase().includes(needle) ||
            g.path.toLowerCase().includes(needle) ||
            g.conns.some(
              (c) =>
                c.remote.toLowerCase().includes(needle) ||
                c.host.toLowerCase().includes(needle) ||
                c.local.toLowerCase().includes(needle) ||
                (c.cls && c.cls.includes(needle)) ||
                (c.cc && (c.cc.toLowerCase().includes(needle) || countryName(c.cc, LANG).toLowerCase().includes(needle)))
            )
        )
      : groups;

    if (!show.length) {
      body.innerHTML = `<div class="empty">${t("mon.empty")}</div>`;
      return;
    }

    body.innerHTML = show
      .map((g, gIdx) => {
        const gkey = `${g.pid}|${g.name}`;
        const open = monExpanded.has(gkey) || (!monTouched && g.established > 0);
        const ccs = [...new Set(g.conns.map((c) => c.cc).filter((x) => x && x !== "LAN"))].slice(0, 4);
        const kindBadge =
          g.kind === "pure" ? `<span class="tag telproc" title="${t("hosts.procsPure")}">${t("tel.procTel")}</span>`
          : g.kind === "mixed" ? `<span class="tag mixedproc" title="${t("hosts.procsMixed")}">${t("hosts.procsMixed")}</span>`
          : "";
        const marks =
          (ccs.length ? `<span class="proc-flags">${ccs.map((cc) => flagSvg(cc, LANG, false)).join("")}</span>` : "") +
          kindBadge +
          (g.tel ? `<span class="tag tel" title="${t("tel.procTel")}">${g.tel}</span>` : "") +
          (g.block_out ? `<span class="tag block">${t("mon.blocked")}</span>` : "") +
          (g.listening ? `<span class="tag lis">${g.listening}</span>` : "") +
          (g.established ? `<span class="tag est">${g.established}</span>` : "") +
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
            <div class="proc-acts">
              ${muteTargetFor(g.path, g.name) ? `<button class="icon-btn xs ev-mute ${isMutedApp(g.path, g.name) ? "on" : ""}" data-mute-g="${gIdx}" title="${esc(isMutedApp(g.path, g.name) ? t("ev.unmuteApp") : t("ev.muteApp"))}">${ico(isMutedApp(g.path, g.name) ? "bell" : "bellOff")}</button>` : ""}
              <button class="btn sm web-btn" data-web="${gIdx}" title="${t("mon.web")}">${ico("web")}<span>${t("web.btn")}</span></button>
              ${
                g.path
                  ? `<button class="btn danger sm" data-block="${esc(g.path)}" ${g.block_out ? "disabled" : ""}>${ico("ban")}<span>${t("mon.block")}</span></button>`
                  : ""
              }
            </div>
            <span class="proc-arrow">${ico(open ? "chevDown" : "chevRight")}</span>
          </div>
          ${
            open
              ? `<div class="table-wrap"><table class="table conn-table"><tbody>${g.conns.map((c) => connRow(c, gIdx)).join("")}</tbody></table></div>`
              : ""
          }
        </div>`;
      })
      .join("");

    body.querySelectorAll("[data-tgl]").forEach((h) => {
      h.onclick = (e) => {
        if (e.target.closest("[data-block],[data-web]")) return;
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
        draw(true);
      };
    });
    body.querySelectorAll("[data-web]").forEach((b) => {
      b.onclick = () => {
        const g = show[+b.dataset.web];
        if (g) openWeb({ pid: g.pid, name: g.name, path: g.path });
      };
    });
    body.querySelectorAll("[data-mute-g]").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        const g = show[+b.dataset.muteG];
        if (!g) return;
        const st = await toggleMuteApp(g.path, g.name);
        if (st === null) return;
        toast(t(st ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", g.name));
        renderMutedAppsList();
        draw(true);
      };
    });
    body.querySelectorAll("[data-tgl]").forEach((h) => {
      h.oncontextmenu = (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        const g = show.find((x) => `${x.pid}|${x.name}` === h.dataset.tgl);
        if (!g) return;
        showCtxMenu(ev.clientX, ev.clientY, appCtxItems(
          { path: g.path, proc: g.name, pid: g.pid },
          { onchange: () => draw(true) }
        ));
      };
    });
    body.querySelectorAll("tr[data-mg]").forEach((tr) => {
      tr.onclick = () => {
        const g = show[+tr.dataset.mg];
        if (g) openWeb({ pid: g.pid, name: g.name, path: g.path, focusIp: tr.dataset.ip || "" });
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
    <div class="page-wrap">
      <div class="hero">
        <div class="hero-left">
          <div class="hero-ico">${ico("history")}</div>
          <div><h3>${t("ev.title")}</h3><div class="hint">${t("ev.desc")}</div></div>
        </div>
        <div class="hero-right">
          ${searchBox("evQ", t("ev.search"))}
          <button class="btn sm" id="evClear">${ico("trash")}<span>${t("ev.clear")}</span></button>
        </div>
      </div>
      <div class="fchips" id="evChips">
        ${["all", "conn", "block", "system"]
          .map((f) => `<button class="fchip ${evFilter === f ? "on" : ""}" data-f="${f}">${t("ev.f." + f)}</button>`)
          .join("")}
      </div>
      <div id="evBody"></div>
    </div>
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
    const dm = `${String(d.getDate()).padStart(2, "0")}.${String(d.getMonth() + 1).padStart(2, "0")}`;
    return today ? hm : `${dm} ${hm}`;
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
          (e.host || "").toLowerCase().includes(needle) ||
          e.path.toLowerCase().includes(needle) ||
          e.detail.toLowerCase().includes(needle))
    );
    await ensureFlags(rows.slice(0, 200).map((e) => e.remote));
    const key = JSON.stringify(rows.map((e) => [e.ts, e.kind, e.remote, e.host, ccOf(e.remote)]));
    if (key === lastKey && !force) return;
    lastKey = key;

    if (!rows.length) {
      body.innerHTML = `<div class="empty">${t("ev.empty")}</div>`;
      return;
    }
    body.innerHTML = `<div class="table-wrap"><table class="table"><tbody>${rows
      .map((e, idx) => {
        const cat = kindOf(e.kind);
        const canWeb = (cat === "conn" || cat === "block") && (e.path || e.process);
        const canMute = (cat === "conn" || cat === "block") && !!muteTargetForEvent(e);
        const muted = canMute && isMutedEvent(e);
        const webBtn = canWeb ? `<button class="icon-btn xs" data-evweb="${idx}" title="${t("mon.web")}">${ico("web")}</button>` : "";
        const muteBtn = canMute
          ? `<button class="icon-btn xs ev-mute ${muted ? "on" : ""}" data-evmute="${idx}" title="${esc(muted ? t("ev.unmuteApp") : t("ev.muteApp"))}">${ico(muted ? "bell" : "bellOff")}</button>`
          : "";
        const hasApp = !!(e.process || e.path);
        return `<tr ${canWeb ? `class="ev-click" data-ev="${idx}" title="${t("ev.webHint")}"` : ""} ${hasApp ? `data-evctx="${idx}"` : ""}>
          <td class="mono ev-ts">${fmtTs(e.ts)}</td>
          <td class="ev-kind"><span class="pill k-${cat}">${esc(kindLabel(e.kind))}</span></td>
          <td class="ev-proc"><div class="ev-pwrap">${iconTag(e.path, e.process)}<div>
            <div class="ev-pname" title="${esc(e.process || "—")}${e.path ? `\n${esc(e.path)}` : ""}">${esc(e.process || "—")}</div>
            ${e.pid ? `<div class="ev-ppid mono">PID ${e.pid}</div>` : ""}
          </div></div></td>
          <td class="mono ev-endpoint"><span class="ep-cell" title="${esc(e.remote)}">${flagBadge(e.remote)}<span>${esc(e.remote || "—")}</span></span>${e.host ? `<div class="host" title="${esc(e.host)}">${esc(e.host)}</div>` : ""}</td>
          <td class="hint ev-detail" title="${esc(e.detail || "")}">${esc(e.detail || "")}</td>
          <td class="ev-action"><div class="ev-actions">${webBtn}${muteBtn}</div></td>
        </tr>`;
      })
      .join("")}</tbody></table></div>`;

    body.querySelectorAll("[data-evmute]").forEach((b) => {
      b.onclick = async (ev) => {
        ev.stopPropagation();
        const item = rows[+b.dataset.evmute];
        const state = await toggleMuteForEvent(item);
        if (state === null) return;
        renderMutedAppsList();
        const subject = (item && (item.process || item.path)) || "";
        toast(t(state ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", subject));
        draw(true);
      };
    });
    body.querySelectorAll("[data-ev]").forEach((tr) => {
      tr.onclick = () => openEventWeb(rows[+tr.dataset.ev]);
    });
    body.querySelectorAll("[data-evctx]").forEach((tr) => {
      const item = rows[+tr.dataset.evctx];
      if (!item) return;
      tr.oncontextmenu = (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        const items = appCtxItems(
          { path: item.path, proc: item.process, pid: item.pid },
          {
            focusIp: item.remote ? item.remote.split(":")[0] : "",
            copyText: item.remote || "",
            copyLabel: t("ctx.copyAddr"),
            onchange: () => draw(true),
          }
        );
        showCtxMenu(ev.clientX, ev.clientY, items);
      };
    });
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
    if (!await confirmAction(t("confirm.eventsClear"))) return;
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
        <div class="hero-ico">${ico("lock")}</div>
        <div><h3>${t("priv.title")}</h3><div class="hint">${t("priv.desc")}</div></div>
      </div>
      <button class="btn primary" id="recommended">${ico("shieldCheck")}<span>${t("action.applyRecommended")}</span></button>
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
        el.checked = !el.checked;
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
        <div class="hero-ico">${ico("updates")}</div>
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
      <p class="hint warn-line">${ico("warn")}<span>${t("upd.warn")}</span></p>
    </div>
  `;
  root.querySelector("#updToggle").onchange = async (e) => {
    const el = e.target;
    try {
      if (el.checked) {
        if (!await confirmAction(t("confirm.updates"))) {
          el.checked = false;
          return;
        }
        await call("updates_block");
      } else {
        await call("updates_unblock");
      }
    } catch {
      el.checked = !el.checked;
      views.updates(root);
      return;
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
    const count = await invoke("hosts_count", { ...sel, aggressive: false }).catch(() => 0);
    root.querySelector("#hcount").textContent = count;
    const acount = await invoke("hosts_count", {
      telemetry: false,
      ads: false,
      trackers: false,
      aggressive: true,
    }).catch(() => 0);
    root.querySelector("#hacount").textContent = acount;
  };

  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">${ico("hosts")}</div>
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
        <button class="btn primary" id="applyHosts">${ico("check")}<span>${t("action.apply")}</span></button>
        <button class="btn danger" id="restoreHosts">${ico("refresh")}<span>${t("action.revert")}</span></button>
      </div>
      <div class="aggr-block">
        <div class="aggr-title">${ico("warn")}<span>${t("hosts.aggressive")}</span></div>
        <p class="hint">${t("hosts.aggressiveDesc")}</p>
        <p class="hint" style="margin-top:8px">${t("hosts.aggressiveCount")} <b id="hacount">—</b></p>
        <div class="toolbar" style="margin:10px 0 0">
          <button class="btn danger" id="applyAggr">${ico("shieldOff")}<span>${t("hosts.aggressiveApply")}</span></button>
        </div>
      </div>
    </div>
    <div class="card">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
        <div>
          <h4 style="margin:0">${t("hosts.procs")}</h4>
          <p class="hint" style="margin:6px 0 0;max-width:640px">${t("hosts.procsDesc")}</p>
        </div>
        <button class="btn primary" id="blockAllPure">${ico("ban")}<span>${t("hosts.procsBlockAllPure")}</span></button>
      </div>
      <div id="telprocsBody" style="margin-top:12px"><p class="hint">…</p></div>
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
    await call("hosts_apply", { ...sel, aggressive: false });
    toast(t("toast.applied"));
    views.hosts(root);
  };
  root.querySelector("#applyAggr").onclick = async () => {
    if (!await confirmAction(t("confirm.hostsAggressive"))) return;
    await call("hosts_apply", { ...sel, aggressive: true });
    toast(t("toast.applied"));
    views.hosts(root);
  };
  root.querySelector("#restoreHosts").onclick = async () => {
    await call("hosts_restore");
    toast(t("toast.reverted"));
    views.hosts(root);
  };

  // ---- telemetry process panel -------------------------------------------
  const telBody = root.querySelector("#telprocsBody");
  const renderTelProcs = async () => {
    const procs = await invoke("telemetry_procs").catch(() => []);
    if (!procs.length) {
      telBody.innerHTML = `<p class="hint">${t("hosts.procsNone")}</p>`;
      return;
    }
    telBody.innerHTML = procs
      .map((p, i) => {
        const kindTag = `<span class="tag ${p.kind === "pure" ? "telproc" : "mixedproc"}">${t(p.kind === "pure" ? "hosts.procsPure" : "hosts.procsMixed")}</span>`;
        const runTag = p.running
          ? `<span class="tag est">${t("hosts.procsRunning")}${p.instances > 1 ? " ×" + p.instances : ""}</span>`
          : `<span class="tag">${t("hosts.procsStopped")}</span>`;
        const btn = p.block_out
          ? `<button class="btn sm" data-tpu="${i}">${ico("check")}<span>${t("hosts.procsUnblock")}</span></button>`
          : `<button class="btn danger sm" data-tpb="${i}">${ico("ban")}<span>${t("hosts.procsBlock")}</span></button>`;
        return `<div class="telproc-row">
          ${iconTag(p.path, p.name)}
          <div class="telproc-id">
            <div>${esc(p.name)} ${kindTag} ${runTag}</div>
            <div class="mono" title="${esc(p.path)}">${esc(p.path)}</div>
          </div>
          ${p.block_out ? `<span class="tag block">${t("hosts.procsBlocked")}</span>` : ""}
          ${btn}
        </div>`;
      })
      .join("");
    fillIcons(telBody);
    telBody.querySelectorAll("[data-tpb]").forEach((b) => {
      b.onclick = async () => {
        const p = procs[+b.dataset.tpb];
        await call("firewall_block", { path: p.path, direction: "out" });
        toast(t("toast.applied"));
        renderTelProcs();
      };
    });
    telBody.querySelectorAll("[data-tpu]").forEach((b) => {
      b.onclick = async () => {
        const p = procs[+b.dataset.tpu];
        await call("firewall_unblock", { path: p.path, direction: "out" });
        toast(t("toast.applied"));
        renderTelProcs();
      };
    });
    return procs;
  };
  root.querySelector("#blockAllPure").onclick = async () => {
    const procs = await invoke("telemetry_procs").catch(() => []);
    const targets = procs.filter((p) => p.kind === "pure" && !p.block_out);
    for (const p of targets) {
      await call("firewall_block", { path: p.path, direction: "out" });
    }
    toast(t("toast.applied"));
    renderTelProcs();
  };
  renderTelProcs();

  render2();
};

// Cleaner — registry sweep for dead references, Wise/CCleaner-style.
views.cleaner = async (root) => {
  const backups = await invoke("cleaner_backups").catch(() => []);
  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">${ico("broom")}</div>
        <div><h3>${t("cl.title")}</h3><div class="hint">${t("cl.desc")}</div></div>
      </div>
      <button class="btn primary" id="clScan">${ico("search")}<span>${t("cl.scan")}</span></button>
    </div>
    <div id="clBody"><div class="empty">${t("cl.hint")}</div></div>
    <div class="card" style="margin-top:14px">
      <h3>${t("cl.restoreTitle")}</h3>
      <p class="hint" style="margin:4px 0 10px">${t("cl.restoreDesc")}</p>
      <div class="toolbar" style="margin:0">
        <select class="search" id="clBak" ${backups.length ? "" : "disabled"}>
          ${backups.length
            ? backups
                .map((b) => {
                  const d = b.ts ? new Date(b.ts * 1000).toLocaleString() : "";
                  return `<option value="${esc(b.name)}">${esc(b.name)} · ${d} · ${b.removed} ${t("cl.removed")}</option>`;
                })
                .join("")
            : `<option value="">${t("cl.noBackups")}</option>`}
        </select>
        <button class="btn sm" id="clRestore" ${backups.length ? "" : "disabled"}>${ico("refresh")}<span>${t("cl.restore")}</span></button>
      </div>
      <p class="hint" style="margin-top:8px">${t("cl.backupDir")}</p>
    </div>`;

  const body = root.querySelector("#clBody");
  root.querySelector("#clRestore").onclick = async () => {
    const sel = root.querySelector("#clBak");
    if (!sel || !sel.value) return;
    if (!await confirmAction(t("cl.confirmRestore"))) return;
    await call("cleaner_restore", { name: sel.value });
    toast(t("cl.restored"));
    views.cleaner(root);
  };

  root.querySelector("#clScan").onclick = async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    btn.querySelector("span").textContent = t("cl.scanning");
    const findings = await invoke("cleaner_scan").catch(() => null);
    btn.disabled = false;
    btn.querySelector("span").textContent = t("cl.rescan");
    if (!findings) return;
    if (!findings.length) {
      body.innerHTML = `<div class="empty">${t("cl.nothing")}</div>`;
      return;
    }
    const cats = {};
    findings.forEach((f) => (cats[f.category] = cats[f.category] || []).push(f));
    const order = ["startup", "shareddll", "apppaths", "uninstall", "muicache", "fonts", "soundevents", "help", "history"];
    let html = `<div class="card">
      <div class="cl-head">
        <label class="checkline" style="padding:0"><input type="checkbox" id="clAll" checked> ${t("cl.found")} <b>${findings.length}</b></label>
        <button class="btn primary sm" id="clFix">${ico("check")}<span>${t("cl.fix")}</span></button>
      </div>
      <p class="hint" style="margin:6px 0 12px">${t("cl.warn")}</p>`;
    order.forEach((cat) => {
      if (!cats[cat]) return;
      html += `<div class="section-title">${t("cl.cat." + cat)} <span class="count">${cats[cat].length}</span></div>`;
      html += cats[cat]
        .map(
          (f) => `
        <label class="cl-item"><input type="checkbox" class="cl-chk" data-id="${esc(f.id)}" checked>
          <span class="cl-item-main">
            <span class="cl-item-name">${esc(f.name)}</span>
            <span class="cl-item-loc mono">${esc(f.location)}${
              f.category === "history" ? ` — ${t("cl.records")} ${esc(f.detail)}` : f.detail ? ` — ${esc(f.detail)}` : ""
            }</span>
          </span>
        </label>`
        )
        .join("");
    });
    html += `</div>`;
    body.innerHTML = html;
    root.querySelector("#clAll").onchange = (e2) =>
      body.querySelectorAll(".cl-chk").forEach((c) => (c.checked = e2.target.checked));
    root.querySelector("#clFix").onclick = async () => {
      const ids = [...body.querySelectorAll(".cl-chk")].filter((c) => c.checked).map((c) => c.dataset.id);
      if (!ids.length) return;
      const r = await call("cleaner_fix", { ids });
      toast(
        `${t("cl.fixed")}: ${r.fixed}${r.failed ? ` · ${t("cl.failed")}: ${r.failed}` : ""}${r.backup ? ` · ${t("cl.backup")} ${r.backup}` : ""}`
      );
      views.cleaner(root);
    };
  };
};

// Autoruns — list / filter / disable / delete / inspect network web
let arFilter = "all";
let arQuery = "";
views.autorun = async (root) => {
  const items = await invoke("autorun_list").catch(() => []);
  const srcTag = (s) => `<span class="tag svc">${t("ar.src." + s) === "ar.src." + s ? s : t("ar.src." + s)}</span>`;
  const disabledCnt = items.filter((i) => !i.enabled).length;

  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">${ico("rocket")}</div>
        <div><h3>${t("ar.title")}</h3><div class="hint">${t("ar.desc")}</div></div>
      </div>
      <div class="hero-right">
        ${searchBox("arQ", t("ar.search"), arQuery)}
        <span class="pill">${items.length} · ${disabledCnt} ${t("ar.off")}</span>
      </div>
    </div>
    <div class="fchips" id="arChips">
      ${[
        ["all", t("ev.f.all")],
        ["reg", t("ar.f.reg")],
        ["folder", t("ar.f.folder")],
        ["off", t("ar.f.off")],
      ]
        .map(([k, l]) => `<button class="fchip ${arFilter === k ? "on" : ""}" data-af="${k}">${l}</button>`)
        .join("")}
    </div>
    <div id="arBody"></div>
  `;

  const body = root.querySelector("#arBody");
  const draw = () => {
    const q = arQuery.trim().toLowerCase();
    const list = items.filter((i) => {
      if (arFilter === "reg" && !i.source.startsWith("hk")) return false;
      if (arFilter === "folder" && !i.source.startsWith("startup")) return false;
      if (arFilter === "off" && i.enabled) return false;
      if (q) {
        const hay = `${i.name} ${i.desc} ${i.publisher} ${i.command}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (!list.length) {
      body.innerHTML = `<div class="empty">${t("ar.empty")}</div>`;
      return;
    }

    body.innerHTML = list
      .map(
        (i, idx) => `
      <div class="row ar-item ${i.enabled ? "" : "ar-off"}">
        <div class="ar-ico">${iconTag(i.exe, i.name)}</div>
        <div class="row-main" style="min-width:0;flex:1">
          <div class="row-title"><span>${esc(i.name)}</span> ${srcTag(i.source)}</div>
          ${i.desc ? `<div class="ar-desc" title="${esc(i.desc)}">${esc(i.desc)}</div>` : ""}
          <div class="row-desc ar-cmd mono" title="${esc(i.command)}">${esc(i.command)}</div>
          ${i.publisher ? `<div class="ar-pub">${ico("building")}<span>${esc(i.publisher)}</span></div>` : ""}
        </div>
        <div class="ar-actions">
          ${i.exe ? `<button class="icon-btn xs" data-arweb="${idx}" title="${t("mon.web")}">${ico("web")}</button>` : ""}
          <label class="switch"><input type="checkbox" data-id="${i.id}" ${i.enabled ? "checked" : ""}><span class="slider"></span></label>
          <button class="icon-btn xs danger-ico" data-del="${i.id}" title="${t("ar.del")}">${ico("trash")}</button>
        </div>
      </div>`
      )
      .join("");

    fillIcons(body);
    body.querySelectorAll("[data-arweb]").forEach((b) => {
      b.onclick = () => {
        const it = list[+b.dataset.arweb];
        if (it) openWeb({ name: it.name, path: it.exe });
      };
    });
    body.querySelectorAll("input[data-id]").forEach((el) => {
      el.onchange = async () => {
        try {
          await call("autorun_set", { id: el.dataset.id, on: el.checked });
          toast(el.checked ? t("ar.enabled") : t("ar.disabledToast"));
          views.autorun(root);
        } catch {
          el.checked = !el.checked;
        }
      };
    });
    body.querySelectorAll("[data-del]").forEach((b) => {
      b.onclick = async () => {
        const item = items.find((i) => i.id === b.dataset.del);
        if (!await confirmAction(t("confirm.autorunDel").replace("%s", item ? item.name : b.dataset.del))) return;
        await call("autorun_delete", { id: b.dataset.del });
        toast(t("ar.deleted"));
        views.autorun(root);
      };
    });
  };

  root.querySelectorAll("[data-af]").forEach((b) => {
    b.onclick = () => {
      arFilter = b.dataset.af;
      root.querySelectorAll("[data-af]").forEach((x) => x.classList.toggle("on", x === b));
      draw();
    };
  });
  root.querySelector("#arQ").oninput = (e) => {
    arQuery = e.target.value;
    draw();
  };
  draw();
};

// LAN devices — ARP table snapshot with LAN/country badges
views.devices = async (root) => {
  const draw = async () => {
    const list = await invoke("lan_devices").catch(() => []);
    const devs = list.filter((d) => !d.ip.startsWith("224.") && !d.ip.startsWith("239.") && !d.ip.endsWith(".255"));
    await ensureFlags(devs.map((d) => d.ip));
    const rows = devs
      .map(
        (d) => `<tr>
        <td class="mono"><span class="ep-cell">${flagBadge(d.ip)}<span>${esc(d.ip)}</span></span></td>
        <td class="mono">${esc(d.mac)}</td>
        <td><span class="tag svc">${t("dev." + d.kind) === "dev." + d.kind ? d.kind : t("dev." + d.kind)}</span></td>
      </tr>`
      )
      .join("");
    root.innerHTML = `
      <div class="card">
        <div class="toolbar" style="margin:0 0 12px">
          <span class="hint">${t("dev.desc")}</span>
          <div class="spacer"></div>
          <button class="btn sm" id="devRe">${ico("refresh")}<span>${t("action.refresh")}</span></button>
        </div>
        <div class="table-wrap">
          <table class="table">
            <thead><tr><th>${t("dev.ip")}</th><th>${t("dev.mac")}</th><th>${t("dev.kind")}</th></tr></thead>
            <tbody>${rows || `<tr><td colspan="3" class="empty">${t("dev.empty")}</td></tr>`}</tbody>
          </table>
        </div>
      </div>`;
    root.querySelector("#devRe").onclick = draw;
  };
  await draw();
};

// Defender — reversible disable (policies + services + tasks)
views.defender = async (root) => {
  const d = await invoke("defender_details").catch(() => null);
  const status = d ? d.state : await invoke("defender_status").catch(() => "unknown");
  const removed = !!(d && d.installed === false);
  const off = !removed && status === "on";
  const partial = !removed && status === "unknown";

  const tamperLine = !d || d.tamper_protection === null
    ? ""
    : `<p class="hint ${d.tamper_protection ? "warn-line" : "ok-line"}" style="margin-top:6px">${ico(d.tamper_protection ? "warn" : "shieldCheck")}<span>${
        d.tamper_protection ? t("def.tamperOn") : t("def.tamperOff")
      }</span></p>`;
  const rtLine = !d || d.realtime_active === null
    ? ""
    : `<p class="hint" style="margin-top:4px">${d.realtime_active ? t("def.rtActive") : t("def.rtOff")}</p>`;
  const svcLine = !d
    ? ""
    : `<p class="hint mono" style="margin-top:4px">${t("def.svcState")
        .replace("%1", d.services_disabled)
        .replace("%2", d.services_present)
        .replace("%3", d.policies_applied)
        .replace("%4", d.policies_total)}</p>`;
  const partialLine = partial
    ? `<p class="hint warn-line" style="margin-top:6px">${ico("warn")}<span>${t("def.partialWhy")}</span></p>`
    : "";

  root.innerHTML = `
    <div class="hero">
      <div class="hero-left">
        <div class="hero-ico">${ico("shield")}</div>
        <div><h3>${t("def.title")}</h3><div class="hint">${t("def.desc")}</div></div>
      </div>
      <label class="switch" ${removed ? `title="${esc(t("def.removed"))}"` : ""}>
        <input type="checkbox" id="defToggle" ${off ? "checked" : ""} ${removed ? "disabled" : ""}>
        <span class="slider"></span>
      </label>
    </div>
    <div class="card">
      <div class="stat">
        <span class="val ${removed ? "ok" : off || partial ? "warn" : "ok"}">${
          removed ? t("def.removed") : off ? t("def.disabledMsg") : partial ? t("def.partialMsg") : t("def.enabledMsg")
        }</span>
        <span class="lbl">${t("def.status")}</span>
      </div>
      ${removed ? `<p class="hint" style="margin-top:6px">${t("def.removedHint")}</p>` : ""}
      ${removed ? "" : svcLine}
      ${removed ? "" : rtLine}
      ${removed ? "" : tamperLine}
      ${removed ? "" : partialLine}
      <div class="toolbar" style="margin:10px 0 0">
        <button class="btn mini" id="defOpenSec">${ico("shield")}<span>${t("def.openSecurity")}</span></button>
      </div>
      ${removed ? "" : `<p class="hint warn-line" style="margin-top:10px">${ico("warn")}<span>${t("def.warn")}</span></p>
      <p class="hint" style="margin-top:6px">${t("def.tamper")}</p>
      <p class="hint" style="margin-top:4px">${t("def.reboot")}</p>
      <div class="section-title">${t("def.changes")}</div>
      <ul class="def-list">
        <li>${t("def.c1")}</li>
        <li>${t("def.c2")}</li>
        <li>${t("def.c3")}</li>
        <li>${t("def.c4")}</li>
      </ul>`}
    </div>
  `;
  root.querySelector("#defOpenSec").onclick = () => invoke("defender_open_security").catch(() => {});
  root.querySelector("#defToggle").onchange = async (e) => {
    const el = e.target;
    el.disabled = true;
    try {
      if (el.checked) {
        if (!await confirmAction(t("confirm.defender"))) {
          el.checked = false;
          el.disabled = false;
          return;
        }
        await call("defender_set", { disabled: true });
      } else {
        await call("defender_set", { disabled: false });
      }
    } catch {
      el.checked = !el.checked;
      views.defender(root);
      return;
    }
    toast(t("toast.applied"));
    // Service writes can take a moment through the SYSTEM helper — re-read
    // state after a short delay so the slider reflects reality.
    setTimeout(() => views.defender(root), 1200);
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
        <div class="hero-ico">${ico("bypass")}</div>
        <div><h3>${t("bp.title")}</h3><div class="hint">${t("bp.desc")}</div></div>
      </div></div>
      <div class="card">
        <h3>${t("bp.needTools")}</h3>
        <p class="hint" style="margin:8px 0 12px;line-height:1.6">${t("bp.installHint")}</p>
        <div class="toolbar" style="margin:0">
          <button class="btn primary" id="bpInstall">${ico("updates")}<span>${t("bp.download")}</span></button>
          <button class="btn" id="bpOpen">${ico("folder")}<span>${t("bp.openDir")}</span></button>
        </div>
        <p class="hint" id="bpLog" style="margin-top:10px;white-space:pre-wrap"></p>
      </div>`;
    root.querySelector("#bpInstall").onclick = async (e) => {
      const b = e.currentTarget;
      b.disabled = true;
      b.querySelector("span").textContent = t("bp.downloading");
      try {
        const log = await call("bypass_install");
        root.querySelector("#bpLog").textContent = log || "";
        toast(t("bp.installed"));
        views.bypass(root);
      } catch (err) {
        root.querySelector("#bpLog").textContent = String(err);
        b.disabled = false;
        b.querySelector("span").textContent = t("bp.download");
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
        <button class="btn primary sm" id="bpZStart" ${running || !s.strategies.length ? "disabled" : ""}>${ico("play")}<span>${t("dbg.start")}</span></button>
        <button class="btn danger sm" id="bpZStop" ${running ? "" : "disabled"}>${ico("stop")}<span>${t("dbg.stop")}</span></button>
      </div>
      ${!s.windivert ? `<p class="hint warn-line">${ico("warn")}<span>${t("bp.noWindivert")}</span></p>` : ""}
    </div>` : "";

  const dpiArgs = localStorage.getItem("wg.byedpi.args") || BYEDPI_DEFAULT_ARGS;
  const byedpiCard = s.byedpi ? `
    <div class="card">
      <h3>ByeDPI · ciadpi</h3>
      <p class="hint" style="margin:4px 0 10px">${t("bp.byedpiHint")}</p>
      <input class="search wide" id="bpArgs" value="${esc(dpiArgs)}" ${running ? "disabled" : ""}>
      <div class="toolbar" style="margin-top:10px;margin-bottom:0">
        <button class="btn primary sm" id="bpBStart" ${running ? "disabled" : ""}>${ico("play")}<span>${t("dbg.start")}</span></button>
        <button class="btn danger sm" id="bpBStop" ${running ? "" : "disabled"}>${ico("stop")}<span>${t("dbg.stop")}</span></button>
        <label class="checkline" style="padding:0"><input type="checkbox" id="bpProxy" ${s.proxy ? "checked" : ""}> ${t("bp.sysproxy")}</label>
      </div>
    </div>` : "";

  root.innerHTML = `
    <div class="hero"><div class="hero-left">
      <div class="hero-ico">${ico("bypass")}</div>
      <div><h3>${t("bp.title")}</h3><div class="hint">${t("bp.desc")}</div></div>
    </div>${enginePill}</div>
    <div class="bp-grid">${zapretCard}${byedpiCard}</div>
    <div class="card" style="margin-top:14px">
      <div class="toolbar" style="margin:0">
        <button class="btn sm" id="bpOpen">${ico("folder")}<span>${t("bp.openDir")}</span></button>
        <button class="btn sm" id="bpRe">${ico("refresh")}<span>${t("action.refresh")}</span></button>
        <button class="btn sm" id="bpUpdate">${ico("updates")}<span>${t("bp.reinstall")}</span></button>
      </div>
      <p class="hint mono" style="margin-top:8px">${esc(s.tools_dir)}</p>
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
    e.currentTarget.disabled = true;
    try { await call("bypass_install"); toast(t("bp.installed")); } catch {}
    views.bypass(root);
  };
};

// Protect = grouped tweaks with vector subtab icons
let curProtect = "privacy";
views.protect = async (root) => {
  const items = [
    { id: "privacy", ic: "lock", label: t("nav.privacy") },
    { id: "cleaner", ic: "broom", label: t("nav.cleaner") },
    { id: "autorun", ic: "rocket", label: t("nav.autorun") },
    { id: "updates", ic: "updates", label: t("nav.updates") },
    { id: "hosts", ic: "hosts", label: t("nav.hosts") },
    { id: "defender", ic: "shield", label: t("nav.defender") },
    { id: "bypass", ic: "bypass", label: t("nav.bypass") },
  ];
  root.innerHTML = `
    <div class="page-wrap">
      <div class="gw-subtabs">
        <div class="subtab-strip">
          ${items.map((i) => `<button class="sub ${i.id === curProtect ? "active" : ""}" data-p="${i.id}">${ico(i.ic)}<span>${i.label}</span></button>`).join("")}
        </div>
      </div>
      <div id="pBody"></div>
    </div>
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

// ---------- per-app notification mute (shared core store) ----------
const MUTED_APPS_KEY = "ft_muted_apps_v1"; // legacy localStorage key — migrated once
function normalizeAppPath(path) {
  return String(path || "").replace(/\//g, "\\").toLowerCase();
}
function normalizeMuteEntry(value) {
  const raw = String(value || "").trim();
  if (raw.toLowerCase().startsWith("proc:")) {
    const proc = raw.slice(5).trim().toLowerCase();
    return proc ? `proc:${proc}` : "";
  }
  // "System" is a pseudo-path used for the kernel process, never a real file —
  // canonicalise it to the proc: form so every list agrees on one key.
  if (/^system$/i.test(raw)) return "proc:system";
  return normalizeAppPath(raw);
}
function muteTargetForEvent(e) {
  if (!e) return "";
  const path = String(e.path || "").trim();
  if (path) return path;
  const proc = String(e.process || "").trim();
  return proc ? `proc:${proc}` : "";
}
function muteKeysForEvent(e) {
  if (!e) return [];
  return muteKeysFor(e.path, e.process);
}
function muteKeysFor(path, proc) {
  const keys = [];
  const p = String(path || "").trim();
  const pr = String(proc || "").trim();
  if (p) keys.push(normalizeAppPath(p));
  if (pr) keys.push(`proc:${pr.toLowerCase()}`);
  return keys;
}
function muteTargetFor(path, proc) {
  const p = String(path || "").trim();
  if (p) return p;
  const pr = String(proc || "").trim();
  return pr ? `proc:${pr}` : "";
}

// In-memory cache of the shared (core, machine-wide) mute list.
let mutedApps = [];
async function refreshMutedApps() {
  try { mutedApps = await invoke("muted_apps_list"); } catch {}
}
async function migrateMutedApps() {
  try {
    const legacy = JSON.parse(localStorage.getItem(MUTED_APPS_KEY) || "[]");
    if (Array.isArray(legacy) && legacy.length) {
      await invoke("mute_import", { entries: legacy.filter((x) => typeof x === "string") });
    }
  } catch {}
  localStorage.removeItem(MUTED_APPS_KEY);
  await refreshMutedApps();
}
function isMuted(path) {
  const key = normalizeMuteEntry(path);
  return !!key && mutedApps.some((p) => normalizeMuteEntry(p) === key);
}
function isMutedEvent(e) {
  const keys = muteKeysForEvent(e);
  return keys.length > 0 && mutedApps.some((p) => keys.includes(normalizeMuteEntry(p)));
}
function isMutedApp(path, proc) {
  const keys = muteKeysFor(path, proc);
  return keys.length > 0 && mutedApps.some((p) => keys.includes(normalizeMuteEntry(p)));
}
async function addMutedApp(path) {
  if (typeof path !== "string" || !path.trim()) return false;
  const ok = await invoke("mute_app", { entry: path.trim() }).catch(() => false);
  if (ok) await refreshMutedApps();
  return !!ok;
}
async function removeMutedApp(index) {
  if (index < 0 || index >= mutedApps.length) return;
  const entry = mutedApps[index];
  await invoke("unmute_app", { entry }).catch(() => {});
  await refreshMutedApps();
}
async function removeMutedEntry(entry) {
  await invoke("unmute_app", { entry }).catch(() => {});
  await refreshMutedApps();
}
// Toggle the mute state for one app identified by path/process.
// Returns true/false for the resulting state, null when nothing to mute.
async function toggleMuteApp(path, proc) {
  const keys = muteKeysFor(path, proc);
  if (!keys.length) return null;
  if (isMutedApp(path, proc)) {
    const hit = mutedApps.find((p) => keys.includes(normalizeMuteEntry(p)));
    if (hit) await removeMutedEntry(hit);
    else await removeMutedEntry(keys[0]);
    return false;
  }
  const target = muteTargetFor(path, proc);
  return (await addMutedApp(target)) ? true : null;
}
async function toggleMuteForEvent(e) {
  if (!e) return null;
  return toggleMuteApp(e.path, e.process);
}
function displayMutedEntry(item) {
  const raw = String(item || "");
  if (raw.toLowerCase().startsWith("proc:")) {
    return `${raw.slice(5)} (${t("settings.mutedProc")})`;
  }
  return raw;
}
function renderMutedAppsList() {
  const list = document.getElementById("mutedAppsList");
  if (!list) return;
  if (!mutedApps.length) {
    list.innerHTML = `<div class="hint muted-empty">${t("settings.mutedEmpty")}</div>`;
    return;
  }
  list.innerHTML = mutedApps.map((_, i) => `
    <div class="muted-app-row">
      <span class="muted-app-path"></span>
      <button class="btn mini" data-unmute="${i}">${t("settings.unmuteApp")}</button>
    </div>`).join("");
  list.querySelectorAll(".muted-app-path").forEach((el, i) => {
    el.textContent = displayMutedEntry(mutedApps[i]);
  });
}

// ---------- new-connection notifications ----------
async function osNotify(title, body, path = null) {
  return invoke("os_notify", { title, body, path, theme: currentTheme(), muteLabel: t("settings.muteApp") });
}
window.osNotify = osNotify;
function logNotifyFailure(err) {
  console.error("os_notify failed", err);
}

async function startNotifier() {
  setInterval(async () => {
    let popups = [];
    try { popups = await invoke("notif_poll"); } catch { return; }
    if (!popups.length) return;
    const describe = (e) => {
      const legacy = e.kind === "new_app" ? "notify.newApp" : e.kind === "new_connection" ? "notify.newConn" : null;
      const titleKey = legacy || "notify." + e.kind;
      const title = STRINGS[titleKey] ? t(titleKey) : t("notify.generic");
      const body = e.detail || (e.remote ? `${e.process} → ${e.remote}` : e.process);
      return { title, body, ev: e };
    };
    for (const p of popups) {
      if (p.kind === "digest") {
        const lines = p.apps.map(([name, n]) => `${name} ×${n}`);
        if (p.system) lines.push(`${t("notify.digestSystem")} ×${p.system}`);
        const body = lines.join("\n") || String(p.total);
        toast(`${t("notify.quietDigest")}: ${p.total}`, "ok", () => render("events"));
        osNotify(t("notify.quietDigest"), body, null).catch(logNotifyFailure);
      } else if (p.kind === "single") {
        const { title, body, ev } = describe(p.events[0]);
        toast(`${title}: ${body}`, "ok", () => openEventWeb(ev));
        osNotify(title, body, ev.path || null).catch(logNotifyFailure);
      } else {
        const shown = p.events;
        const first = describe(shown[0]);
        const rest = shown.length - 1;
        const body = first.body + (rest ? `
… +${rest}` : "");
        const firstPathKey = normalizeAppPath(shown[0].path);
        const sharedPath = shown[0].path && shown.every((e) => normalizeAppPath(e.path) === firstPathKey) ? shown[0].path : null;
        toast(`${t("notify.batch")}: ${shown.length}`, "ok", () => render("events"));
        osNotify(t("notify.batch"), body, sharedPath).catch(logNotifyFailure);
      }
    }
  }, 4000);
}

// ---------- boot ----------
async function boot() {
  initWeb({
    invoke,
    call,
    toast,
    t,
    esc,
    fmtBytes,
    iconTag,
    fillIcons,
    getIconUrl,
    fetchIcon,
    getLang: () => LANG,
    muteIs: (path, proc) => isMutedApp(path, proc),
    muteTarget: (path, proc) => muteTargetFor(path, proc),
    muteToggle: (path, proc) => toggleMuteApp(path, proc),
  });

  await loadLang(LANG);

  if (TAURI.event && TAURI.event.listen) {
    TAURI.event.listen("notification-muted", () => {
      refreshMutedApps().then(renderMutedAppsList);
    }).catch(() => {});
  }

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
  migrateMutedApps();
  startNotifier();
}

boot();
