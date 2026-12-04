import { element } from "./content.js";
import { t } from "./i18n.js";
import { getPref, setPref } from "./panels.js";

function control(key, click, style = "text-button") {
  const node = element("button", style, t(key));
  node.type = "button";
  node.addEventListener("click", click);
  return node;
}

export function createProjectViews({ rpc, state, openDialog, field, viewSession, desktop }) {
  async function workspace() {
    const form = element("form");
    const feedback = element("p", "panel-note", t("loading"));
    feedback.setAttribute("role", "status");
    form.append(feedback);
    openDialog(t("workspaceSettings"), form);
    try {
      const policy = await rpc("studio.workspace");
      if (!form.isConnected) return;
      const directory = element("input");
      directory.required = true;
      directory.value = policy.workspace_root;
      form.prepend(field(t("workspaceRoot"), directory, t("workspaceRootHelp")));
      const options = {};
      for (const [key, label] of [["allow_write","workspaceWrite"],["allow_shell","workspaceShell"]]) {
        const row = element("label","setting-row");
        const option = element("input");
        option.type = "checkbox";
        option.checked = policy[key];
        options[key] = option;
        row.append(t(label),option);
        form.insertBefore(row,feedback);
      }
      const save = element("button","primary-button",t("submit"));
      save.type = "submit";
      form.append(save);
      feedback.textContent = t("workspaceRestart");
      form.addEventListener("submit", async event => {
        event.preventDefault();
        save.disabled = true;
        try {
          await rpc("studio.saveWorkspace", {workspace_root:directory.value.trim(),allow_write:options.allow_write.checked,allow_shell:options.allow_shell.checked});
          feedback.textContent = t("workspaceSaved");
        } catch (error) { feedback.textContent = error.message === "workspaceFolderMissing" ? t(error.message) : error.message; }
        finally {save.disabled = false;}
      });
    } catch (error) { feedback.textContent = error.message; }
  }

  async function dashboard() {
    const section = element("section");
    const bar = element("div", "dashboard-bar");
    const project = element("select");
    project.setAttribute("aria-label",t("projects"));
    project.add(new Option(t("allProjects"),""));
    for (const item of state.projects) project.add(new Option(item.name,item.id));
    project.value = state.project || "";
    const body = element("div");
    const tabs = element("div","setup-actions");
    let tab = "projectData", rows = [], loaded = false, expanded = false;
    const buttons = new Map();
    const refresh = control("refresh",load);
    bar.append(project,refresh);
    if (desktop) bar.append(control("workspaceSettings",workspace));
    for (const key of ["projectData","collabTeam",...(desktop ? ["metricBoard"] : [])]) {
      const button = control(key, () => { tab = key; draw(); });
      buttons.set(key,button);
      tabs.append(button);
    }
    project.addEventListener("change",()=>{expanded = false; if (loaded) draw();});
    section.append(bar,tabs,body);
    openDialog(t("projectDashboard"),section);
    document.querySelector("#dialog").dataset.kind = "large";
    await load();

    async function load() {
      refresh.disabled = true;
      body.replaceChildren(element("p","panel-note",t("loading")));
      try {
        rows = await rpc("project.activity");
        loaded = true;
        if (section.isConnected) draw();
      } catch (error) { body.replaceChildren(element("p","run-error",error.message)); }
      finally { refresh.disabled = false; }
    }

    function drawMetrics() {
      const scope = project.value;
      const records = () => getPref("projectMetricPins",[]);
      const edit = (pin = {}) => {
        const form = element("form");
        const inputs = {};
        for (const [key,label,initial,limit] of [["title","metricTitle","",60],["url","metricAddress","",1024],["selector","metricCss","",500],["attr","metricAttribute","text",64]]) {
          const input = element("input");
          input.value = pin[key] ?? initial;
          input.required = true;
          input.maxLength = limit;
          inputs[key] = input;
          form.append(field(t(label),input));
        }
        const save = element("button","primary-button",t("submit"));
        save.type = "submit";
        const feedback = element("p","panel-note");
        form.append(save,control("cancel",draw),feedback);
        form.addEventListener("submit",async event => {
          event.preventDefault();
          const source = Object.fromEntries(Object.entries(inputs).map(([key,input])=>[key,input.value.trim()]));
          save.disabled = true;
          try {
            const result = await rpc("studio.readMetric",source);
            if (!form.isConnected) return;
            const all = records().filter(item=>item.id !== pin.id);
            all.push({...source,id:pin.id ?? crypto.randomUUID(),project:pin.project ?? scope,value:result.value,updated:Date.now()});
            setPref("projectMetricPins",all);
            draw();
          } catch (error) { feedback.textContent = error.message.startsWith("metric") ? t(error.message) : error.message; }
          finally { save.disabled = false; }
        });
        body.replaceChildren(form);
      };
      body.append(control("metricAdd",()=>edit()),element("p","panel-note",t("metricHelp")));
      for (const pin of records().filter(item=>!scope || item.project === scope)) {
        const card = element("article","line-card");
        const label = element("strong","",pin.title);
        const output = element("p","",pin.value);
        const stamp = element("small","",new Date(pin.updated).toLocaleString());
        const controls = element("div","setup-actions");
        const refreshPin = control("refresh",async()=>{
          refreshPin.disabled = true;
          try {
            const result = await rpc("studio.readMetric",pin);
            const list = records();
            const current = list.find(item=>item.id === pin.id);
            if (current && current.updated === pin.updated) {
              Object.assign(current,{value:result.value,updated:Date.now()});
              setPref("projectMetricPins",list);
            }
            if (card.isConnected) draw();
          } catch (error) { stamp.textContent = error.message.startsWith("metric") ? t(error.message) : error.message; }
          finally {refreshPin.disabled = false;}
        });
        controls.append(refreshPin,control("metricEdit",()=>edit(pin)),control("remove",()=>{
          setPref("projectMetricPins",records().filter(item=>item.id !== pin.id));
          draw();
        }));
        card.append(label,output,stamp,controls);
        body.append(card);
      }
    }

    function draw() {
      for (const [key,button] of buttons) {
        button.className = key === tab ? "primary-button" : "text-button";
        button.setAttribute("aria-pressed",String(key === tab));
      }
      const selected = rows.filter(row => !project.value || project.value === (
        Object.hasOwn(state.membership,row.id) ? state.membership[row.id] : row.project ?? state.legacyProjects.get(row.id)));
      body.replaceChildren();
      if (tab === "metricBoard") { drawMetrics(); return; }
      if (tab === "projectData") {
        const tiles = element("div","profile-stats");
        for (const [key,label] of [["sessions","sessionScope"],["runs","dashboardRuns"],["completed","completed"],["waiting","waiting"],["failed","failed"],["calls","dashboardTools"]]) {
          const value = key === "sessions" ? selected.length : selected.reduce((sum,row)=>sum+row[key],0);
          const tile = element("div");
          tile.append(element("strong","",value),element("small","",t(label)));
          tiles.append(tile);
        }
        body.append(tiles,element("h3","",t("recent")));
      }
      const visible = selected.filter(row=>tab === "projectData" || row.member || state.legacyTeams.get(row.id)?.codename);
      const pins = new Set(getPref("dashboardPins",[]));
      visible.sort((a,b)=>Number(pins.has(b.id))-Number(pins.has(a.id)));
      const list = element("div","dashboard-list");
      if (!visible.length) list.append(element("p","panel-note",t(tab === "projectData" ? "dashboardEmpty" : "collabEmpty")));
      for (const row of expanded ? visible : visible.slice(0,24)) {
        const item = element("div","setting-row");
        const open = element("button","text-button",tab === "collabTeam" ? [row.team ?? state.legacyTeams.get(row.id)?.team,row.member ?? state.legacyTeams.get(row.id)?.codename].filter(Boolean).join(" · ") : row.title);
        open.type = "button";
        open.addEventListener("click",()=>viewSession(row.id).catch(error=>body.append(element("p","run-error",error.message))));
        const meta = element("small","",new Date(row.updated).toLocaleDateString(document.documentElement.lang));
        const pin = control(pins.has(row.id) ? "dashboardUnpin" : "dashboardPin",()=>{
          if (pins.has(row.id)) pins.delete(row.id); else pins.add(row.id);
          setPref("dashboardPins",[...pins]);
          draw();
        });
        item.append(open,meta,pin);
        list.append(item);
      }
      body.append(list);
      if (!expanded && visible.length > 24) body.append(control("dashboardMore",()=>{expanded=true;draw();}));
    }
  }
  return {workspace, dashboard};
}
