// Unified vector icon system & offline SVG country flags for FreekTweak.
// Windows Segoe UI Emoji lacks country flag glyphs, so all flags are rendered
// as crisp inline vector SVGs backed by the embedded IPv4 GeoIP database.

const PATHS = {
  activity: '<path d="M3 12h3.6l2.7-6.5 4.4 13 3.1-6.5H21"/>',
  apps: '<rect x="3.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.8"/>',
  monitor: '<circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M18.4 5.6l-2.1 2.1M7.7 16.3l-2.1 2.1"/>',
  devices: '<rect x="3" y="14" width="18" height="6" rx="2"/><circle cx="7" cy="17" r="1" fill="currentColor" stroke="none"/><circle cx="11" cy="17" r="1" fill="currentColor" stroke="none"/><path d="M8 14v-3a4 4 0 0 1 8 0v3"/><path d="M9.5 7.5a3.5 3.5 0 0 1 5 0"/>',
  chart: '<path d="M4 19.5h16"/><rect x="5.5" y="11" width="3" height="6" rx="1"/><rect x="10.5" y="6.5" width="3" height="10.5" rx="1"/><rect x="15.5" y="9" width="3" height="8" rx="1"/>',
  web: '<circle cx="12" cy="12" r="3.2"/><circle cx="5" cy="6.5" r="2"/><circle cx="19" cy="6.5" r="2"/><circle cx="5" cy="17.5" r="2"/><circle cx="19" cy="17.5" r="2"/><path d="M9.4 10L6.6 7.8M14.6 10l2.8-2.2M9.4 14l-2.8 2.2M14.6 14l2.8 2.2"/>',
  shield: '<path d="M12 3l7.5 2.7v5.4c0 4.6-3.1 8.1-7.5 10.9C7.6 19.2 4.5 15.7 4.5 11.1V5.7L12 3z"/>',
  shieldCheck: '<path d="M12 3l7.5 2.7v5.4c0 4.6-3.1 8.1-7.5 10.9C7.6 19.2 4.5 15.7 4.5 11.1V5.7L12 3z"/><path d="M9 12.2l2.1 2.1 4.2-4.4"/>',
  shieldOff: '<path d="M12 3l7.5 2.7v5.4c0 4.6-3.1 8.1-7.5 10.9C7.6 19.2 4.5 15.7 4.5 11.1V5.7L12 3z"/><path d="M9.2 9.2l5.6 5.6M14.8 9.2l-5.6 5.6"/>',
  ban: '<circle cx="12" cy="12" r="8.5"/><path d="M6.1 6.1l11.8 11.8"/>',
  flame: '<path d="M12.5 3.2c.4 3.1-1.8 4.8-3.1 6.4-1.6 1.9-1.9 4.5-.6 6.6 1.2 2 3.8 2.9 6 2.1 2.6-.9 4.2-3.7 3.5-6.5-.4-1.7-1.5-3.2-2.6-4.2-.2 1.5-1.1 2.5-2.1 2.8.4-2.4-.1-5.1-1.1-7.2z"/>',
  lock: '<rect x="5" y="11" width="14" height="9.5" rx="2.2"/><path d="M8 11V7.8a4 4 0 0 1 8 0V11"/><circle cx="12" cy="15.8" r="1.3" fill="currentColor" stroke="none"/>',
  broom: '<path d="M14.5 4.5l5 5"/><path d="M11 8l5 5-4.5 6.5a2 2 0 0 1-2.9.3L4.2 15.4a2 2 0 0 1 .3-2.9L11 8z"/><path d="M7 17l2.2-2.2"/>',
  rocket: '<path d="M4.5 16.5c-1.5 1.3-2 4-2 4s2.7-.5 4-2c.8-.9.8-2.1 0-2.9-.8-.8-2-.8-2.9.9z"/><path d="M12 15l-3-3c1.8-3.7 4.7-6.6 9.5-7.5-.9 4.8-3.8 7.7-7.5 9.5z"/><path d="M9 12H5l-1.5 3L7 16.5M12 15v4l3 1.5L16.5 17"/>',
  updates: '<path d="M20 11a8 8 0 0 0-14.5-4.6L4 8"/><polyline points="4 3.5 4 8 8.5 8"/><path d="M4 13a8 8 0 0 0 14.5 4.6L20 16"/><polyline points="20 20.5 20 16 15.5 16"/>',
  hosts: '<circle cx="12" cy="12" r="8.5"/><path d="M3.6 12h16.8"/><path d="M12 3.5c2.4 2.4 3.7 5.4 3.7 8.5s-1.3 6.1-3.7 8.5c-2.4-2.4-3.7-5.4-3.7-8.5s1.3-6.1 3.7-8.5z"/>',
  bypass: '<path d="M13 3L4.5 13.5h6.5L10 21l9.5-10.5H13L13 3z"/>',
  radar: '<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="4.5"/><path d="M12 12l6-6"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/>',
  history: '<path d="M3.5 12a8.5 8.5 0 1 0 2.5-6L3.5 8"/><polyline points="3.5 3.5 3.5 8 8 8"/><path d="M12 7.8v4.4l3 1.8"/>',
  settings: '<line x1="4.5" y1="7" x2="19.5" y2="7"/><circle cx="9" cy="7" r="2.1"/><line x1="4.5" y1="12" x2="19.5" y2="12"/><circle cx="15" cy="12" r="2.1"/><line x1="4.5" y1="17" x2="19.5" y2="17"/><circle cx="10.5" cy="17" r="2.1"/>',
  search: '<circle cx="11" cy="11" r="6.8"/><path d="M16.2 16.2L20 20"/>',
  refresh: '<path d="M20 11a8 8 0 1 0 2 5.3"/><polyline points="20 4 20 11 13 11"/>',
  trash: '<path d="M4.5 7h15"/><path d="M9.5 7V4.8c0-.7.6-1.3 1.3-1.3h2.4c.7 0 1.3.6 1.3 1.3V7"/><path d="M6.8 7l.9 12a1.8 1.8 0 0 0 1.8 1.6h5a1.8 1.8 0 0 0 1.8-1.6l.9-12"/>',
  close: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  copy: '<rect x="9" y="9" width="10.5" height="10.5" rx="2"/><path d="M15 9V6.5a2 2 0 0 0-2-2H6.5a2 2 0 0 0-2 2V13a2 2 0 0 0 2 2H9"/>',
  folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V7.5z"/>',
  check: '<polyline points="5 12.5 9.8 17.2 19 7.5"/>',
  warn: '<path d="M10.3 4.4L2.9 17.2a2 2 0 0 0 1.7 3h14.8a2 2 0 0 0 1.7-3L13.7 4.4a2 2 0 0 0-3.4 0z"/><line x1="12" y1="9.5" x2="12" y2="13.5"/><circle cx="12" cy="16.8" r="1" fill="currentColor" stroke="none"/>',
  arrowUp: '<path d="M12 19V5"/><polyline points="6.5 10.5 12 5 17.5 10.5"/>',
  arrowDown: '<path d="M12 5v14"/><polyline points="6.5 13.5 12 19 17.5 13.5"/>',
  arrowBoth: '<path d="M7.5 4.5v15"/><polyline points="4 8 7.5 4.5 11 8"/><path d="M16.5 19.5v-15"/><polyline points="13 16 16.5 19.5 20 16"/>',
  listen: '<circle cx="12" cy="12" r="2.6"/><path d="M7.5 7.5a6.4 6.4 0 0 0 0 9M16.5 7.5a6.4 6.4 0 0 1 0 9"/>',
  chevRight: '<polyline points="9 6 15 12 9 18"/>',
  chevDown: '<polyline points="6 9 12 15 18 9"/>',
  building: '<rect x="5" y="3.5" width="14" height="17" rx="1.8"/><path d="M9 7.5h2M13 7.5h2M9 11.5h2M13 11.5h2M10 20.5v-4h4v4"/>',
  zoomIn: '<circle cx="11" cy="11" r="6.8"/><path d="M16.2 16.2L20 20M11 8v6M8 11h6"/>',
  zoomOut: '<circle cx="11" cy="11" r="6.8"/><path d="M16.2 16.2L20 20M8 11h6"/>',
  center: '<path d="M4 9V5h4M20 9V5h-4M4 15v4h4M20 15v4h-4"/><circle cx="12" cy="12" r="2.2"/>',
  play: '<polygon points="6.5 4.8 19 12 6.5 19.2" fill="currentColor" stroke="none"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" stroke="none"/>',
  appFallback: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M8.5 9.5l3 2.5-3 2.5M12.5 14.5h3"/>',
  bell: '<path d="M18 8.2a6 6 0 0 0-12 0c0 6.8-2.7 8.8-2.7 8.8h17.4S18 15 18 8.2"/><path d="M13.8 20.2a2 2 0 0 1-3.6 0"/>',
  bellOff: '<path d="M18 8.2a6 6 0 0 0-9.8-4.6M8.2 5.4A6 6 0 0 0 6 8.2c0 6.8-2.7 8.8-2.7 8.8h13.2"/><path d="M18 12.5c.3 2.3 1.4 3.7 2.7 4.5"/><path d="M13.8 20.2a2 2 0 0 1-3.6 0"/><path d="M4 4l16 16"/>',
};

export function ico(name, cls = "") {
  const body = PATHS[name] || PATHS.monitor;
  return `<svg class="ui-ico ${cls}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}

// ---------- Country Flag Vector Engine (20x14 viewBox) -----------------------

const H3 = (a, b, c) =>
  `<rect width="20" height="4.7" fill="${a}"/><rect y="4.65" width="20" height="4.7" fill="${b}"/><rect y="9.3" width="20" height="4.7" fill="${c}"/>`;
const H2 = (a, b) =>
  `<rect width="20" height="7" fill="${a}"/><rect y="7" width="20" height="7" fill="${b}"/>`;
const V3 = (a, b, c) =>
  `<rect width="6.7" height="14" fill="${a}"/><rect x="6.65" width="6.7" height="14" fill="${b}"/><rect x="13.3" width="6.7" height="14" fill="${c}"/>`;
const NORDIC = (bg, cross, inner) =>
  `<rect width="20" height="14" fill="${bg}"/>` +
  `<rect x="5.5" width="${inner ? 3.2 : 2.6}" height="14" fill="${cross}"/><rect y="5.4" width="20" height="${inner ? 3.2 : 2.6}" fill="${cross}"/>` +
  (inner ? `<rect x="6.3" width="1.6" height="14" fill="${inner}"/><rect y="6.2" width="20" height="1.6" fill="${inner}"/>` : "");

const FLAGS = {
  // Major global / Europe / CIS / Asia / Americas
  RU: () => H3("#ffffff", "#1c57c9", "#e03131"),
  DE: () => H3("#181a1f", "#dd2c2c", "#f5c400"),
  NL: () => H3("#c81e2b", "#ffffff", "#1d4b9b"),
  LU: () => H3("#ed2939", "#ffffff", "#00a1de"),
  AT: () => H3("#ed2939", "#ffffff", "#ed2939"),
  HU: () => H3("#ce2939", "#ffffff", "#477050"),
  BG: () => H3("#ffffff", "#00966e", "#d62612"),
  EE: () => H3("#0072ce", "#141619", "#ffffff"),
  LT: () => H3("#fdb913", "#006a44", "#c1272d"),
  AM: () => H3("#d90012", "#0033a0", "#f2a800"),
  AZ: () => H3("#0092bc", "#e4002b", "#00af66") + '<circle cx="10" cy="7" r="1.8" fill="#fff"/>',
  RS: () => H3("#c6363c", "#0c4076", "#ffffff"),
  SI: () => H3("#ffffff", "#005ce6", "#ed1c24"),
  SK: () => H3("#ffffff", "#0b4ea2", "#ee1c25"),
  HR: () => H3("#ff0000", "#ffffff", "#171796") + '<rect x="8.2" y="4.5" width="3.6" height="4.4" rx=".6" fill="#e03131"/>',
  AR: () => H3("#74acdf", "#ffffff", "#74acdf") + '<circle cx="10" cy="7" r="1.5" fill="#f6b40e"/>',
  ES: () => '<rect width="20" height="14" fill="#c60b1e"/><rect y="3.5" width="20" height="7" fill="#ffc400"/>',
  LV: () => '<rect width="20" height="14" fill="#9e3039"/><rect y="5.5" width="20" height="3" fill="#ffffff"/>',
  CO: () => '<rect width="20" height="7" fill="#fcd116"/><rect y="7" width="20" height="3.5" fill="#003893"/><rect y="10.5" width="20" height="3.5" fill="#ce1126"/>',
  IN: () => H3("#ff9933", "#ffffff", "#138808") + '<circle cx="10" cy="7" r="1.6" fill="none" stroke="#000080" stroke-width=".9"/>',
  EG: () => H3("#ce1126", "#ffffff", "#111317") + '<circle cx="10" cy="7" r="1.1" fill="#c09300"/>',
  IR: () => H3("#239f40", "#ffffff", "#da0000") + '<circle cx="10" cy="7" r="1.3" fill="#da0000"/>',
  AE: () => H3("#00732f", "#ffffff", "#111317") + '<rect width="5.2" height="14" fill="#ff0000"/>',

  UA: () => H2("#005bbb", "#ffd500"),
  PL: () => H2("#ffffff", "#dc143c"),
  ID: () => H2("#ce1126", "#ffffff"),
  MC: () => H2("#ce1126", "#ffffff"),
  SG: () => H2("#ef3340", "#ffffff") + '<circle cx="5.2" cy="3.6" r="2.1" fill="#fff"/><circle cx="6.1" cy="3.6" r="1.8" fill="#ef3340"/>',
  BY: () => '<rect width="20" height="9.5" fill="#c8313e"/><rect y="9.5" width="20" height="4.5" fill="#4aa657"/><rect width="3.2" height="14" fill="#ffffff"/>',
  KZ: () => '<rect width="20" height="14" fill="#00afca"/><circle cx="10.5" cy="7" r="2.8" fill="#fec50c"/>',
  UZ: () => H3("#0099b5", "#ffffff", "#1eb53a") + '<rect y="4.3" width="20" height=".6" fill="#ce1126"/><rect y="9.1" width="20" height=".6" fill="#ce1126"/>',

  FR: () => V3("#002654", "#ffffff", "#ed2939"),
  IT: () => V3("#009246", "#ffffff", "#ce2b37"),
  BE: () => V3("#181a1f", "#fae042", "#ed2939"),
  IE: () => V3("#169b62", "#ffffff", "#ff883e"),
  RO: () => V3("#002b7f", "#fcd116", "#ce1126"),
  MD: () => V3("#003da5", "#ffd100", "#c8102e") + '<circle cx="10" cy="7" r="1.4" fill="#8a5a2b"/>',
  MX: () => V3("#006847", "#ffffff", "#ce1126") + '<circle cx="10" cy="7" r="1.4" fill="#8a5a2b"/>',
  PE: () => V3("#d91023", "#ffffff", "#d91023"),
  NG: () => V3("#008751", "#ffffff", "#008751"),
  CA: () => '<rect width="20" height="14" fill="#ffffff"/><rect width="5" height="14" fill="#d80621"/><rect x="15" width="5" height="14" fill="#d80621"/><path d="M10 3.6l1.4 2.8 2-.4-1.2 2.2.8 1.2h-2.5v2h-1v-2H7l.8-1.2L6.6 6l2 .4z" fill="#d80621"/>',
  PT: () => '<rect width="20" height="14" fill="#ff0000"/><rect width="7.8" height="14" fill="#006600"/><circle cx="7.8" cy="7" r="2.4" fill="#ffcc00"/>',

  SE: () => NORDIC("#006aa7", "#fecc02"),
  FI: () => NORDIC("#ffffff", "#003580"),
  DK: () => NORDIC("#c8102e", "#ffffff"),
  NO: () => NORDIC("#ba0c2f", "#ffffff", "#00205b"),
  IS: () => NORDIC("#02529c", "#ffffff", "#dc1e35"),
  CH: () => '<rect width="20" height="14" fill="#d52b1e"/><rect x="8.3" y="3" width="3.4" height="8" fill="#fff"/><rect x="6" y="5.3" width="8" height="3.4" fill="#fff"/>',
  GE: () => '<rect width="20" height="14" fill="#ffffff"/><rect x="8.4" width="3.2" height="14" fill="#ff0000"/><rect y="5.4" width="20" height="3.2" fill="#ff0000"/>',

  US: () =>
    '<rect width="20" height="14" fill="#b22234"/>' +
    '<rect y="2" width="20" height="1.8" fill="#fff"/><rect y="5.6" width="20" height="1.8" fill="#fff"/><rect y="9.2" width="20" height="1.8" fill="#fff"/><rect y="12.6" width="20" height="1.4" fill="#fff"/>' +
    '<rect width="9" height="7.6" fill="#3c3b6e"/>' +
    '<circle cx="2.3" cy="2.2" r=".7" fill="#fff"/><circle cx="4.6" cy="2.2" r=".7" fill="#fff"/><circle cx="6.9" cy="2.2" r=".7" fill="#fff"/>' +
    '<circle cx="3.4" cy="4" r=".7" fill="#fff"/><circle cx="5.7" cy="4" r=".7" fill="#fff"/>' +
    '<circle cx="2.3" cy="5.7" r=".7" fill="#fff"/><circle cx="4.6" cy="5.7" r=".7" fill="#fff"/><circle cx="6.9" cy="5.7" r=".7" fill="#fff"/>',

  GB: () =>
    '<rect width="20" height="14" fill="#012169"/>' +
    '<path d="M0 0l20 14M20 0L0 14" stroke="#fff" stroke-width="2.6"/>' +
    '<path d="M0 0l20 14M20 0L0 14" stroke="#c8102e" stroke-width="1.2"/>' +
    '<rect x="8" width="4" height="14" fill="#fff"/><rect y="5" width="20" height="4" fill="#fff"/>' +
    '<rect x="8.8" width="2.4" height="14" fill="#c8102e"/><rect y="5.8" width="20" height="2.4" fill="#c8102e"/>',

  AU: () =>
    '<rect width="20" height="14" fill="#00008b"/>' +
    '<rect width="9" height="7" fill="#012169"/><path d="M0 0l9 7M9 0L0 7" stroke="#fff" stroke-width="1.4"/><rect x="3.6" width="1.8" height="7" fill="#fff"/><rect y="2.6" width="9" height="1.8" fill="#fff"/><rect x="4" width="1" height="7" fill="#c8102e"/><rect y="3" width="9" height="1" fill="#c8102e"/>' +
    '<circle cx="4.5" cy="10.8" r="1.2" fill="#fff"/><circle cx="14.8" cy="4" r=".8" fill="#fff"/><circle cx="16.8" cy="6.8" r=".8" fill="#fff"/><circle cx="13" cy="7.2" r=".8" fill="#fff"/><circle cx="14.8" cy="10.6" r=".9" fill="#fff"/>',

  NZ: () =>
    '<rect width="20" height="14" fill="#00247d"/>' +
    '<rect width="9" height="7" fill="#012169"/><path d="M0 0l9 7M9 0L0 7" stroke="#fff" stroke-width="1.4"/><rect x="3.6" width="1.8" height="7" fill="#fff"/><rect y="2.6" width="9" height="1.8" fill="#fff"/><rect x="4" width="1" height="7" fill="#c8102e"/><rect y="3" width="9" height="1" fill="#c8102e"/>' +
    '<circle cx="14.8" cy="4" r=".9" fill="#cc142b"/><circle cx="16.8" cy="7" r=".9" fill="#cc142b"/><circle cx="13" cy="7" r=".9" fill="#cc142b"/><circle cx="14.8" cy="10.6" r="1" fill="#cc142b"/>',

  JP: () => '<rect width="20" height="14" fill="#ffffff"/><circle cx="10" cy="7" r="4" fill="#bc002d"/>',
  KR: () => '<rect width="20" height="14" fill="#ffffff"/><circle cx="10" cy="7" r="3.6" fill="#cd2e3a"/><path d="M6.4 7a3.6 3.6 0 0 0 7.2 0 1.8 1.8 0 0 1-3.6 0 1.8 1.8 0 0 0-3.6 0z" fill="#0047a0"/>',
  CN: () => '<rect width="20" height="14" fill="#de2910"/><circle cx="4.6" cy="4.4" r="1.9" fill="#ffde00"/><circle cx="8" cy="2.2" r=".65" fill="#ffde00"/><circle cx="9.3" cy="3.8" r=".65" fill="#ffde00"/><circle cx="9.1" cy="5.8" r=".65" fill="#ffde00"/><circle cx="7.8" cy="7.2" r=".65" fill="#ffde00"/>',
  HK: () => '<rect width="20" height="14" fill="#de2910"/><circle cx="10" cy="7" r="3.2" fill="none" stroke="#fff" stroke-width="1.3"/><circle cx="10" cy="7" r="1" fill="#fff"/>',
  TW: () => '<rect width="20" height="14" fill="#fe0000"/><rect width="10" height="7.5" fill="#000095"/><circle cx="5" cy="3.8" r="1.9" fill="#fff"/>',
  VN: () => '<rect width="20" height="14" fill="#da251d"/><polygon points="10,3.2 11,6.1 14,6.1 11.6,7.9 12.5,10.8 10,9 7.5,10.8 8.4,7.9 6,6.1 9,6.1" fill="#ffff00"/>',
  TH: () => '<rect width="20" height="14" fill="#a51931"/><rect y="2.3" width="20" height="9.4" fill="#f4f5f8"/><rect y="4.6" width="20" height="4.8" fill="#2d2a4a"/>',
  MY: () => '<rect width="20" height="14" fill="#cc0001"/><rect y="2" width="20" height="1.8" fill="#fff"/><rect y="5.6" width="20" height="1.8" fill="#fff"/><rect y="9.2" width="20" height="1.8" fill="#fff"/><rect width="10" height="7.6" fill="#010066"/><circle cx="5" cy="3.8" r="2" fill="#ffcc00"/>',
  PH: () => H2("#0038a8", "#ce1126") + '<polygon points="0,0 9,7 0,14" fill="#ffffff"/><circle cx="3.3" cy="7" r="1.3" fill="#fcd116"/>',
  TR: () => '<rect width="20" height="14" fill="#e30a17"/><circle cx="8.6" cy="7" r="3.4" fill="#fff"/><circle cx="9.6" cy="7" r="2.7" fill="#e30a17"/><circle cx="12.6" cy="7" r="1.1" fill="#fff"/>',
  IL: () => '<rect width="20" height="14" fill="#ffffff"/><rect y="1.4" width="20" height="2" fill="#0038b8"/><rect y="10.6" width="20" height="2" fill="#0038b8"/><polygon points="10,4.3 12.4,8.5 7.6,8.5" fill="none" stroke="#0038b8" stroke-width=".9"/><polygon points="10,9.7 12.4,5.5 7.6,5.5" fill="none" stroke="#0038b8" stroke-width=".9"/>',
  GR: () => '<rect width="20" height="14" fill="#0d5eaf"/><rect y="2.5" width="20" height="1.8" fill="#fff"/><rect y="6.2" width="20" height="1.8" fill="#fff"/><rect y="10" width="20" height="1.8" fill="#fff"/><rect width="8" height="8" fill="#0d5eaf"/><rect x="3.1" width="1.8" height="8" fill="#fff"/><rect y="3.1" width="8" height="1.8" fill="#fff"/>',
  CZ: () => H2("#ffffff", "#d7141a") + '<polygon points="0,0 9.5,7 0,14" fill="#11457e"/>',
  CL: () => H2("#ffffff", "#d52b1e") + '<rect width="7" height="7" fill="#0039a6"/><circle cx="3.5" cy="3.5" r="1.2" fill="#fff"/>',
  BR: () => '<rect width="20" height="14" fill="#009b3a"/><polygon points="10,1.8 18,7 10,12.2 2,7" fill="#fedf00"/><circle cx="10" cy="7" r="2.7" fill="#002776"/>',
  ZA: () => H2("#e03c31", "#001489") + '<polygon points="0,0 9,7 0,14" fill="#007749"/><polygon points="0,1.8 6.5,7 0,12.2" fill="#111317"/>',
  SA: () => '<rect width="20" height="14" fill="#006c35"/><rect x="4.5" y="5.5" width="11" height="1.6" rx=".8" fill="#fff"/><rect x="6" y="8.6" width="8" height="1" rx=".5" fill="#fff"/>',
  PK: () => '<rect width="20" height="14" fill="#01411c"/><rect width="5" height="14" fill="#ffffff"/><circle cx="12.5" cy="7" r="3.1" fill="#fff"/><circle cx="13.5" cy="6.4" r="2.6" fill="#01411c"/>',
  CY: () => '<rect width="20" height="14" fill="#ffffff"/><ellipse cx="10" cy="6.5" rx="4" ry="2.2" fill="#d57800"/>',
  MT: () => '<rect width="10" height="14" fill="#ffffff"/><rect x="10" width="10" height="14" fill="#cf142b"/>',
  EU: () => '<rect width="20" height="14" fill="#003399"/><circle cx="10" cy="7" r="4.1" fill="none" stroke="#ffcc00" stroke-width="1.3" stroke-dasharray="1.1 1.1"/>',
  LAN: () => '<rect width="20" height="14" fill="#13293d"/><rect x="3.5" y="3.5" width="5" height="3.2" rx=".8" fill="#38bdf8"/><rect x="11.5" y="3.5" width="5" height="3.2" rx=".8" fill="#38bdf8"/><rect x="7.5" y="8.5" width="5" height="3.2" rx=".8" fill="#34d399"/><path d="M6 6.7v1.1h8V6.7M10 7.8v.7" stroke="#94a3b8" stroke-width="1"/>',
};

const PALETTES = [
  ["#2563eb", "#60a5fa"],
  ["#0891b2", "#22d3ee"],
  ["#059669", "#34d399"],
  ["#7c3aed", "#a78bfa"],
  ["#db2777", "#f472b6"],
  ["#d97706", "#fbbf24"],
];

function fallbackFlag(cc) {
  const h = ((cc.charCodeAt(0) || 65) * 31 + (cc.charCodeAt(1) || 65)) % PALETTES.length;
  const [c1, c2] = PALETTES[h];
  return `<rect width="20" height="14" fill="${c1}"/><polygon points="0,14 20,0 20,14" fill="${c2}" opacity=".45"/><text x="10" y="9.8" text-anchor="middle" font-size="7.6" font-weight="700" font-family="Segoe UI,sans-serif" fill="#ffffff">${cc}</text>`;
}

const dnCache = new Map();
export function countryName(cc, lang = "ru") {
  if (!cc) return "";
  const u = cc.toUpperCase();
  if (u === "LAN") return lang === "ru" ? "Локальная сеть (LAN)" : "Local network (LAN)";
  if (u.length !== 2) return u;
  const key = `${lang}:${u}`;
  if (dnCache.has(key)) return dnCache.get(key);
  let label = u;
  try {
    let dn = dnCache.get(lang);
    if (!dn) {
      dn = new Intl.DisplayNames([lang], { type: "region" });
      dnCache.set(lang, dn);
    }
    label = dn.of(u) || u;
  } catch {}
  dnCache.set(key, label);
  return label;
}

export function flagShapes(cc) {
  const u = (cc || "").toUpperCase();
  if (!u) return "";
  const fn = FLAGS[u];
  return fn ? fn() : fallbackFlag(u.slice(0, 2));
}

export function flagSvg(cc, lang = "ru", showCode = false) {
  const u = (cc || "").toUpperCase();
  if (!u) return "";
  const name = countryName(u, lang);
  const tip = u === "LAN" ? name : `${name} (${u})`;
  const svg = `<svg class="flag-ico" viewBox="0 0 20 14" aria-label="${u}">${flagShapes(u)}</svg>`;
  if (showCode) {
    return `<span class="cc-pill" title="${tip}">${svg}<span>${u}</span></span>`;
  }
  return `<span class="cc-wrap" title="${tip}">${svg}</span>`;
}
