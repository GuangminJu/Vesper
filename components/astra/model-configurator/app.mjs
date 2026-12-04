if (location.origin === "https://zf.workbench") {
  const {observeChoices} = await import("/choices.js");
  observeChoices();
  let mode = "system";
  try {mode=JSON.parse(localStorage.getItem("zf.workbench.pref.theme")) || "system";} catch {}
  const system = matchMedia("(prefers-color-scheme: dark)");
  const apply = ()=>document.documentElement.dataset.theme=mode==="dark" || mode==="system" && system.matches ? "dark":"light";
  apply();
  system.addEventListener("change",apply);
}
import { provider, upsertModel, addDiscoveredModels, toRustToml, toRouterModels } from "./model-config.mjs";

const $ = selector => document.querySelector(selector);
const field = (form, name) => form.elements.namedItem(name);
const profileForm = $("#provider"), modelForm = $("#model"), dialog = $("#model-dialog");
const storage = "astra.extracted.provider-config.v1";
let profiles = [], models = [], selected = null, editing = null;

function inform(message, failure = false, output = $("#status")) {
  output.textContent = message;
  output.dataset.error = String(failure);
}

function astraProfile(item) {
  if (item.timeout === undefined) return item;
  const kind = ({image_api:"image",video_api:"video"})[item.type] ?? "chat";
  const models = (item.models?.length ? item.models : [{id:item.model}]).map(model=>({
    ...model,kind:!model.kind||model.kind==="auto" ? kind : model.kind,
    max_output:model.max_output ?? item.max_output_tokens,
  }));
  const astra = Object.fromEntries(["vendor","cache_mode","thinking_mode","verbosity","thinking_budget","max_output_tokens",
    "request_usage","allow_private_network","capabilities"].filter(key=>item[key] != null).map(key=>[key,item[key]]));
  return {...item,models,astra,timeout_secs:item.timeout,api_key_env:item.api_key_env ??
    (item.api_key || item.api_key_dpapi || item.auth_type === "openai_oauth" ? ("ASTRA_"+item.id).replace(/[^a-z0-9_]/gi,"_").toUpperCase() : "")};
}

function validateList(raw) {
  if (!Array.isArray(raw) || raw.length > 100) throw new Error("配置 JSON 必须是最多 100 项的数组。");
  const items = raw.map(item=>provider(astraProfile(item)));
  if (new Set(items.map(item => item.id)).size !== items.length) throw new Error("配置 ID 重复。");
  return items;
}

function persist(items) {
  localStorage.setItem(storage, JSON.stringify(items));
  profiles = items;
}

function button(label, action) {
  const node = document.createElement("button");
  node.type = "button";
  node.textContent = label;
  node.addEventListener("click", action);
  return node;
}

function paintProviders() {
  $("#providers").replaceChildren(...profiles.map((item, index) => {
    const row = button(item.name + (index === 0 ? " · 默认" : ""), () => openProvider(item));
    if (selected === item.id) row.setAttribute("aria-current", "true");
    return row;
  }));
  $("#delete-provider").hidden = !selected;
  $("#default-provider").hidden = !selected || profiles[0]?.id === selected;
}

function paintModels(preferred = field(profileForm, "model").value) {
  const choice = field(profileForm, "model");
  choice.replaceChildren(...models.filter(item => item.enabled).map(item => new Option(item.name + " · " + item.id, item.id)));
  if (models.some(item => item.id === preferred && item.enabled)) choice.value = preferred;
  $("#models").replaceChildren(...models.map(item => {
    const row = document.createElement("div");
    row.className = "model-row";
    const name = document.createElement("span");
    name.textContent = item.name + " · " + item.id + (item.enabled ? "" : " · 已停用");
    row.append(name,
      button("编辑", () => openModel(item)),
      button("移除", () => {
        models = models.filter(entry => entry.id !== item.id);
        paintModels();
      }));
    return row;
  }));
}

function openProvider(item) {
  selected = item?.id ?? null;
  profileForm.reset();
  models = item?.models ?? [];
  $("#astra-options").textContent = item?.astra && Object.keys(item.astra).length ? JSON.stringify(item.astra,null,2) : "";
  $("#astra-extra").hidden = !$("#astra-options").textContent;
  if (item) {
    for (const name of ["id", "name", "base_url", "api_protocol", "api_key_env", "timeout_secs", "system_prompt", "registry_vendor"]) {
      field(profileForm, name).value = item[name];
    }
  }
  paintProviders();
  paintModels(item?.model);
  inform("");
}

function openModel(item) {
  editing = item?.id ?? null;
  modelForm.reset();
  field(modelForm, "tier").value = "advanced";
  inform("", false, $("#model-status"));
  if (item) for (const [name, value] of Object.entries(item)) {
    const input = field(modelForm, name);
    if (!input) continue;
    if (input.type === "checkbox") input.checked = value;
    else input.value = value ?? "";
  }
  dialog.showModal();
}

function download(name, mime, content) {
  const url = URL.createObjectURL(new Blob([content], { type: mime }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function run(task) {
  return async event => {
    try { await task(event); } catch (error) { inform(error.message, true); }
  };
}

profileForm.addEventListener("submit", run(event => {
  event.preventDefault();
  const astra = JSON.parse($("#astra-options").textContent || "{}");
  const item = provider({ ...Object.fromEntries(new FormData(profileForm)), astra, models });
  if (profiles.some(entry => entry.id === item.id && entry.id !== selected)) throw new Error("此配置 ID 已存在。");
  const next = [...profiles];
  const index = next.findIndex(entry => entry.id === selected);
  if (index < 0) next.push(item); else next[index] = item;
  persist(validateList(next));
  openProvider(item);
  inform("已保存到这个窗口的本地配置。");
}));

modelForm.addEventListener("submit", event => {
  event.preventDefault();
  try {
    const draft = Object.fromEntries(new FormData(modelForm));
    for (const name of ["multimodal", "tool_calling", "enabled"]) draft[name] = field(modelForm, name).checked;
    const keepDefault = field(profileForm, "model").value === editing;
    models = upsertModel(models, draft, editing);
    paintModels(keepDefault ? draft.id.trim() : undefined);
    dialog.close();
  } catch (error) { inform(error.message, true, $("#model-status")); }
});

$("#delete-provider").addEventListener("click", run(() => {
  if (!confirm("删除这个本地服务商配置？")) return;
  persist(profiles.filter(item => item.id !== selected));
  openProvider(profiles[0]);
}));

$("#default-provider").addEventListener("click", run(() => {
  const chosen = profiles.find(item => item.id === selected);
  if (!chosen) return;
  persist([chosen, ...profiles.filter(item => item.id !== selected)]);
  paintProviders();
  inform("已设为默认服务商。");
}));

$("#new-provider").addEventListener("click", () => {
  openProvider();
  field(profileForm, "id").focus();
});
$("#add-model").addEventListener("click", () => openModel());
$("#close-model").addEventListener("click", () => dialog.close());

const discovery = $("#discovery-dialog");
const discoveryForm = $("#discovery");
$("#import-models").addEventListener("click", () => {
  discoveryForm.reset();
  inform("", false, $("#discovery-status"));
  discovery.showModal();
});
$("#close-discovery").addEventListener("click", () => discovery.close());
discoveryForm.addEventListener("submit", event => {
  event.preventDefault();
  try {
    const input = JSON.parse(field(discoveryForm, "catalog").value);
    const items = addDiscoveredModels(models, input?.data ?? input);
    const count = items.length - models.length;
    models = items;
    paintModels();
    discovery.close();
    inform("已加入 " + count + " 个模型，保存配置后保留。");
  } catch (error) { inform(error.message, true, $("#discovery-status")); }
});

$("#rust-export").addEventListener("click", run(() => download("providers.toml", "text/plain", toRustToml(profiles))));
$("#router-export").addEventListener("click", run(() => download("router-models.json", "application/json", JSON.stringify(toRouterModels(profiles), null, 2))));
$("#json-export").addEventListener("click", run(() => download("provider-config.json", "application/json", JSON.stringify(profiles, null, 2))));
$("#profiles-import").addEventListener("change", run(async event => {
  const input = event.target;
  const file = input.files[0];
  input.value = "";
  if (!file) return;
  if (file.size > 4 * 1024 * 1024) throw new Error("配置文件超过 4 MiB。");
  const imported = validateList(JSON.parse(await file.text()));
  const merged = new Map(profiles.map(item => [item.id, item]));
  for (const item of imported) if (!merged.has(item.id)) merged.set(item.id, item);
  const added = merged.size - profiles.length;
  persist(validateList([...merged.values()]));
  openProvider(profiles.find(item => item.id === selected) || profiles[0]);
  inform("已导入 " + added + " 项。重名 ID 保留原有配置。");
}));

let loadFailure;
try {
  profiles = validateList(JSON.parse(localStorage.getItem(storage) || "[]"));
} catch (error) {
  loadFailure = error.message;
}
openProvider(profiles[0]);
if (loadFailure) inform(loadFailure, true);

if (location.origin === "https://zf.workbench") {
  const apply = $("#apply-workbench");
  const localCopy = profiles;
  $("#workbench-back").hidden = false;
  const call = async (method, params) => {
    const response = await fetch("/rpc", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    });
    const data = await response.json();
    if (data.error) throw new Error(data.error.message);
    return data.result;
  };
  const reference = $("#provider-reference");
  fetch("./registry.json").then(response=>response.json()).then(({providers})=>{
    reference.replaceChildren(new Option("选择内置参考配置",""),
      ...providers.map(item=>new Option(item.name,item.id)));
    $("#reference-label").hidden=false;
    reference.addEventListener("change",()=>{
      const item=providers.find(entry=>entry.id===reference.value);
      if (!item) return;
      const candidate = {id:item.id+"-local",name:item.name,base_url:item.api,api_protocol:item.protocols[0],
        api_key_env:item.id.replace(/[^a-z0-9]/gi,"_").toUpperCase()+"_API_KEY",timeout_secs:120,
        registry_vendor:item.id,system_prompt:"",models:item.models.map(entry=>({...entry,kind:entry.kind==="auto"?"chat":entry.kind}))};
      openProvider(candidate);
      selected=null;
      paintProviders();
      inform("已载入参考规格，可编辑后保存为新的服务商。");
    });
  }).catch(error=>inform(error.message,true));
  const discover=$("#discover-server");
  discover.hidden=false;
  discover.addEventListener("click",run(async ()=>{
    const fields=Object.fromEntries(new FormData(profileForm));
    const present=models.length?models:[{id:"discovery"}];
    const profile=provider({...fields,model:fields.model||present[0].id,models:present});
    discover.disabled=true;
    try {
      const found=await call("studio.discover",profile);
      const next=addDiscoveredModels(models,found);
      inform("已加入 "+(next.length-models.length)+" 个模型，保存后可应用。");
      models=next;
      paintModels();
    } finally {discover.disabled=false;}
  }));
  call("studio.profiles", {}).then(items => {
    const drafts = new Map(items.map(item => [item.id, item]));
    for (const item of localCopy) drafts.set(item.id, item);
    profiles = [...drafts.values()];
    openProvider(profiles[0]);
    apply.hidden = false;
  }).catch(error => inform(error.message, true));
  apply.addEventListener("click", run(async () => {
    apply.disabled = true;
    try {
      await call("studio.save", profiles);
      inform("已更新配置。图片模型可回到工作台使用。聊天模型将在重启工作台后生效。");
    } finally { apply.disabled = false; }
  }));
}
