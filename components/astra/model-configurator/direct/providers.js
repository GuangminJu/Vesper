// AstraAgent provider editor and model manager with a Rust JSON-RPC bridge.
// See the extracted experience.js, model-manager.js and features/ sections below.
import {elem,svgIcon,modelLogo,chevron,busyButton,actionButton} from "./primitives.js";
import {enhanceSelect} from "/choices.js";
import {provider as validateProvider,toRouterModels} from "/astra/models/model-config.mjs";

const $ = selector => document.querySelector(selector);
const embedded = new URLSearchParams(location.search).has("embed");
if (embedded) document.documentElement.dataset.embedded = "true";
const state = {settings:{}};
let providerRows = [], settingsDirty = false, registry = [], rpcId = 0;
const uiText = value => value;
const registryVendor = $("#registry-vendor");
const buildSelect = node => {
  enhanceSelect(node);
  node._refresh = () => node.dispatchEvent(new Event("choice-refresh"));
};
$("#provider-edit").onchange = () => {};
const report = message => {$("#page-feedback").textContent = message;};

async function rpc(method,params={}) {
  const response = await fetch("/rpc",{method:"POST",headers:{"Content-Type":"application/json"},
    body:JSON.stringify({jsonrpc:"2.0",id:++rpcId,method,params})});
  if (!response.ok) throw new Error("请求失败 ("+response.status+")");
  const data = await response.json();
  if (data.error) throw new Error(data.error.message);
  if (embedded && ["studio.save", "studio.saveProvider", "studio.deleteProvider"].includes(method)) {
    parent.postMessage("vesper.providersChanged", location.origin);
  }
  return data.result;
}

function appConfirm(message) {
  const modal = $("#provider-confirm");
  modal.querySelector("p").textContent = message;
  modal.returnValue = "";
  modal.showModal();
  return new Promise(resolve=>modal.addEventListener("close",()=>resolve(modal.returnValue==="yes"),{once:true}));
}

function configForm() {
  const row = providerRows.find(item=>item.id===$("#provider-edit").value);
  return {
    ...row,id:row?.id??"",name:$("#provider-name").value.trim(),
    base_url:$("#base-url").value.trim().replace(/\/$/,""),system_prompt:$("#system-prompt").value,
    api_key_env:$("#api-key-env").value.trim(),registry_vendor:registryVendor.value,
    model:$("#model").value,timeout_secs:Number($("#timeout").value),
  };
}

function draft(input=configForm(),discovery=false) {
  const models = input.models.map(item=>({...item,kind:item.kind==="auto" || !item.kind ? "chat":item.kind,
    enabled:item.enabled!==false,tool_calling:item.tool_calling!==false}));
  const selected = models.find(item=>item.enabled && item.id===input.model) || models.find(item=>item.enabled);
  const astra = {...input.astra,...Object.fromEntries(["vendor","cache_mode","thinking_mode","verbosity","thinking_budget","max_output_tokens"].map(key=>[key,input[key]]))};
  const profile = validateProvider({...input,id:input.id||"provider-draft",name:input.name||"新服务商",
    model:selected?.id,models:discovery&&!models.length?[{id:"discovery"}]:models,astra});
  if (!input.id && !discovery) profile.id = "";
  return {profile,key:$("#api-key").value,clear_key:$("#clear-key").checked,create:!input.id};
}

async function api(path,_method,body) {
  if (path==="/api/settings/models") return {models:await rpc("studio.discoverDraft",draft(body,true))};
  const {registry_vendor,base_url,models} = body;
  let options = registry;
  if (registry_vendor && registry_vendor!=="auto") options=options.filter(row=>row.id===registry_vendor);
  else {
    let host="";
    try {host=new URL(base_url).host;} catch {}
    const known=options.filter(row=>new URL(row.api).host===host);
    if (known.length) options=known;
  }
  return {results:models.map(id=>{
    const matches=options.flatMap(row=>row.models.filter(model=>model.id===id).map(model=>({model,provider_name:row.name})));
    return {id,status:matches.length===1?"matched":matches.length?"ambiguous":"missing",model:matches[0]?.model,matches};
  })};
}

function decorateModelNames() {}

async function loadProviders() {
  const {profiles,default:active} = await rpc("studio.providerList");
  providerRows=profiles.map(({profile,has_key})=>{
    const uses=new Set(profile.models.map(item=>item.kind));
    const type=uses.size>1?"multimodal_api":uses.has("image")?"image_api":uses.has("video")?"video_api":"chat_api";
    return {...profile,...profile.astra,has_key,timeout:profile.timeout_secs,type};
  });
  state.settings=providerRows.find(item=>item.id===active)||{};
  $("#provider-edit").replaceChildren(new Option("新建配置",""),...providerRows.map(row=>new Option(row.name,row.id)));
}

async function saveProviderEditor(makeDefault=false) {
  if (providerSaving || !configFormElement.reportValidity()) return;
  const control=makeDefault===true?$("#make-default"):providerMode==="default"?$("#save-settings"):$("#provider-save");
  providerSaving=true;
  busyButton(control,true,"保存中…");
  try {
    const value=draft();
    value.make_default=makeDefault===true;
    await rpc("studio.saveProvider",value);
    providerSaving=false;
    await closeProvider(true);
    await loadProviders();
    report("接入配置已保存");
  } catch(error) {
    $("#settings-feedback").textContent=error.message;
    $("#settings-feedback").classList.add("error");
  } finally {providerSaving=false; busyButton(control,false);}
}

// Provider list and editor are separate surfaces; a native modal owns focus and stacking.
const configFormElement=$('#settings-form');const providerHost=elem('section','provider-host');providerHost.dataset.panel='connection';configFormElement.before(providerHost);configFormElement.removeAttribute('data-panel');configFormElement.classList.remove('provider-collapsed','provider-expanded');const providerDialog=elem('dialog','provider-dialog');providerDialog.setAttribute('aria-label','编辑服务商');providerDialog.append(configFormElement);document.body.append(providerDialog);
const providerGrid=elem('div','provider-grid');providerHost.append(providerGrid);const providerClose=elem('button','provider-close');providerClose.type='button';providerClose.setAttribute('aria-label','关闭服务商编辑');providerClose.append(svgIcon('close'));configFormElement.prepend(providerClose);let providerMode='new',providerSaving=false;
async function closeProvider(force=false){if(providerSaving)return;if(!force&&settingsDirty&&!await appConfirm('接口修改未保存，放弃修改？'))return;providerDialog.close();$('#api-key').value='';settingsDirty=false}
providerClose.onclick=()=>closeProvider();providerDialog.oncancel=e=>{e.preventDefault();closeProvider()};
function expandProvider(id,source,mode=id?'edit':'new'){providerMode=mode;$('#provider-edit').value=id;$('#provider-edit').onchange();const c=mode==='default'?state.settings:providerRows.find(x=>x.id===id)||{};for(const [field,value] of [['provider-name',c.name||''],['base-url',c.base_url||''],['model',c.model||''],['timeout',c.timeout||90],['system-prompt',c.system_prompt||''],['api-key-env',c.api_key_env||''],['registry-vendor',c.registry_vendor||'']])$('#'+field).value=value;$('#api-key').value='';$('#clear-key').checked=false;$('#key-status').textContent=c.has_key?'已保存，留空则保留':'可留空用于本地服务';$('#settings-feedback').textContent='';$('#settings-feedback').classList.remove('error');$('#provider-save').hidden=mode==='default';$('#save-settings').hidden=mode!=='default';$('#provider-delete').hidden=mode!=='edit';$('#provider-name').required=mode!=='default';$('#make-default').hidden=mode==='new'||state.settings.id===c.id; $('#registry-vendor')._refresh?.();$('.dialog-head h2').textContent=mode==='new'?'新增服务商':mode==='default'?'默认接口':c.name;settingsDirty=false;providerDialog.showModal();$('#provider-name').focus({preventScroll:true})}
function renderProviderCards(){providerGrid.replaceChildren();const heading=elem('div','provider-grid-heading');heading.append(elem('h2','','模型服务商'),elem('p','hint','新增或编辑独立接入，保存后即可在对话里切换。'));providerGrid.append(heading);for(const row of [{id:'',name:'新增服务商'},...providerRows]){const card=elem('button','provider-card');card.type='button';card.append(svgIcon(row.id?'canvas':'plus'),elem('strong','',row.name),chevron());card.onclick=()=>expandProvider(row.id,card);providerGrid.append(card)}const card=elem('button','provider-card');card.type='button';card.append(svgIcon('settings'),elem('strong','','默认接口'),chevron());card.onclick=()=>expandProvider('',card,'default');providerGrid.append(card)}
const previousLoadProviders=loadProviders;loadProviders=async function(){await previousLoadProviders();renderProviderCards()};renderProviderCards();
const providerToolbar = elem("div", "provider-toolbar");
const providerSearchInput = elem("input");
providerSearchInput.type = "search";
providerSearchInput.placeholder = "搜索服务商";
providerSearchInput.setAttribute("aria-label", "搜索服务商");
const providerAddButton = actionButton(
  "添加服务商",
  () => expandProvider("", providerAddButton, "new"),
  "primary",
);
providerAddButton.id = "provider-add";
providerAddButton.prepend(svgIcon("plus"));
providerToolbar.append(providerSearchInput, providerAddButton);
providerGrid.before(providerToolbar);
providerGrid.classList.add("provider-list");
providerSearchInput.oninput = () => renderProviderCards();
renderProviderCards = function () {
  providerGrid.replaceChildren();
  const kinds = {
    chat_api: "对话",
    image_api: "图片",
    video_api: "视频",
    multimodal_api: "多模态",
  };
  const query = providerSearchInput.value.trim().toLocaleLowerCase();
  const rows = providerRows.filter(
    (row) =>
      !query ||
      (row.name + " " + row.model + " " + row.base_url)
        .toLocaleLowerCase()
        .includes(query),
  );
  for (const row of rows) {
    const card = actionButton(
      "",
      () => expandProvider(row.id, card),
      "provider-card",
    );
    card.dataset.providerKey = (row.type || "chat_api") + "|" + row.id;
    const info = elem("span", "provider-card-info");
    info.dataset.i18nIgnore = "";
    info.append(
      elem("strong", "", row.name),
      elem("small", "", row.model || row.base_url || ""),
    );
    card.append(
      modelLogo(row.model || row.name),
      info,
      elem("span", "provider-kind", kinds[row.type] || "对话"),
      chevron(),
    );
    providerGrid.append(card);
  }
  if (!rows.length)
    providerGrid.append(
      elem(
        "p",
        "provider-empty",
        query ? "没有匹配的服务商。" : "添加一个服务商，即可开始使用模型。",
      ),
    );
  if (
    query &&
    !("默认接口 " + uiText("默认接口") + " " + (state.settings.model || ""))
      .toLocaleLowerCase()
      .includes(query)
  )
    return;
  const fallback = actionButton(
    "",
    () => state.settings.id ? expandProvider(state.settings.id, fallback, "default") : expandProvider("", fallback, "new"),
    "provider-card provider-default-card",
  );
  fallback.dataset.providerKey = "default";
  const info = elem("span", "provider-card-info");
  info.append(
    elem("strong", "", "默认接口"),
    elem("small", "", state.settings.name ? state.settings.name + " · " + state.settings.model : uiText("未配置模型")),
  );
  fallback.append(svgIcon("settings"), info, chevron());
  providerGrid.append(fallback);
};
// Provider-scoped model catalog: friendly names stay separate from API IDs.
let providerModelDraft = [],
  editingModelId = null;
const legacyModelRow = $("#model").closest("label");
legacyModelRow.classList.add("legacy-model-row");
$("#model").required = false;
const modelManager = elem("section", "model-manager");
legacyModelRow.after(modelManager);
const managerTop = elem("div", "model-manager-top");
managerTop.append(elem("strong", "", "模型列表"));
const fetchProviderModels = actionButton(
  "获取模型",
  fetchProviderModelList,
  "secondary",
);
fetchProviderModels.id = "fetch-provider-models";
const addProviderModel = actionButton("", commitProviderModel, "model-add");
addProviderModel.id = "add-provider-model";
addProviderModel.title = "添加模型";
addProviderModel.setAttribute("aria-label", "添加模型");
addProviderModel.append(svgIcon("plus"));
managerTop.append(fetchProviderModels, addProviderModel);
modelManager.append(managerTop);
const modelEntry = elem("div", "model-entry");
const aliasInput = elem("input");
aliasInput.id = "model-alias";
aliasInput.placeholder = "输入模型名称";
aliasInput.maxLength = 120;
aliasInput.setAttribute("aria-label", "模型显示名称");
const idLabel = elem("span", "", "ID:");
const modelIdInput = elem("input");
modelIdInput.id = "model-api-id";
modelIdInput.placeholder = "例如 gpt-6-astra";
modelIdInput.maxLength = 200;
modelIdInput.setAttribute("aria-label", "模型 API ID");
modelEntry.append(aliasInput, idLabel, modelIdInput);
modelManager.append(modelEntry);
const modelManagerFeedback = elem("p", "model-manager-feedback");
modelManagerFeedback.setAttribute("role", "status");
modelManager.append(modelManagerFeedback);
const providerModelsList = elem("div", "provider-models-list");
providerModelsList.setAttribute("role", "listbox");
providerModelsList.setAttribute("aria-label", "服务商模型列表");
modelManager.append(providerModelsList);
modelManager.append(
  elem(
    "p",
    "hint",
    "点击模型设为默认；编辑名称与 ID 后点击上方加号确认。保存服务商后生效。",
  ),
);
function resetModelEntry() {
  if (typeof editModelDetails === "function") editModelDetails();
  editingModelId = null;
  aliasInput.value = "";
  modelIdInput.value = "";
  addProviderModel.title = "添加模型";
  addProviderModel.setAttribute("aria-label", "添加模型");
  addProviderModel.replaceChildren(svgIcon("plus"));
}
function setDefaultProviderModel(id) {
  if (providerModelDraft.find(item=>item.id===id)?.enabled === false) {
    modelManagerFeedback.textContent="请先启用该模型。";
    return;
  }
  $("#model").value = id;
  settingsDirty = true;
  renderProviderModels();
  decorateModelNames();
}
function renderProviderModels() {
  providerModelsList.replaceChildren();
  for (const item of providerModelDraft) {
    const row = elem("div", "provider-model-item");
    row.setAttribute("role", "option");
    const active = $("#model").value === item.id;
    row.classList.toggle("active", active);
    row.setAttribute("aria-selected", String(active));
    const select = actionButton(
      "",
      () => setDefaultProviderModel(item.id),
      "provider-model-select",
    );
    select.append(
      modelLogo(item.id),
      elem("span", "provider-model-alias", item.name),
      elem("span", "provider-model-id", "(ID: " + item.id + ")"),
    );
    select.title = "设为默认：" + item.name;
    const edit = actionButton(
      "",
      () => {
        editingModelId = item.id;
        if (typeof editModelDetails === "function") editModelDetails(item);
        aliasInput.value = item.name;
        modelIdInput.value = item.id;
        addProviderModel.title = "确认修改";
        addProviderModel.setAttribute("aria-label", "确认模型修改");
        addProviderModel.replaceChildren(svgIcon("review"));
        aliasInput.focus();
      },
      "model-row-action",
    );
    edit.setAttribute("aria-label", "编辑模型 " + item.id);
    const pencil = svgIcon("note");
    pencil
      .querySelector("path")
      .setAttribute("d", "m4 17-1 4 4-1L20 7l-4-4L4 17Zm10-12 4 4");
    edit.append(pencil);
    const remove = actionButton(
      "",
      () => {
        providerModelDraft = providerModelDraft.filter((m) => m.id !== item.id);
        if ($("#model").value === item.id)
          $("#model").value = providerModelDraft.find(item=>item.enabled !== false)?.id || "";
        if (editingModelId === item.id) resetModelEntry();
        settingsDirty = true;
        renderProviderModels();
      },
      "model-row-action model-row-remove",
    );
    remove.setAttribute("aria-label", "删除模型 " + item.id);
    remove.append(svgIcon("close"));
    if (item.enabled === false) row.classList.add("disabled-model");
    row.append(select, edit, remove);
    providerModelsList.append(row);
  }
  if (!providerModelDraft.length)
    providerModelsList.append(
      elem(
        "p",
        "model-list-empty",
        "暂无模型。输入名称与 ID 后点击 +，或从接口获取。",
      ),
    );
}
async function commitProviderModel() {
  const pendingId = modelIdInput.value.trim();
  if (pendingId && typeof fillModelEntry === "function") await fillModelEntry();
  if (pendingId !== modelIdInput.value.trim()) return;
  const id = modelIdInput.value.trim(),
    name = aliasInput.value.trim() || id;
  modelManagerFeedback.textContent = "";
  if (!id) {
    modelManagerFeedback.textContent = "请填写模型 ID。";
    modelIdInput.focus();
    return;
  }
  const details =
    typeof readModelDetails === "function" ? readModelDetails() : {};
  if (!details) return;
  if (providerModelDraft.some((m) => m.id === id && m.id !== editingModelId)) {
    modelManagerFeedback.textContent = "此模型 ID 已存在。";
    return;
  }
  if (editingModelId) {
    providerModelDraft = providerModelDraft.map((m) =>
      m.id === editingModelId ? { ...m, ...details, id, name } : m,
    );
    if ($("#model").value === editingModelId) $("#model").value = id;
  } else {
    if (providerModelDraft.length >= 500) {
      modelManagerFeedback.textContent = "最多保存 500 个模型";
      return;
    }
    providerModelDraft.push({ ...details, id, name });
    if (!$("#model").value) $("#model").value = id;
  }
  settingsDirty = true;
  resetModelEntry();
  renderProviderModels();
}
for (const input of [aliasInput, modelIdInput])
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      commitProviderModel();
    }
  });
async function fetchProviderModelList() {
  const context =
    typeof modelAutofillContext === "function" ? modelAutofillContext() : null;
  busyButton(fetchProviderModels, true, "获取中…");
  modelManagerFeedback.textContent = "";
  try {
    const result = await api("/api/settings/models", "POST", configForm());
    if (context && (context !== modelAutofillContext() || !providerDialog.open))
      return;
    for (const id of result.models) {
      if (
        !providerModelDraft.some((m) => m.id === id) &&
        providerModelDraft.length < 500
      )
        providerModelDraft.push({ id, name: id });
    }
    if (!$("#model").value && providerModelDraft[0])
      $("#model").value = providerModelDraft[0].id;
    if (typeof hydrateProviderModels === "function")
      await hydrateProviderModels();
    settingsDirty = true;
    renderProviderModels();
    modelManagerFeedback.textContent =
      "读取到 " +
      result.models.length +
      " 个模型，已有名称保留；保存服务商后生效。";
  } catch (e) {
    modelManagerFeedback.textContent = e.message;
  } finally {
    busyButton(fetchProviderModels, false);
  }
}
const previousManagerExpandProvider = expandProvider;
expandProvider = function (id, source, mode = id ? "edit" : "new") {
  previousManagerExpandProvider(id, source, mode);
  const config =
    mode === "default"
      ? state.settings
      : providerRows.find((p) => p.id === id) || {};
  providerModelDraft = (config.models || []).map((m) => ({ ...m }));
  if (config.model && !providerModelDraft.some((m) => m.id === config.model))
    providerModelDraft.push({ id: config.model, name: config.model });
  resetModelEntry();
  modelManagerFeedback.textContent = "";
  renderProviderModels();
};
const previousManagerConfigForm = configForm;
configForm = function () {
  return {
    ...previousManagerConfigForm(),
    models: providerModelDraft.map((m) => ({ ...m })),
  };
};
// Model metadata remains scoped to the provider being edited.
const modelDetailFields = {};
const modelDetails = elem("div", "model-details-grid");
for (const [key, title, type] of [
  ["context_window", "上下文窗口（Token）", "number"],
  ["input_price", "输入价格 / 百万 Token", "number"],
  ["output_price", "输出价格 / 百万 Token", "number"],
  ["cached_input_price", "缓存读取价格 / 百万 Token", "number"],
  ["currency", "价格币种", "currency"],
  ["multimodal", "多模态输入", "multimodal"],
  ["kind", "模型用途", "kind"],
  ["max_output", "模型输出上限（Token）", "number"],
  ["reasoning", "推理能力", "reasoning"],
  ["reasoning_levels", "支持的推理档位", "text"],
]) {
  const label = elem("label", "", title);
  const input = elem(["number", "text"].includes(type) ? "input" : "select");
  input.id = "model-detail-" + key;
  if (type === "number") {
    input.type = "number";
    input.min =
      key === "context_window" ? "1024" : key === "max_output" ? "1" : "0";
    input.max = ["context_window", "max_output"].includes(key)
      ? "10000000"
      : "1000000";
    input.step = ["context_window", "max_output"].includes(key) ? "1" : "any";
    input.placeholder = "未配置";
  } else if (type === "text") {
    input.placeholder = "none, low, medium, high, xhigh, max";
    input.maxLength = 160;
  } else {
    const choices = {
      currency: [
        ["USD", "USD"],
        ["CNY", "CNY"],
        ["EUR", "EUR"],
        ["JPY", "JPY"],
      ],
      multimodal: [
        ["", "未指定"],
        ["true", "支持"],
        ["false", "仅文本"],
      ],
      kind: [
        ["auto", "跟随服务商"],
        ["chat", "对话"],
        ["image", "图片生成"],
        ["video", "视频生成"],
        ["other", "其他用途"],
      ],
      reasoning: [
        ["", "未指定"],
        ["true", "支持"],
        ["false", "不支持"],
      ],
    }[type];
    for (const [value, name] of choices) input.append(new Option(name, value));
  }
  input.addEventListener("change", () => {
    settingsDirty = true;
  });
  label.append(input);
  if (!["number", "text"].includes(type)) buildSelect(input);
  modelDetails.append(label);
  modelDetailFields[key] = input;
}
modelEntry.after(modelDetails);
modelDetails.after(
  elem(
    "p",
    "hint",
    "价格留空表示未知。上下文窗口用于自动路由。",
  ),
);
function editModelDetails(item = {}) {
  for (const [key, input] of Object.entries(modelDetailFields)) {
    const value = item[key] ?? ({ currency: "USD", kind: "auto" }[key] || "");
    input.value = Array.isArray(value) ? value.join(", ") : value;
    input._refresh?.();
  }
}
function readModelDetails() {
  const result = {};
  for (const [key, input] of Object.entries(modelDetailFields)) {
    if (!input.checkValidity()) {
      input.reportValidity();
      return null;
    }
    result[key] =
      input.type === "number"
        ? input.value === ""
          ? null
          : Number(input.value)
        : input.value;
  }
  result.multimodal =
    result.multimodal === "" ? null : result.multimodal === "true";
  result.reasoning =
    result.reasoning === "" ? null : result.reasoning === "true";
  result.reasoning_levels = result.reasoning_levels
    .split(/[,，\s]+/)
    .filter(Boolean);
  return result;
}
const modelEnabled = elem("input");
modelEnabled.type="checkbox";
const enabledLabel=elem("label","","启用模型");
enabledLabel.append(modelEnabled);
modelDetails.append(enabledLabel);
const toolCalling=elem("input");
toolCalling.type="checkbox";
const toolLabel=elem("label","","工具调用");
toolLabel.append(toolCalling);
modelDetails.append(toolLabel);
const tier=elem("select");
tier.replaceChildren(new Option("标准","standard"),new Option("高级","advanced"),new Option("旗舰","flagship"));
const tierLabel=elem("label","","模型档位");
tierLabel.append(tier);
modelDetails.append(tierLabel);
buildSelect(tier);
modelDetailFields.tier=tier;
const editOriginal=editModelDetails;
editModelDetails=function(item={}) {
  editOriginal(item);
  tier.value=item.tier || "advanced";
  tier._refresh?.();
  modelEnabled.checked=item.enabled !== false;
  toolCalling.checked=item.tool_calling !== false;
};
const readOriginal=readModelDetails;
readModelDetails=function() {
  const result=readOriginal();
  return result && {...result, enabled:modelEnabled.checked,tool_calling:toolCalling.checked};
};
const advancedModel=elem("details","model-advanced");
advancedModel.append(elem("summary","","模型规格"));
modelDetails.before(advancedModel);
advancedModel.append(modelDetails);
editModelDetails();

// Native protocol and provider capabilities are explicit per saved connection.
const adapterPanel = elem("fieldset", "settings-group");
adapterPanel.append(elem("legend", "", "模型专项适配"));
const adapterFields = {};
for (const [key, label, options] of [
  [
    "vendor",
    "厂商适配",
    [
      ["auto", "自动 · 官方域名"],
      ["generic", "通用兼容"],
      ["openai", "OpenAI"],
      ["deepseek", "DeepSeek"],
      ["anthropic", "Anthropic"],
      ["glm", "GLM / 智谱"],
    ],
  ],
  [
    "api_protocol",
    "请求协议",
    [
      ["chat", "Chat Completions"],
      ["responses", "Responses API"],
      ["messages", "Claude Messages"],
    ],
  ],
  [
    "cache_mode",
    "显式缓存策略",
    [
      ["auto", "自动"],
      ["off", "关闭客户端显式缓存"],
      ["5m", "Claude · 5 分钟"],
      ["1h", "Claude · 1 小时"],
    ],
  ],
  [
    "thinking_mode",
    "Claude 思考模式",
    [
      ["auto", "按模型自动选择"],
      ["adaptive", "Adaptive thinking"],
      ["budget", "固定思考预算"],
    ],
  ],
  [
    "verbosity",
    "Responses 回答详略",
    [
      ["default", "默认"],
      ["low", "简洁"],
      ["medium", "适中"],
      ["high", "详细"],
    ],
  ],
]) {
  const labelNode = elem("label", "", label),
    select = elem("select");
  select.id = "adapter-" + key;
  for (const [value, text] of options) select.append(new Option(text, value));
  select.onchange = () => {
    settingsDirty = true;
  };
  labelNode.append(select);
  adapterPanel.append(labelNode);
  adapterFields[key] = select;
  buildSelect(select);
}
for (const [key, label, value] of [
  ["max_output_tokens", "输出 Token 上限", 16384],
  ["thinking_budget", "Claude 固定思考预算", 4096],
]) {
  const labelNode = elem("label", "", label),
    input = elem("input");
  input.type = "number";
  input.min = "1024";
  input.max = key === "thinking_budget" ? "65536" : "131072";
  input.value = value;
  input.id = "adapter-" + key;
  input.oninput = () => {
    settingsDirty = true;
  };
  labelNode.append(input);
  adapterPanel.append(labelNode);
  adapterFields[key] = input;
}
adapterPanel.append(
  elem(
    "p",
    "hint",
    "Anthropic 适配使用 Messages 协议。DeepSeek 与 GLM 使用隐式缓存，关闭显式缓存不会关闭服务端自动缓存。代理接口可手动选择厂商，未知域名保持通用兼容。",
  ),
);
adapterPanel.append(
  elem(
    "p",
    "hint",
    "档位会按模型能力映射。强制思考模型选择“关闭”时使用最低档，实际参数请参阅模型适配说明。",
  ),
);
$("#system-prompt").closest("label").before(adapterPanel);
const beforeAdapterConfig = configForm;
configForm = function () {
  return {
    ...beforeAdapterConfig(),
    ...Object.fromEntries(
      Object.entries(adapterFields).map(([key, input]) => [
        key,
        input.type === "number" ? Number(input.value) : input.value,
      ]),
    ),
  };
};
const beforeAdapterExpand = expandProvider;
expandProvider = function (id, source, mode) {
  beforeAdapterExpand(id, source, mode);
  const config =
    providerMode === "default"
      ? state.settings
      : providerRows.find((row) => row.id === id) || {};
  for (const [key, input] of Object.entries(adapterFields)) {
    input.value =
      config[key] ??
      {
        vendor: "auto",
        api_protocol: "chat",
        cache_mode: "auto",
        thinking_mode: "auto",
        verbosity: "default",
        max_output_tokens: 16384,
        thinking_budget: 4096,
      }[key];
    input._refresh?.();
  }
  adapterPanel.hidden = config.type === "image_api" || config.type === "video_api";
};
// Reference metadata is shared with backend matching. Connection identity stays explicit.
const modelAutofillStatus = elem("p", "hint model-autofill-status");
modelAutofillStatus.setAttribute("role", "status");
modelEntry.after(modelAutofillStatus);
const useReferenceButton = actionButton(
  "使用参考规格",
  () => fillModelEntry(true),
  "secondary",
);
useReferenceButton.hidden = true;
modelAutofillStatus.after(useReferenceButton);
const chooseReferenceButton = actionButton(
  "选择参考厂商",
  () => {
    registryVendor.nextElementSibling.focus();
  },
  "secondary",
);
chooseReferenceButton.hidden = true;
useReferenceButton.after(chooseReferenceButton);
let modelMatchTicket = 0,
  modelMatchTimer,
  entryOriginId = "",
  entryAppliedId = "",
  autoAlias = "",
  entryOriginalValues = {};
const manuallyEditedModelFields = new Set();
for (const [key, input] of Object.entries(modelDetailFields)) {
  for (const event of ["input", "change"])
    input.addEventListener(event, () => manuallyEditedModelFields.add(key));
}
modelEnabled.addEventListener("change", () =>
  manuallyEditedModelFields.add("enabled"),
);
aliasInput.addEventListener("input", () =>
  manuallyEditedModelFields.add("name"),
);
const beforeAutofillDetails = editModelDetails;
editModelDetails = function (item = {}) {
  beforeAutofillDetails(item);
  modelMatchTicket++;
  entryOriginId = item.id || "";
  entryOriginalValues = { ...item };
  entryAppliedId = item.id || "";
  autoAlias = "";
  manuallyEditedModelFields.clear();
  modelAutofillStatus.textContent = "";
  useReferenceButton.hidden = true;
  chooseReferenceButton.hidden = true;
};
function modelAutofillContext() {
  return JSON.stringify([
    providerMode,
    $("#provider-edit").value,
    $("#base-url").value.trim(),
    registryVendor.value,
  ]);
}
async function lookupModelReferences(ids) {
  return api("/api/model-registry/match", "POST", {
    models: ids,
    base_url: $("#base-url").value.trim(),
    registry_vendor: registryVendor.value,
  });
}
function mergeModelReference(item, reference) {
  const next = { ...item };
  const priceKeys = ["input_price", "output_price", "cached_input_price"];
  const hasPrices = priceKeys.some((key) => item[key] != null);
  const protectedCurrency =
    hasPrices || (item.currency && item.currency !== "USD");
  const differentCurrency =
    protectedCurrency &&
    item.currency &&
    reference.currency &&
    item.currency !== reference.currency;
  for (const key of [...Object.keys(modelDetailFields), "enabled"]) {
    if (differentCurrency && priceKeys.includes(key)) continue;
    if (
      reference[key] !== undefined &&
      (next[key] == null ||
        (key === "kind" && next[key] === "auto") ||
        (key === "reasoning_levels" && !next[key].length))
    )
      next[key] = reference[key];
  }
  if (!protectedCurrency && reference.currency)
    next.currency = reference.currency;
  if (!next.name || next.name === next.id)
    next.name = reference.name || next.id;
  return next;
}
async function hydrateProviderModels() {
  if (!providerModelDraft.length || !providerDialog.open) return;
  const draft = providerModelDraft,
    context = modelAutofillContext();
  try {
    const result = await lookupModelReferences(draft.map((item) => item.id));
    if (
      !providerDialog.open ||
      context !== modelAutofillContext() ||
      draft !== providerModelDraft
    )
      return;
    const references = new Map(
      result.results
        .filter((item) => item.status === "matched")
        .map((item) => [item.id, item.model]),
    );
    const enriched = draft.map((item) =>
      references.has(item.id)
        ? mergeModelReference(item, references.get(item.id))
        : item,
    );
    if (JSON.stringify(draft) !== JSON.stringify(enriched)) {
      providerModelDraft = enriched;
      settingsDirty = true;
      renderProviderModels();
      modelManagerFeedback.textContent =
        uiText("已补全参考规格，保存服务商后生效。");
    }
  } catch (error) {
    if (context === modelAutofillContext() && providerDialog.open)
      modelManagerFeedback.textContent = error.message;
  }
}
async function fillModelEntry(force = false) {
  clearTimeout(modelMatchTimer);
  const id = modelIdInput.value.trim(),
    context = modelAutofillContext(),
    ticket = ++modelMatchTicket;
  if (!id) {
    modelAutofillStatus.textContent = "";
    useReferenceButton.hidden = true;
    chooseReferenceButton.hidden = true;
    return;
  }
  try {
    const result = await lookupModelReferences([id]);
    if (
      ticket !== modelMatchTicket ||
      id !== modelIdInput.value.trim() ||
      context !== modelAutofillContext() ||
      !providerDialog.open
    )
      return;
    const match = result.results[0];
    if (!entryAppliedId && !entryOriginId) {
      for (const [key, input] of Object.entries(modelDetailFields)) {
        const initial =
          { currency: "USD", kind: "auto", tier: "advanced" }[key] || "";
        if (input.value !== "" && input.value !== initial)
          manuallyEditedModelFields.add(key);
      }
      if (!modelEnabled.checked) manuallyEditedModelFields.add("enabled");
    }
    chooseReferenceButton.hidden = match.status !== "ambiguous";
    useReferenceButton.hidden = match.status !== "matched";
    if (entryAppliedId && id !== entryAppliedId) {
      for (const [key, input] of Object.entries(modelDetailFields))
        if (!manuallyEditedModelFields.has(key)) {
          const value =
            (id === entryOriginId ? entryOriginalValues[key] : undefined) ??
            ({ currency: "USD", kind: "auto", tier: "advanced" }[key] || "");
          input.value = Array.isArray(value) ? value.join(", ") : String(value);
          input._refresh?.();
        }
      if (!manuallyEditedModelFields.has("enabled"))
        modelEnabled.checked =
          id === entryOriginId ? entryOriginalValues.enabled !== false : true;
    }
    entryAppliedId = id;
    if (match.status !== "matched") {
      if (
        aliasInput.value === autoAlias &&
        !manuallyEditedModelFields.has("name")
      )
        aliasInput.value = "";
      modelAutofillStatus.textContent = uiText(
        match.status === "ambiguous"
          ? "同名模型存在多份规格，请选择参考厂商。"
          : "未找到参考规格，可手动填写。",
      );
      return;
    }
    const reference = match.model;
    const priceKeys = ["input_price", "output_price", "cached_input_price"];
    const originalPricing =
      id === entryOriginId &&
      priceKeys.some((key) => entryOriginalValues[key] != null);
    const editedPricing = priceKeys.some(
      (key) =>
        manuallyEditedModelFields.has(key) &&
        modelDetailFields[key].value !== "",
    );
    const currencyClash =
      !force &&
      reference.currency &&
      modelDetailFields.currency.value !== reference.currency &&
      (originalPricing ||
        editedPricing ||
        manuallyEditedModelFields.has("currency"));
    for (const [key, input] of Object.entries(modelDetailFields)) {
      if (currencyClash && (priceKeys.includes(key) || key === "currency"))
        continue;
      const blank =
        input.value === "" || (key === "kind" && input.value === "auto");
      if (
        reference[key] === undefined ||
        (!force &&
          (manuallyEditedModelFields.has(key) ||
            (id === entryOriginId &&
              !blank &&
              !(key === "currency" && !originalPricing))))
      )
        continue;
      const value = reference[key];
      input.value = Array.isArray(value)
        ? value.join(", ")
        : value == null
          ? ""
          : String(value);
      input._refresh?.();
    }
    if (
      reference.enabled !== undefined &&
      (force || (!entryOriginId && !manuallyEditedModelFields.has("enabled")))
    )
      modelEnabled.checked = reference.enabled !== false;
    if (
      !manuallyEditedModelFields.has("name") &&
      (!aliasInput.value ||
        aliasInput.value === id ||
        aliasInput.value === autoAlias)
    ) {
      aliasInput.value = reference.name || id;
      autoAlias = aliasInput.value;
    }
    if (force) manuallyEditedModelFields.clear();
    modelDetails.closest("details").open = true;
    settingsDirty = true;
    modelAutofillStatus.textContent =
      uiText("已匹配参考规格，手动修改会保留。价格请以服务商为准。") +
      " · " +
      match.matches.map((item) => item.provider_name).join(" / ");
  } catch (error) {
    if (ticket === modelMatchTicket && context === modelAutofillContext())
      modelAutofillStatus.textContent = error.message;
  }
}
modelIdInput.addEventListener("input", () => {
  modelMatchTicket++;
  clearTimeout(modelMatchTimer);
  modelMatchTimer = setTimeout(fillModelEntry, 220);
});
for (const input of [registryVendor, $("#base-url")])
  input.addEventListener("change", () => {
    modelMatchTicket++;
    hydrateProviderModels();
    if (modelIdInput.value.trim()) fillModelEntry();
  });
const beforeAutofillExpand = expandProvider;
expandProvider = function (...args) {
  beforeAutofillExpand(...args);
};
providerDialog.addEventListener("close", () => {
  modelMatchTicket++;
  clearTimeout(modelMatchTimer);
});

const previousManagerSaveProvider = saveProviderEditor;
saveProviderEditor = async function (makeDefault) {
  const context =
    typeof modelAutofillContext === "function" ? modelAutofillContext() : null;
  if (aliasInput.value.trim() || modelIdInput.value.trim()) {
    await commitProviderModel();
    if (aliasInput.value.trim() || modelIdInput.value.trim()) return;
  }
  if (typeof hydrateProviderModels === "function")
    await hydrateProviderModels();
  if (context && (context !== modelAutofillContext() || !providerDialog.open))
    return;
  await previousManagerSaveProvider(makeDefault);
};
$("#provider-save").onclick = saveProviderEditor;
$("#save-settings").onclick = (e) => {
  e.preventDefault();
  saveProviderEditor();
};

// Provider command area and scrollable editor from features/ui-components.js.
{
  // Keep one primary save action in the dialog command area.
  const footer = configFormElement.querySelector(".dialog-footer");
  const name = document.querySelector("#provider-name");
  const nameField = elem(
    "label",
    "provider-name-field ui-field-group",
    "服务商名称",
  );
  name.before(nameField);
  nameField.append(name);
  const save = document.querySelector("#provider-save");
  save.classList.remove("secondary");
  save.classList.add("primary");
  footer.prepend(document.querySelector("#provider-delete"));
  footer.append(save);
  const providerHeading = configFormElement.querySelector(".dialog-head");
  const providerBody = elem("div", "provider-dialog-body");
  for (const child of [...configFormElement.children]) {
    if (
      child !== providerHeading &&
      child !== footer &&
      !child.classList.contains("provider-close")
    )
      providerBody.append(child);
  }
  footer.before(providerBody);

  providerDialog.classList.add("ui-dialog");
  configFormElement.querySelector(".provider-manager > label").hidden = true;
  configFormElement.querySelector(".provider-manager > .hint")?.remove();
  providerBody.querySelector(":scope > .dialog-intro")?.remove();
  const openProvider = expandProvider;
  expandProvider = function(id,source,mode) {
    openProvider(id,source,mode);
    providerBody.scrollTop = 0;
    if (providerMode === "default") $("#base-url").focus({preventScroll:true});
  };
}
configFormElement.onsubmit=event=>{event.preventDefault();void saveProviderEditor();};
configFormElement.addEventListener("input",()=>{settingsDirty=true;});
$("#provider-delete").onclick=async()=>{
  if (providerSaving || !await appConfirm("删除这个服务商配置？")) return;
  try {
    await rpc("studio.deleteProvider",$("#provider-edit").value);
    await closeProvider(true);
    await loadProviders();
    report("服务商已删除");
  } catch(error) {$("#settings-feedback").textContent=error.message;}
};
$("#make-default").onclick=()=>saveProviderEditor(true);
$("#test-api").onclick=fetchProviderModelList;
$("#get-models").onclick=fetchProviderModelList;
// Match the protocol selection behavior in AstraAgent model-adapters.js.
adapterFields.vendor.addEventListener("change", () => {
  if (adapterFields.vendor.value === "anthropic") {
    adapterFields.api_protocol.value = "messages";
    adapterFields.api_protocol._refresh?.();
  }
});
document.querySelectorAll("select").forEach(buildSelect);
function theme(){
  const system=matchMedia("(prefers-color-scheme: dark)").matches;
  let mode;
  let motion = true;
  try {
    mode=JSON.parse(localStorage.getItem("zf.workbench.pref.theme"));
    motion = JSON.parse(localStorage.getItem("zf.workbench.pref.motion")) !== false;
  } catch {}
  document.documentElement.dataset.theme=mode==="dark" || ((!mode || mode==="system")&&system) ? "dark":"light";
  document.documentElement.dataset.motion = motion ? "on" : "off";
}
theme();
matchMedia("(prefers-color-scheme: dark)").addEventListener("change",theme);
function download(name,data) {
  const anchor=elem("a");
  anchor.download=name;
  anchor.href=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:"application/json"}));
  anchor.click();
  setTimeout(()=>URL.revokeObjectURL(anchor.href),1000);
}
async function exportedProfiles() {
  const result=await rpc("studio.providerList");
  return result.profiles.map(item=>item.profile);
}
$("#export-json").onclick=async()=>{try{download("provider-config.json",await exportedProfiles());}catch(error){report(error.message);}};
$("#export-router").onclick=async()=>{try{download("router-models.json",toRouterModels(await exportedProfiles()));}catch(error){report(error.message);}};
$("#profiles-import").onchange=async event=>{
  const file=event.target.files[0];
  event.target.value="";
  if (!file) return;
  try {
    if (file.size>4*1024*1024) throw new Error("配置文件超过 4 MiB。");
    const items=JSON.parse(await file.text());
    if (!Array.isArray(items) || items.length>100) throw new Error("配置 JSON 必须是最多 100 项的数组。");
    const imported=items.map(validateProvider);
    let count=0;
    const profiles=await exportedProfiles();
    const merged=new Map(profiles.map(item=>[item.id,item]));
    for (const item of imported) {
      if (merged.has(item.id)) continue;
      merged.set(item.id,item);
      count++;
    }
    if (count) await rpc("studio.save",[...merged.values()]);
    await loadProviders();
    report("新增 "+count+" 个服务商，保留已有配置。");
  } catch(error) {report(error.message);}
};
try {
  const response=await fetch("/astra/models/registry.json");
  registry=(await response.json()).providers;
  registryVendor.replaceChildren(new Option("自动 · 官方域名",""),...registry.map(row=>new Option(row.name,row.id)));
  await loadProviders();
} catch(error) {report(error.message);}
