import { element } from "./content.js";
import { t } from "./i18n.js";

const pause = milliseconds => new Promise(resolve => setTimeout(resolve, milliseconds));

function action(label, handler, style = "text-button") {
  const button = element("button", style, label);
  button.type = "button";
  button.addEventListener("click", handler);
  return button;
}

export function chatGptAccounts(rpc, { compact = false, onConnected } = {}) {
  const panel = element("section", "chatgpt-accounts");
  const lead = element("p", "panel-note", t(compact ? "chatgptIntroCompact" : "chatgptIntro"));
  const list = element("div", "chatgpt-registry");
  const status = element("p", "community-feedback");
  status.setAttribute("role", "status");
  const controls = element("div", "setup-actions");
  let attemptId;
  let busy = false;
  let accounts = [];
  let retryAccount;

  const isLive = () => {
    const dialog = panel.closest("dialog");
    return panel.isConnected && (!dialog || dialog.open);
  };

  const update = (key = "", failed = false) => {
    if (!isLive()) return;
    status.textContent = key ? t(key) : "";
    status.toggleAttribute("data-error", failed);
    add.disabled = busy;
    cancel.hidden = !attemptId;
    reportBrowserError.hidden = !attemptId;
    retry.hidden = retryAccount === undefined;
    retry.disabled = busy;
    list.inert = busy;
  };

  const add = action("Continue with ChatGPT", () => void start(), "chatgpt-signin");
  add.setAttribute("data-oai-siwc-button", "");
  function stopWaiting(message) {
    const id = attemptId;
    attemptId = undefined;
    retryAccount = undefined;
    update(message);
    if (id) void rpc("chatgpt.cancel", {attempt_id: id}).catch(() => {});
  }
  const cancel = action(t("cancel"), () => stopWaiting("chatgptCancelled"));
  const reportBrowserError = action(t("chatgptBrowserRejected"), () => stopWaiting("chatgptBrowserRejectedHelp"));
  const retry = action(t("chatgptRetry"), () => void start(retryAccount ?? undefined, true));
  cancel.hidden = retry.hidden = reportBrowserError.hidden = true;

  function render(value) {
    if (!isLive()) return;
    accounts = value.accounts ?? [];
    list.replaceChildren();
    for (const row of accounts) {
      const item = element("article", "chatgpt-account");
      const identity = element("div", "chatgpt-identity");
      const title = row.email || row.name || "ChatGPT";
      identity.append(element("strong", "", title),
        element("small", "", [row.name && row.name !== title ? row.name : "", row.id.slice(-8),
          t(row.active && row.connected ? "chatgptActive" : row.connected ? "chatgptSaved" : "chatgptSignedOut")]
          .filter(Boolean).join(" · ")));
      const options = element("div", "chatgpt-account-actions");
      if (!row.active || !row.connected) {
        options.append(action(t("chatgptContinueAccount"), () => void start(row.id)));
      }
      if (row.signed_in && !compact) {
        options.append(action(t("chatgptSignOut"), () => void signOut(row.id)));
      }
      item.append(identity, options);
      list.append(item);
    }
    if (accounts.some(row => row.active && row.connected)) onConnected?.();
  }

  async function start(account, reuse = false) {
    if (busy) return;
    busy = true;
    retryAccount = undefined;
    update("chatgptOpening");
    let id;
    try {
      const started = await rpc("chatgpt.start", {account_id: account, retry: reuse});
      id = attemptId = started.attempt_id;
      update("chatgptWaiting");
      while (attemptId === id && isLive()) {
        await pause(650);
        if (attemptId !== id || !isLive()) break;
        const result = await rpc("chatgpt.poll", {attempt_id: id});
        if (attemptId !== id) return;
        if (!result.pending) {
          attemptId = undefined;
          render(result);
          update("chatgptConnected");
          return;
        }
      }
    } catch (error) {
      if (!id || attemptId === id) {
        attemptId = undefined;
        if (error.message === "chatgptFreshCode") retryAccount = account ?? null;
        update(error.message, true);
      }
    } finally {
      if (id && attemptId === id) {
        attemptId = undefined;
        void rpc("chatgpt.cancel", {attempt_id: id}).catch(() => {});
      }
      busy = false;
      if (isLive()) {
        add.disabled = false;
        retry.disabled = false;
        list.inert = false;
        cancel.hidden = reportBrowserError.hidden = true;
      }
    }
  }

  async function signOut(id) {
    if (busy) return;
    busy = true;
    update("loading");
    try {
      const result = await rpc("chatgpt.signOut", {account_id: id});
      render(result);
      update(result.revocation_confirmed ? "chatgptSignedOut" : "chatgptRevocationUnconfirmed",
        !result.revocation_confirmed);
    } catch (error) {
      update(error.message, true);
    } finally {
      busy = false;
      add.disabled = false;
      list.inert = false;
    }
  }

  controls.append(add, retry, cancel, reportBrowserError);
  panel.append(lead, list, controls, status);
  queueMicrotask(async () => {
    try {
      render(await rpc("chatgpt.accounts"));
      if (isLive() && !busy && accounts.some(row => row.active && row.signed_in)) {
        render(await rpc("chatgpt.restore"));
      }
    } catch (error) {
      if (!busy && isLive()) {
        update(error.message, true);
        if (error.message === "chatgptReauthenticate") render(await rpc("chatgpt.accounts").catch(() => ({accounts})));
      }
    }
  });
  return panel;
}
