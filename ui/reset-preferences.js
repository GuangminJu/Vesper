// Injected only when the desktop reset journal is waiting for frontend cleanup.
if (window === window.top && location.origin === "https://zf.workbench" && location.pathname === "/") {
  for (const key of Object.keys(localStorage)) {
    if (key.startsWith("zf.workbench.pref.") ||
        ["zf.locale", "zf.workbench.model", "zf.workbench.session", "zf.workbench.token", "zf.astra.skills"].includes(key) ||
        key.startsWith("zf.workbench.session.")) {
      localStorage.removeItem(key);
    }
  }
  sessionStorage.removeItem("zf.workbench.token");
  window.vesperResetPreferencesReady = true;
}
