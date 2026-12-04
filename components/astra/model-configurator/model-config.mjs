const protocols = ["chat", "messages", "responses"];
const tiers = ["standard", "advanced", "flagship"];
const currencies = ["USD", "CNY", "EUR", "JPY"];
const kinds = ["chat", "image", "video", "other"];

function text(value, limit, label) {
  if (typeof value !== "string" || !value.trim() || value.trim().length > limit ||
      /[\u0000-\u001f\u007f]/.test(value)) throw new Error(label + "无效。");
  return value.trim();
}

function integer(value, low, high, label) {
  const number = Number(value);
  if (!Number.isInteger(number) || number < low || number > high) throw new Error(label + "超出范围。");
  return number;
}

function enumerate(value, allowed, label) {
  if (!allowed.includes(value)) throw new Error(label + "无效。");
  return value;
}

function price(value) {
  if (value == null || value === "") return null;
  const number = Number(value);
  if (!Number.isFinite(number) || number < 0 || number > 1_000_000) throw new Error("价格无效。");
  return number;
}

function flag(value, fallback) {
  if (value == null) return fallback;
  if (typeof value !== "boolean") throw new Error("模型能力必须是布尔值。");
  return value;
}

export function model(input) {
  const id = text(input.id, 200, "模型 ID");
  const context = input.context_window;
  return {
    id, name: text(input.name || id, 120, "显示名称"),
    kind: enumerate(input.kind ?? "chat", kinds, "模型用途"),
    tier: enumerate(input.tier ?? "advanced", tiers, "模型档位"),
    context_window: context == null || context === "" ? 0 : integer(context, 0, 10_000_000, "上下文"),
    currency: enumerate(input.currency ?? "USD", currencies, "价格币种"),
    input_price: price(input.input_price),
    output_price: price(input.output_price),
    cached_input_price: price(input.cached_input_price),
    max_output: input.max_output ? integer(input.max_output,1,10000000,"最大输出") : null,
    reasoning: input.reasoning == null || input.reasoning === "" ? null : input.reasoning === true || input.reasoning === "true",
    reasoning_levels: typeof input.reasoning_levels === "string"
      ? input.reasoning_levels.split(/[,\s]+/).filter(Boolean)
      : input.reasoning_levels ?? [],
    multimodal: flag(input.multimodal, false),
    tool_calling: flag(input.tool_calling, false),
    enabled: flag(input.enabled, true),
  };
}

export function provider(input) {
  const id = text(input.id, 80, "配置 ID");
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(id)) throw new Error("配置 ID 请使用字母、数字、点、下划线或短横线。");
  let endpoint;
  try { endpoint = new URL(input.base_url); } catch { throw new Error("接口地址必须是绝对 URL。"); }
  const loopback = ["localhost", "127.0.0.1", "[::1]"].includes(endpoint.hostname);
  if (!(endpoint.protocol === "https:" || (endpoint.protocol === "http:" && loopback)) ||
      endpoint.username || endpoint.password || endpoint.search || endpoint.hash) {
    throw new Error("使用 HTTPS 或本机 HTTP 地址，并移除 URL 中的凭据、查询参数和片段。");
  }
  const api_key_env = input.api_key_env?.trim() || "";
  if (api_key_env && !/^[A-Za-z_][A-Za-z0-9_]{0,127}$/.test(api_key_env)) throw new Error("环境变量名称无效。");
  const models = input.models.map(model);
  if (!models.length || models.length > 500 || new Set(models.map(item => item.id)).size !== models.length) {
    throw new Error("请配置 1 至 500 个 ID 唯一的模型。");
  }
  const modelId = input.model || models.find(item => item.enabled)?.id;
  if (!models.some(item => item.id === modelId && item.enabled)) throw new Error("默认模型必须存在且已启用。");
  return {
    id, name: text(input.name || id, 120, "配置名称"),
    base_url: endpoint.href.replace(/\/$/, ""),
    api_protocol: enumerate(input.api_protocol ?? "chat", protocols, "接口协议"),
    astra:input.astra ?? {},
    registry_vendor: input.registry_vendor ?? "", system_prompt: String(input.system_prompt ?? "").slice(0,12000),
    api_key_env, timeout_secs: integer(input.timeout_secs ?? 120, 1, 3600, "超时"),
    model: modelId, models,
  };
}

export function upsertModel(models, draft, previousId = "") {
  const next = model(draft);
  if (models.some(item => item.id === next.id && item.id !== previousId)) throw new Error("模型 ID 已存在。");
  const index = models.findIndex(item => item.id === previousId);
  if (index < 0 && models.length >= 500) throw new Error("最多保存 500 个模型。");
  const items = [...models];
  if (index < 0) items.push(next);
  else items[index] = next;
  return items;
}

export function addDiscoveredModels(models, result) {
  if (!Array.isArray(result)) throw new Error("模型列表格式不正确。");
  const seen = new Set(models.map(item => item.id));
  const items = [...models];
  for (const candidate of result) {
    if (items.length === 500) break;
    const id = typeof candidate === "string" ? candidate : candidate?.id;
    if (typeof id !== "string" || !id.trim() || id.trim().length > 200 ||
        /[\u0000-\u001f\u007f]/.test(id) || seen.has(id.trim())) continue;
    items.push(model({ id }));
    seen.add(id.trim());
  }
  return items;
}

export function toRustToml(providers) {
  const valid = providers.map(provider);
  if (!valid.length) throw new Error("先保存一个服务商。");
  if (new Set(valid.map(item => item.id)).size !== valid.length) throw new Error("配置 ID 重复。");
  return valid.map((item, index) => {
    const selected = item.models.find(entry => entry.id === item.model);
    if (selected.kind !== "chat") {
      throw new Error("朱峰目前的 Chat 入口无法直接使用配置 " + item.id + " 的默认模型或协议。");
    }
    const env = item.api_key_env ? "\napi_key_env = " + JSON.stringify(item.api_key_env) : "";
    return "[[providers]]\nid = " + JSON.stringify(item.id) +
      "\nkind = " + JSON.stringify(({messages:"anthropic",responses:"responses"}[item.api_protocol] ?? "openai")) +
      "\nbase_url = " + JSON.stringify(item.base_url) + "\nmodel = " + JSON.stringify(item.model) +
      env + "\ndefault = " + (index === 0) + "\ntimeout_secs = " + item.timeout_secs;
  }).join("\n\n") + "\n";
}

export function toRouterModels(providers) {
  return providers.map(provider).flatMap(item => item.models.map(({ name, ...entry }) => ({
    ...entry, provider: item.id,
  })));
}
