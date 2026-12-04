const upgraded = new WeakSet();
let sequence = 0;

export function enhanceSelect(select) {
  if (upgraded.has(select)) return;
  upgraded.add(select);
  const button = document.createElement("button");
  button.type = "button";
  button.className = "choice-trigger";
  const list = document.createElement("div");
  list.className = "choice-list";
  list.setAttribute("popover","auto");
  list.setAttribute("role","listbox");
  list.id = "choices-" + ++sequence;
  button.setAttribute("aria-haspopup","listbox");
  button.setAttribute("aria-controls",list.id);
  button.setAttribute("popovertarget",list.id);
  select.after(button,list);
  select.classList.add("choice-source");
  select.tabIndex = -1;
  select.setAttribute("aria-hidden","true");
  const label = () => select.getAttribute("aria-label") ||
    select.labels?.[0]?.firstChild?.textContent.trim() || select.name;
  const refresh = () => {
    button.textContent = select.selectedOptions[0]?.textContent || "—";
    button.disabled = select.disabled || !select.options.length;
    button.setAttribute("aria-expanded",String(list.matches(":popover-open")));
    button.setAttribute("aria-label",[label(),button.textContent].filter(Boolean).join(" · "));
    list.setAttribute("aria-label",label());
  };
  const options = () => [...list.querySelectorAll("button:not(:disabled)")];
  list.addEventListener("beforetoggle",event=>{
    if (event.newState !== "open") return;
    list.replaceChildren(...[...select.options].map((option,index)=>{
      const entry = document.createElement("button");
      entry.type = "button";
      entry.setAttribute("role","option");
      entry.setAttribute("aria-selected",String(option.selected));
      entry.textContent = option.label;
      entry.disabled = option.disabled || option.parentElement?.disabled === true;
      entry.addEventListener("click",()=>{
        const changed = index !== select.selectedIndex;
        select.selectedIndex = index;
        list.hidePopover();
        refresh();
        button.focus();
        if (changed) select.dispatchEvent(new Event("change",{bubbles:true}));
      });
      return entry;
    }));
  });
  list.addEventListener("toggle",()=>{
    refresh();
    if (list.matches(":popover-open")) (list.querySelector('[aria-selected=true]:not(:disabled)') || options()[0])?.focus();
  });
  list.addEventListener("keydown",event=>{
    if (!["ArrowUp","ArrowDown","Home","End"].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    const entries=options(), current=entries.indexOf(document.activeElement);
    const index=event.key==="Home" ? 0 : event.key==="End" ? entries.length-1 :
      (current+(event.key==="ArrowUp" ? -1 : 1)+entries.length)%entries.length;
    entries[index]?.focus();
  });
  button.addEventListener("keydown",event=>{
    if (!["ArrowDown","ArrowUp"].includes(event.key)) return;
    event.preventDefault();
    if (!list.matches(":popover-open")) button.click();
  });
  select.addEventListener("change",refresh);
  select.addEventListener("choice-refresh",refresh);
  select.addEventListener("invalid",event=>{event.preventDefault();button.focus();});
  select.form?.addEventListener("reset",()=>queueMicrotask(refresh));
  const observer = new MutationObserver(refresh);
  observer.observe(select,{childList:true,subtree:true,attributes:true,characterData:true});
  // Programmatic form edits can change the selected option without firing change.
  button.addEventListener("focus", refresh);
  refresh();
}

export function enhanceChoices(root = document) {
  root.querySelectorAll("select").forEach(enhanceSelect);
}

export function observeChoices(root = document.body) {
  enhanceChoices(root);
  return new MutationObserver(records=>{
    for (const record of records) for (const node of record.addedNodes) {
      if (node instanceof HTMLSelectElement) enhanceSelect(node);
      else if (node instanceof Element && !node.closest(".choice-list")) enhanceChoices(node);
    }
  }).observe(root,{childList:true,subtree:true});
}
