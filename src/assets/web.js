// Interactive Connection Web ("Паутина соединений") overlay.
// Renders a live + historical orbital topology for any process/program with
// pan/zoom, animated traffic edges, country breakdown, synchronized inspector
// panel, and 1-click app / per-endpoint firewall blocking.

import { ico, flagSvg, flagShapes, countryName } from "./icons.js";

let deps = null;
let activeCleanup = null;

export function initWeb(d) {
  deps = d;
}

function fmtAgo(ts, lang) {
  if (!ts) return "—";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diff < 5) return lang === "ru" ? "сейчас" : "now";
  if (diff < 60) return lang === "ru" ? `${diff}с назад` : `${diff}s ago`;
  if (diff < 3600) return lang === "ru" ? `${Math.floor(diff / 60)}м назад` : `${Math.floor(diff / 60)}m ago`;
  const d = new Date(ts * 1000);
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function shortHost(host, ip) {
  const s = (host || "").replace(/^www\./, "").trim();
  if (!s) return ip;
  if (s.length <= 22) return s;
  const parts = s.split(".");
  if (parts.length >= 3) {
    const tail = parts.slice(-2).join(".");
    if (tail.length <= 20) return "…" + tail;
  }
  return s.slice(0, 21) + "…";
}

function copyText(text, toast, t) {
  if (!text) return;
  navigator.clipboard?.writeText(text).then(
    () => toast(t("toast.copied")),
    () => {}
  );
}

export async function openWeb(sel = {}) {
  if (!deps) return;
  const { invoke, call, toast, t, esc, fmtBytes, iconTag, fillIcons, getIconUrl, fetchIcon, getLang } = deps;

  if (activeCleanup) {
    activeCleanup();
    activeCleanup = null;
  }

  const req = {
    pid: sel.pid ? Number(sel.pid) : null,
    name: sel.name || null,
    path: sel.path || null,
  };
  let data = await invoke("proc_web", req).catch(() => null);
  if (!data) {
    toast(t("web.gone"), "warn");
    return;
  }

  const ov = document.createElement("div");
  ov.id = "webOverlay";
  ov.className = "web-overlay";
  document.body.appendChild(ov);

  const state = {
    filter: "all", // all | live | hist | blk
    cc: "",        // country filter
    search: "",
    selectedIp: sel.focusIp ? sel.focusIp.split(":")[0] : "",
    zoom: 1,
    panX: 0,
    panY: 0,
    dragging: false,
    dragStart: null,
  };

  if (!state.selectedIp && data.nodes.length) {
    state.selectedIp = data.nodes[0].ip;
  }

  const close = () => {
    if (activeCleanup) {
      activeCleanup();
      activeCleanup = null;
    }
  };

  const onKey = (e) => {
    if (e.key === "Escape") close();
  };
  window.addEventListener("keydown", onKey);

  let timer = null;
  activeCleanup = () => {
    window.removeEventListener("keydown", onKey);
    if (timer) clearInterval(timer);
    ov.remove();
  };

  const filteredNodes = () => {
    const q = state.search.trim().toLowerCase();
    return data.nodes.filter((n) => {
      if (state.filter === "live" && n.live_count === 0) return false;
      if (state.filter === "hist" && n.live_count > 0) return false;
      if (state.filter === "blk" && !n.blocked) return false;
      if (state.cc && n.cc !== state.cc) return false;
      if (q) {
        const hay = [
          n.ip,
          n.host,
          n.cc,
          countryName(n.cc, getLang()),
          ...n.services,
          ...n.sni,
          ...n.ports.map(String),
        ]
          .join(" ")
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  };

  const computeLayout = (nodes) => {
    const W = 760;
    const H = 560;
    const cx = W / 2;
    const cy = H / 2;
    const visible = nodes.slice(0, 26);
    const overflow = Math.max(0, nodes.length - visible.length);

    // Split live (inner ring) vs history/overflow (outer ring) cleanly
    const inner = [];
    const outer = [];
    visible.forEach((n) => {
      if (n.live_count > 0 && inner.length < 10) inner.push(n);
      else outer.push(n);
    });
    if (!inner.length && outer.length) {
      while (outer.length && inner.length < Math.min(8, outer.length)) {
        inner.push(outer.shift());
      }
    }

    const rInner = outer.length ? 146 : 182;
    const rOuter = 242;
    const placed = [];

    inner.forEach((n, i) => {
      const a = (i / Math.max(1, inner.length)) * Math.PI * 2 - Math.PI / 2;
      placed.push({ n, x: cx + rInner * Math.cos(a), y: cy + rInner * Math.sin(a), a, ring: 0 });
    });
    const outerTotal = outer.length + (overflow ? 1 : 0);
    const phase = inner.length ? Math.PI / Math.max(3, inner.length) : 0;
    outer.forEach((n, i) => {
      const a = (i / Math.max(1, outerTotal)) * Math.PI * 2 - Math.PI / 2 + phase;
      placed.push({ n, x: cx + rOuter * Math.cos(a), y: cy + rOuter * Math.sin(a), a, ring: 1 });
    });
    let morePos = null;
    if (overflow) {
      const a = ((outerTotal - 1) / Math.max(1, outerTotal)) * Math.PI * 2 - Math.PI / 2 + phase;
      morePos = { x: cx + rOuter * Math.cos(a), y: cy + rOuter * Math.sin(a), count: overflow };
    }
    return { W, H, cx, cy, rInner, rOuter, hasOuter: outerTotal > 0, placed, morePos };
  };

  const renderCanvas = (nodes) => {
    const stage = ov.querySelector("#webStage");
    if (!stage) return;
    const lang = getLang();
    const { W, H, cx, cy, rInner, rOuter, hasOuter, placed, morePos } = computeLayout(nodes);

    if (!placed.length) {
      stage.innerHTML = `
        <div class="web-empty">
          <div class="web-empty-ico">${ico("radar")}</div>
          <h4>${data.nodes.length ? t("web.noMatch") : t("web.noConns")}</h4>
          <p class="hint">${data.nodes.length ? t("web.noMatchHint") : t("web.noConnsHint")}</p>
        </div>`;
      return;
    }

    const edges = placed.map((p, idx) => {
      const { n, x, y } = p;
      const dx = x - cx;
      const dy = y - cy;
      const bend = (idx % 2 === 0 ? 1 : -1) * (p.ring === 0 ? 0.14 : 0.11);
      const qx = cx + dx * 0.5 - dy * bend;
      const qy = cy + dy * 0.5 + dx * bend;
      const d = `M ${cx} ${cy} Q ${qx.toFixed(1)} ${qy.toFixed(1)} ${x.toFixed(1)} ${y.toFixed(1)}`;
      const cls = n.blocked
        ? "blk"
        : n.state === "ESTABLISHED"
          ? n.direction === "in"
            ? "in"
            : "est"
          : n.live_count > 0
            ? "live"
            : "hist";
      const selCls = state.selectedIp === n.ip ? " sel" : "";
      const flow =
        !n.blocked && n.state === "ESTABLISHED"
          ? `<path d="${d}" class="web-flow ${n.direction === "in" ? "in" : "out"}" data-ep="${esc(n.ip)}"/>`
          : "";
      return `<path d="${d}" class="web-edge ${cls}${selCls}" data-ep="${esc(n.ip)}"/>${flow}`;
    });

    const nodeEls = placed.map((p) => {
      const { n, x, y, ring } = p;
      const r = ring === 0 ? 22 : 18.5;
      const cls = n.blocked
        ? "blk"
        : n.state === "ESTABLISHED"
          ? n.direction === "in"
            ? "in"
            : "est"
          : n.live_count > 0
            ? "live"
            : "hist";
      const selCls = state.selectedIp === n.ip ? " sel" : "";
      const lbl = shortHost(n.host || n.sni[0], n.ip);
      const sub = n.services[0]
        ? `${n.services[0]}${n.ports[0] ? " :" + n.ports[0] : ""}`
        : n.ports[0]
          ? `:${n.ports[0]}`
          : n.cc || "";
      const innerGraphic = n.cc
        ? `<g transform="translate(-10,-7)" clip-path="url(#webFlagClip)">${flagShapes(n.cc)}</g><rect x="-10" y="-7" width="20" height="14" rx="2.6" fill="none" stroke="rgba(255,255,255,0.28)" stroke-width="0.7"/>`
        : `<circle r="5" fill="none" stroke="currentColor" stroke-width="1.5" opacity=".75"/>`;
      const badge = n.blocked
        ? `<g transform="translate(${(r * 0.72).toFixed(1)},${(-r * 0.72).toFixed(1)})"><circle r="7.5" fill="var(--danger)"/><path d="M-3 -3L3 3M3 -3L-3 3" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/></g>`
        : n.live_count > 1
          ? `<g transform="translate(${(r * 0.74).toFixed(1)},${(-r * 0.74).toFixed(1)})"><circle r="8.2" fill="var(--accent)"/><text y="3.2" font-size="8.5" font-weight="700" fill="#091020" text-anchor="middle">${n.live_count > 9 ? "9+" : n.live_count}</text></g>`
          : "";
      const tip = `${n.ip}${n.host ? " · " + n.host : ""}${n.cc ? " · " + countryName(n.cc, lang) : ""}`;
      return `
        <g class="web-node ${cls}${selCls}" data-ep="${esc(n.ip)}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})">
          <title>${esc(tip)}</title>
          <circle class="web-halo" r="${r + 7}"/>
          <circle class="web-core" r="${r}"/>
          ${innerGraphic}
          ${badge}
          <text class="web-lbl" y="${r + 14}">${esc(lbl)}</text>
          ${sub ? `<text class="web-sub" y="${r + 25}">${esc(sub)}</text>` : ""}
        </g>`;
    });

    const moreEl = morePos
      ? `<g class="web-node more" transform="translate(${morePos.x.toFixed(1)},${morePos.y.toFixed(1)})">
           <circle class="web-core" r="18"/>
           <text class="web-more-t" y="4">+${morePos.count}</text>
         </g>`
      : "";

    const hubCls = data.block_out ? "blk" : data.established > 0 ? "est" : "idle";
    const appIconUrl = data.path ? getIconUrl(data.path) : null;
    const hubInner = appIconUrl
      ? `<image href="${appIconUrl}" x="-18" y="-18" width="36" height="36" clip-path="url(#webHubClip)"/>`
      : `<text class="web-hub-ltr" y="7">${esc((data.name || "?").charAt(0).toUpperCase())}</text>`;

    stage.innerHTML = `
      <svg viewBox="0 0 ${W} ${H}" class="web-svg" id="webSvg">
        <defs>
          <clipPath id="webFlagClip"><rect x="0" y="0" width="20" height="14" rx="2.6"/></clipPath>
          <clipPath id="webHubClip"><rect x="-18" y="-18" width="36" height="36" rx="9"/></clipPath>
          <radialGradient id="webAura" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stop-color="${data.block_out ? "rgba(255,93,108,0.22)" : "rgba(91,140,255,0.20)"}"/>
            <stop offset="100%" stop-color="rgba(91,140,255,0)"/>
          </radialGradient>
        </defs>
        <g id="webWorld" transform="translate(${state.panX},${state.panY}) translate(${cx},${cy}) scale(${state.zoom}) translate(${-cx},${-cy})">
          <circle cx="${cx}" cy="${cy}" r="${rInner}" class="web-orbit"/>
          ${hasOuter ? `<circle cx="${cx}" cy="${cy}" r="${rOuter}" class="web-orbit outer"/>` : ""}
          <circle cx="${cx}" cy="${cy}" r="74" fill="url(#webAura)"/>
          <g class="web-edges">${edges.join("")}</g>
          <g class="web-nodes">${nodeEls.join("")}${moreEl}</g>
          <g class="web-hub ${hubCls}" transform="translate(${cx},${cy})">
            ${data.running && data.established > 0 && !data.block_out ? '<circle class="web-pulse" r="34"/>' : ""}
            <circle class="web-hub-ring" r="34"/>
            <circle class="web-hub-bg" r="28"/>
            ${hubInner}
            <text class="web-hub-name" y="48">${esc(data.name.slice(0, 24))}</text>
            <text class="web-hub-meta" y="61">${data.established} ${t("web.est")} · ${data.nodes.length} ${t("web.hosts")}</text>
          </g>
        </g>
      </svg>`;

    const svg = stage.querySelector("#webSvg");
    const world = stage.querySelector("#webWorld");
    const applyTransform = () => {
      if (world) {
        world.setAttribute(
          "transform",
          `translate(${state.panX.toFixed(1)},${state.panY.toFixed(1)}) translate(${cx},${cy}) scale(${state.zoom.toFixed(3)}) translate(${-cx},${-cy})`
        );
      }
    };

    const setHover = (ip) => {
      svg.classList.toggle("has-hover", !!ip);
      svg.querySelectorAll("[data-ep]").forEach((el) => {
        el.classList.toggle("hl", ip && el.dataset.ep === ip);
      });
      ov.querySelectorAll(".web-row[data-ep]").forEach((r) => {
        r.classList.toggle("hl", ip && r.dataset.ep === ip);
      });
    };

    svg.querySelectorAll(".web-node[data-ep]").forEach((el) => {
      const ip = el.dataset.ep;
      el.onmouseenter = () => setHover(ip);
      el.onmouseleave = () => setHover("");
      el.onclick = (e) => {
        e.stopPropagation();
        state.selectedIp = ip;
        updateSelection();
      };
    });

    svg.onwheel = (e) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.12 : 0.89;
      state.zoom = Math.max(0.55, Math.min(2.4, state.zoom * factor));
      applyTransform();
    };
    svg.onmousedown = (e) => {
      if (e.target.closest(".web-node")) return;
      state.dragging = true;
      state.dragStart = { x: e.clientX - state.panX, y: e.clientY - state.panY };
      svg.classList.add("grabbing");
    };
    const onMove = (e) => {
      if (!state.dragging || !state.dragStart) return;
      state.panX = e.clientX - state.dragStart.x;
      state.panY = e.clientY - state.dragStart.y;
      applyTransform();
    };
    const onUp = () => {
      if (!state.dragging) return;
      state.dragging = false;
      svg.classList.remove("grabbing");
    };
    svg.onmousemove = onMove;
    svg.onmouseup = onUp;
    svg.onmouseleave = onUp;
    svg.ondblclick = () => {
      state.zoom = 1;
      state.panX = 0;
      state.panY = 0;
      applyTransform();
    };
  };

  const renderInspector = (nodes) => {
    const detailEl = ov.querySelector("#webDetail");
    const listEl = ov.querySelector("#webList");
    if (!detailEl || !listEl) return;
    const lang = getLang();

    const selNode =
      data.nodes.find((n) => n.ip === state.selectedIp) ||
      nodes[0] ||
      null;
    if (selNode && !state.selectedIp) state.selectedIp = selNode.ip;

    if (selNode) {
      const cName = selNode.cc ? countryName(selNode.cc, lang) : t("web.unknownCountry");
      const dirKey = selNode.direction === "in" ? "web.in" : selNode.direction === "both" ? "web.both" : "web.out";
      const stateBadge = selNode.blocked
        ? `<span class="pill err">${t("mon.blocked")}</span>`
        : selNode.state === "ESTABLISHED"
          ? `<span class="pill est">ESTABLISHED</span>`
          : selNode.live_count > 0
            ? `<span class="pill lis">${esc(selNode.state)}</span>`
            : `<span class="pill">${t("web.history")}</span>`;

      const sniHtml = selNode.sni.length
        ? `<div class="web-sni">${selNode.sni.map((s) => `<span class="tag svc" title="${esc(s)}">${esc(s)}</span>`).join("")}</div>`
        : "";
      const portsStr = selNode.ports.length
        ? selNode.ports.slice(0, 6).map((p) => `:${p}`).join(", ") + (selNode.ports.length > 6 ? "…" : "")
        : "—";

      detailEl.innerHTML = `
        <div class="web-card">
          <div class="web-card-top">
            <div class="web-card-id">
              <div class="web-card-ip">
                ${selNode.cc ? flagSvg(selNode.cc, lang, false) : ""}
                <b class="mono">${esc(selNode.ip)}</b>
                <button class="icon-btn xs" id="webCopyIp" title="${t("action.copy")}">${ico("copy")}</button>
              </div>
              <div class="web-card-host" title="${esc(selNode.host || cName)}">${esc(selNode.host || cName)}</div>
            </div>
            ${stateBadge}
          </div>
          <div class="web-kv">
            <div><span>${t("web.country")}</span><b>${esc(cName)}${selNode.cc && selNode.cc !== "LAN" ? ` (${selNode.cc})` : ""}</b></div>
            <div><span>${t("web.ports")}</span><b class="mono">${esc(portsStr)}${selNode.services.length ? ` · ${esc(selNode.services.join(", "))}` : ""}</b></div>
            <div><span>${t("web.dir")}</span><b>${t(dirKey)} · ${esc(selNode.protos.join("/") || "TCP")}</b></div>
            <div><span>${t("web.activity")}</span><b>${selNode.live_count} ${t("web.liveShort")} · ${selNode.hist_count} ${t("web.histShort")}${selNode.bytes ? ` · ${fmtBytes(selNode.bytes)}` : ""}</b></div>
            <div><span>${t("web.lastSeen")}</span><b>${fmtAgo(selNode.last_ts, lang)}</b></div>
          </div>
          ${sniHtml}
          <div class="web-card-acts">
            <button class="btn sm ${selNode.blocked ? "primary" : "danger"} wide-btn" id="webSelBlock" ${data.path ? "" : "disabled"}>
              ${ico(selNode.blocked ? "shieldCheck" : "ban")}
              <span>${selNode.blocked ? t("web.unblockEp") : t("web.blockEp")}</span>
            </button>
          </div>
        </div>`;

      detailEl.querySelector("#webCopyIp").onclick = () => copyText(selNode.ip, toast, t);
      detailEl.querySelector("#webSelBlock").onclick = () => toggleEndpoint(selNode);
    } else {
      detailEl.innerHTML = "";
    }

    if (!nodes.length) {
      listEl.innerHTML = `<div class="empty sm">${t("web.noMatch")}</div>`;
      return;
    }

    listEl.innerHTML = nodes
      .map((n) => {
        const active = n.ip === state.selectedIp;
        const dotCls = n.blocked ? "blk" : n.state === "ESTABLISHED" ? "est" : n.live_count > 0 ? "lis" : "hist";
        const hostText = n.host || n.sni[0] || countryName(n.cc, lang) || "";
        const portText = n.services[0] || (n.ports[0] ? `:${n.ports[0]}` : "");
        const clsKeys = { telemetry: "tel.connBadge", ads: "tel.adsBadge", trackers: "tel.trackersBadge", aggressive: "tel.aggrBadge" };
        const clsTag = n.cls && clsKeys[n.cls] ? `<span class="tag tel">${t(clsKeys[n.cls])}</span>` : "";
        return `
          <div class="web-row ${active ? "on" : ""} ${n.blocked ? "is-blk" : ""}" data-ep="${esc(n.ip)}">
            <span class="web-dot ${dotCls}"></span>
            <span class="web-row-flag">${n.cc ? flagSvg(n.cc, lang, false) : ico("hosts", "sm-ico")}</span>
            <div class="web-row-main">
              <div class="web-row-ip mono">${esc(n.ip)}${portText ? `<span class="web-row-port">${esc(portText)}</span>` : ""}</div>
              ${hostText ? `<div class="web-row-host" title="${esc(hostText)}">${esc(hostText)}</div>` : ""}
            </div>
            ${clsTag}
            ${n.live_count > 0 ? `<span class="tag est">${n.live_count}</span>` : ""}
            <button class="icon-btn xs ${n.blocked ? "is-blk" : "danger-ico"}" data-epblk="${esc(n.ip)}" title="${n.blocked ? t("action.unblock") : t("web.blockEp")}" ${data.path ? "" : "disabled"}>
              ${ico(n.blocked ? "shieldCheck" : "ban")}
            </button>
          </div>`;
      })
      .join("");

    listEl.querySelectorAll(".web-row[data-ep]").forEach((row) => {
      const ip = row.dataset.ep;
      row.onclick = (e) => {
        if (e.target.closest("[data-epblk]")) return;
        state.selectedIp = ip;
        updateSelection();
      };
      row.onmouseenter = () => {
        const svg = ov.querySelector("#webSvg");
        if (!svg) return;
        svg.classList.add("has-hover");
        svg.querySelectorAll("[data-ep]").forEach((el) => el.classList.toggle("hl", el.dataset.ep === ip));
      };
      row.onmouseleave = () => {
        const svg = ov.querySelector("#webSvg");
        if (!svg) return;
        svg.classList.remove("has-hover");
        svg.querySelectorAll("[data-ep].hl").forEach((el) => el.classList.remove("hl"));
      };
    });
    listEl.querySelectorAll("[data-epblk]").forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const node = data.nodes.find((n) => n.ip === btn.dataset.epblk);
        if (node) toggleEndpoint(node);
      };
    });
  };

  const updateSelection = () => {
    const nodes = filteredNodes();
    ov.querySelectorAll(".web-node[data-ep], .web-edge[data-ep]").forEach((el) => {
      el.classList.toggle("sel", el.dataset.ep === state.selectedIp);
    });
    renderInspector(nodes);
  };

  const toggleEndpoint = async (node) => {
    if (!data.path) return;
    if (node.blocked) {
      await call("firewall_unblock", { path: data.path, direction: "out", remote: node.ip });
      toast(t("toast.reverted"));
    } else {
      await call("firewall_block", { path: data.path, direction: "out", remote: node.ip });
      toast(t("toast.applied"));
    }
    await reloadData();
  };

  const renderCountryChips = () => {
    const wrap = ov.querySelector("#webCountries");
    if (!wrap) return;
    const lang = getLang();
    const counts = new Map();
    data.nodes.forEach((n) => {
      if (!n.cc) return;
      counts.set(n.cc, (counts.get(n.cc) || 0) + 1);
    });
    const top = [...counts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 6);
    if (!top.length) {
      wrap.innerHTML = "";
      return;
    }
    wrap.innerHTML = top
      .map(
        ([cc, cnt]) => `
        <button class="web-cc-chip ${state.cc === cc ? "on" : ""}" data-cc="${cc}" title="${esc(countryName(cc, lang))}">
          ${flagSvg(cc, lang, false)}<span>${cc}</span><i>${cnt}</i>
        </button>`
      )
      .join("");
    wrap.querySelectorAll("[data-cc]").forEach((b) => {
      b.onclick = () => {
        state.cc = state.cc === b.dataset.cc ? "" : b.dataset.cc;
        renderDynamic();
      };
    });
  };

  const renderDynamic = () => {
    const liveCnt = data.nodes.filter((n) => n.live_count > 0).length;
    const histCnt = data.nodes.filter((n) => n.live_count === 0).length;
    const blkCnt = data.nodes.filter((n) => n.blocked).length;

    const tabs = ov.querySelector("#webFilters");
    if (tabs) {
      const items = [
        ["all", t("ev.f.all"), data.nodes.length],
        ["live", t("web.f.live"), liveCnt],
        ["hist", t("web.f.hist"), histCnt],
        ["blk", t("web.f.blk"), blkCnt],
      ];
      tabs.innerHTML = items
        .map(
          ([k, lbl, c]) =>
            `<button class="web-fchip ${state.filter === k ? "on" : ""}" data-wf="${k}">${lbl} <i>${c}</i></button>`
        )
        .join("");
      tabs.querySelectorAll("[data-wf]").forEach((b) => {
        b.onclick = () => {
          state.filter = b.dataset.wf;
          renderDynamic();
        };
      });
    }

    renderCountryChips();
    const nodes = filteredNodes();
    renderCanvas(nodes);
    renderInspector(nodes);
  };

  const renderShell = () => {
    const pidLabel = data.pids.length
      ? `PID ${data.pids.slice(0, 3).join(", ")}${data.pids.length > 3 ? ` +${data.pids.length - 3}` : ""}`
      : t("web.notRunning");
    const metaSub = [data.publisher, data.desc].filter(Boolean).join(" · ");
    const listenersHtml = data.listeners.length
      ? `<div class="web-lis-bar">
           <span class="web-lis-lbl">${ico("listen")} ${t("web.listeningPorts")} (${data.listeners.length}):</span>
           <div class="web-lis-tags">${data.listeners
             .slice(0, 10)
             .map((l) => `<span class="pill lis mono">${esc(l.proto)} ${esc(l.local)}${l.service ? " · " + esc(l.service) : ""}</span>`)
             .join("")}</div>
         </div>`
      : "";

    ov.innerHTML = `
      <div class="web-modal">
        <header class="web-head">
          <div class="web-head-id">
            <div class="web-head-ico">${iconTag(data.path, data.name)}</div>
            <div class="web-title">
              <div class="web-title-row">
                <b>${esc(data.name)}</b>
                <span class="pill ${data.running ? "run" : ""}">${data.running ? t("web.running") : t("web.offline")}</span>
                <span class="pill mono">${esc(pidLabel)}</span>
                ${data.block_out ? `<span class="pill err">${t("mon.blocked")}</span>` : ""}
              </div>
              ${metaSub ? `<div class="web-meta-sub">${ico("building")} <span>${esc(metaSub)}</span></div>` : ""}
              ${data.path ? `<button class="web-path-btn mono" id="webCopyPath" title="${t("action.copy")}">${esc(data.path)}</button>` : ""}
            </div>
          </div>
          <div class="web-head-acts">
            <button class="btn sm ${data.block_out ? "primary" : "danger"}" id="webBlockOut" ${data.path ? "" : "disabled"}>
              ${ico(data.block_out ? "shieldCheck" : "ban")}
              <span>${data.block_out ? t("web.unblockOut") : t("web.blockOut")}</span>
            </button>
            <button class="btn sm ${data.block_in ? "primary" : "danger"}" id="webBlockIn" ${data.path ? "" : "disabled"}>
              ${ico(data.block_in ? "shieldCheck" : "shieldOff")}
              <span>${data.block_in ? t("web.unblockIn") : t("web.blockIn")}</span>
            </button>
            ${deps.muteIs && deps.muteTarget && deps.muteTarget(data.path, data.name) ? `<button class="icon-btn web-mute ${deps.muteIs(data.path, data.name) ? "on" : ""}" id="webMute" title="${esc(deps.muteIs(data.path, data.name) ? t("ev.unmuteApp") : t("ev.muteApp"))}">${ico(deps.muteIs(data.path, data.name) ? "bell" : "bellOff")}</button>` : ""}
            <button class="icon-btn" id="webClose" title="${t("action.close")}">${ico("close")}</button>
          </div>
        </header>

        <div class="web-body">
          <div class="web-canvas-pane">
            <div class="web-overlay-top">
              <div class="web-filters" id="webFilters"></div>
              <div class="web-countries" id="webCountries"></div>
            </div>
            <div class="web-stage" id="webStage"></div>
            <div class="web-canvas-ctrl">
              <div class="web-legend">
                <span><i class="wl est"></i>${t("web.leg.out")}</span>
                <span><i class="wl in"></i>${t("web.leg.in")}</span>
                <span><i class="wl hist"></i>${t("web.leg.hist")}</span>
                <span><i class="wl blk"></i>${t("web.leg.blk")}</span>
              </div>
              <div class="web-zoom-btns">
                <button class="icon-btn xs" id="webZoomIn" title="${t("web.zoomIn")}">${ico("zoomIn")}</button>
                <button class="icon-btn xs" id="webZoomOut" title="${t("web.zoomOut")}">${ico("zoomOut")}</button>
                <button class="icon-btn xs" id="webResetView" title="${t("web.resetView")}">${ico("center")}</button>
              </div>
            </div>
          </div>

          <aside class="web-side">
            <div id="webDetail"></div>
            <div class="web-side-search">
              <span class="search-ico">${ico("search")}</span>
              <input class="search" id="webQ" placeholder="${t("web.search")}" value="${esc(state.search)}">
            </div>
            <div class="web-list" id="webList"></div>
          </aside>
        </div>

        ${listenersHtml}
      </div>`;

    fillIcons(ov);
    ov.onclick = (e) => { if (e.target === ov) close(); };
    ov.querySelector("#webClose").onclick = close;
    const muteBtn = ov.querySelector("#webMute");
    if (muteBtn && deps.muteToggle) {
      muteBtn.onclick = async () => {
        const st = await deps.muteToggle(data.path, data.name);
        if (st === null) return;
        toast(t(st ? "ev.mutedApp" : "ev.unmutedApp").replace("%s", data.name));
        muteBtn.classList.toggle("on", st);
        muteBtn.innerHTML = ico(st ? "bell" : "bellOff");
        muteBtn.title = st ? t("ev.unmuteApp") : t("ev.muteApp");
      };
    }
    const cp = ov.querySelector("#webCopyPath");
    if (cp) cp.onclick = () => copyText(data.path, toast, t);

    ov.querySelector("#webBlockOut").onclick = async () => {
      if (!data.path) return;
      if (data.block_out) await call("firewall_unblock", { path: data.path, direction: "out" });
      else await call("firewall_block", { path: data.path, direction: "out" });
      toast(t("toast.applied"));
      await reloadData(true);
    };
    ov.querySelector("#webBlockIn").onclick = async () => {
      if (!data.path) return;
      if (data.block_in) await call("firewall_unblock", { path: data.path, direction: "in" });
      else await call("firewall_block", { path: data.path, direction: "in" });
      toast(t("toast.applied"));
      await reloadData(true);
    };
    ov.querySelector("#webZoomIn").onclick = () => {
      state.zoom = Math.min(2.4, state.zoom * 1.18);
      renderCanvas(filteredNodes());
    };
    ov.querySelector("#webZoomOut").onclick = () => {
      state.zoom = Math.max(0.55, state.zoom * 0.84);
      renderCanvas(filteredNodes());
    };
    ov.querySelector("#webResetView").onclick = () => {
      state.zoom = 1;
      state.panX = 0;
      state.panY = 0;
      renderCanvas(filteredNodes());
    };
    const q = ov.querySelector("#webQ");
    q.oninput = () => {
      state.search = q.value;
      renderDynamic();
    };

    renderDynamic();
  };

  let lastSig = JSON.stringify(data);
  const reloadData = async (forceShell = false) => {
    const fresh = await invoke("proc_web", req).catch(() => null);
    if (!fresh) return;
    const sig = JSON.stringify(fresh);
    if (sig === lastSig && !forceShell) return;
    const headChanged =
      fresh.block_out !== data.block_out ||
      fresh.block_in !== data.block_in ||
      fresh.running !== data.running ||
      fresh.listeners.length !== data.listeners.length;
    data = fresh;
    lastSig = sig;
    if (forceShell || headChanged) renderShell();
    else renderDynamic();
  };

  renderShell();
  if (data.path && !getIconUrl(data.path) && fetchIcon) {
    fetchIcon(data.path).then((url) => {
      if (url && document.getElementById("webOverlay") === ov) {
        renderCanvas(filteredNodes());
      }
    });
  }
  timer = setInterval(() => {
    if (!document.hidden && !state.dragging) reloadData(false);
  }, 3000);
}
