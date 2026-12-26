// Apply the saved theme before first paint to avoid a flash.
// Inline script would violate CSP (script-src 'self'), so this is a file.
document.documentElement.dataset.theme = localStorage.getItem("wg_theme") || "obsidian";
