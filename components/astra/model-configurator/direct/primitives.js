// Extracted from AstraAgent studio.js, identity.js, experience.js and app.js.
import {element as elem} from "/content.js";
const iconPaths = {
  chat: 'M7 4h10a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4h-6l-5 3v-3a4 4 0 0 1-3-4V8a4 4 0 0 1 4-4Z',
  canvas: 'M10.6 3.6a2 2 0 0 1 2.8 0l7 7a2 2 0 0 1 0 2.8l-7 7a2 2 0 0 1-2.8 0l-7-7a2 2 0 0 1 0-2.8Z',
  settings: 'M4 7h4m4 0h8M4 17h8m4 0h4M8 7a2 2 0 1 0 4 0 2 2 0 0 0-4 0Zm4 10a2 2 0 1 0 4 0 2 2 0 0 0-4 0Z',
  sun: 'M12 2.8v2m0 14.4v2M2.8 12h2m14.4 0h2M5.5 5.5l1.4 1.4m10.2 10.2 1.4 1.4m-13 0 1.4-1.4M17.1 6.9l1.4-1.4M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z',
  plus: 'M12 5v14M5 12h14',
  minus: 'M5 12h14',
  send: 'M12 20V4m-6 6 6-6 6 6',
  stop: 'M8 5h8a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3Z',
  review: 'M9 5H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M10 3h4a1 1 0 0 1 1 1v2H9V4a1 1 0 0 1 1-1Zm-1 10 2 2 4-4',
  tools: 'm4 20 9-9m-3-3a5 5 0 0 1 6-6l-2 3 2 2 3-2a5 5 0 0 1-6 6m-8 3-2 2a2 2 0 0 0 3 3l2-2',
  close: 'm6.5 6.5 11 11m0-11-11 11',
  chevron: 'm7 10 5 5 5-5',
  note: 'M7 3h7l5 5v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm7 0v5h5M9 12h6m-6 4h6',
  link: 'm9 15 6-6m-7 4-2 2a3.5 3.5 0 0 0 5 5l3-3m-4-10 3-3a3.5 3.5 0 0 1 5 5l-2 2',
  clip: 'm8.5 13 6-6a2.5 2.5 0 0 1 3.5 3.5l-7.5 7.5a4 4 0 0 1-5.7-5.7l8.3-8.3',
  code: 'm8 7-5 5 5 5m8-10 5 5-5 5m-3-13-2 16',
  folder: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z',
  terminal: 'M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm1 5 3 3-3 3m6 0h4',
  copy: 'M10 9h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2ZM4 16V5a2 2 0 0 1 2-2h9',
  like: 'M7 10H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h2Zm0 0 4-6a2 2 0 0 1 3 2l-1 4h5a2 2 0 0 1 2 2l-1 6a2 2 0 0 1-2 2H7',
  speaker: 'M4 9h4l5-4v14l-5-4H4Zm12.5-1a6 6 0 0 1 0 8m2.5-10a9 9 0 0 1 0 12',
  share: 'M12 15V3m-4 4 4-4 4 4M5 12v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  back: 'M20 12H4m6-6-6 6 6 6',
  forward: 'M4 12h16m-6-6 6 6-6 6',
  panel: 'M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm3 0v16',
  'panel-right': 'M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm9 0v16',
  maximize: 'M7 5h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2Z',
  window: 'M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm-3 5h18',
  download: 'M12 3v12m-4-4 4 4 4-4M5 17v2a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2',
  archive: 'M5 4h14a2 2 0 0 1 2 2v2H3V6a2 2 0 0 1 2-2Zm0 4v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8m-9 4h4',
  pin: 'm14 3 7 7-4 1-4 4v3l-7-7h3l4-4Zm-4 11-5 5',
  search: 'M16.5 16.5 21 21m-2.5-10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z',
  history: 'M4 11a8 8 0 1 1 2 7m-2-7V5m0 6h6m2-3v4l3 2',
  refresh: 'M20 10a8 8 0 0 0-14-4l-2 2m0-5v5h5m-5 6a8 8 0 0 0 14 4l2-2m0 5v-5h-5',
  image: 'M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm-3 12 5-5 4 4 3-3 6 6m-5-9h.01',
  list: 'M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01',
  mic: 'M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0Zm-3 6a6 6 0 0 0 12 0m-6 6v3m-3 0h6',
  trash: 'M4 6h16m-13 0 1 13a2 2 0 0 0 2 2h4a2 2 0 0 0 2-2l1-13M9 6V5a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v1m-5 4v6m4-6v6',
  plugin: 'M4 7a2 2 0 0 1 2-2h3a3 3 0 0 1 6 0h3a2 2 0 0 1 2 2v3a3 3 0 0 0 0 6v3a2 2 0 0 1-2 2h-3a3 3 0 0 0-6 0H6a2 2 0 0 1-2-2v-3a3 3 0 0 0 0-6Z',
  palette: 'M12 3a9 9 0 1 0 0 18h1.5a1.5 1.5 0 0 0 1-2.6 1.4 1.4 0 0 1 1-2.4H18a3 3 0 0 0 3-3 9 9 0 0 0-9-10ZM7.5 12H7.51M9 7.5h.01m5-.4h.01m3 3h.01',
  cube: 'm12 3 8 4.5v9L12 21l-8-4.5v-9Zm-8 4.5 8 4.5 8-4.5M12 12v9',
  edit: 'm5 16-1 4 4-1 11-11a2 2 0 0 0-3-3Zm9-9 3 3',
  home: 'm3 11 7.6-6.8a2 2 0 0 1 2.8 0L21 11m-16-1.5V18a2 2 0 0 0 2 2h3v-5h4v5h3a2 2 0 0 0 2-2V9.5',
  library: 'M6 5h2v14H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2Zm5 0v14m3-14 3-.6 3 14-3 .6Z',
  profile: 'M16 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM4 20a8 6 0 0 1 16 0',
  schedule: 'M6 5h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3Zm-3 5h18M8 3v4m8-4v4m-7 9 2 2 4-4',
  target: 'M20 12a8 8 0 1 1-8-8m4 8a4 4 0 1 1-4-4m0 4 7-7m-1-2 1 2 2 1',
};
Object.assign(iconPaths, {
  document: iconPaths.note, images: iconPaths.image, theme: iconPaths.sun, plugins: iconPaths.plugin,
});
function makeGlyph(pathData, strokeWidth) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  for (const [attribute, value] of Object.entries({
    viewBox: '0 0 24 24', class: 'ui-icon', fill: 'none', stroke: 'currentColor',
    'stroke-width': strokeWidth, 'stroke-linecap': 'round', 'stroke-linejoin': 'round',
    'aria-hidden': 'true', focusable: 'false',
  })) svg.setAttribute(attribute, value);
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', pathData);
  svg.append(path);
  return svg;
}
function svgIcon(name) {
  return makeGlyph(Object.hasOwn(iconPaths, name) ? iconPaths[name] : iconPaths.note, name === 'more' ? '2.8' : '1.85');
}
const modelLogoRules=[
 [/deepseek|深度求索/i,'deepseek-color','DeepSeek'],
 [/claude|anthropic|(?:^|[\/_ .-])(?:sonnet|opus|haiku)(?:[\/_ .-]|$)/i,'claude-color','Anthropic'],
 [/glm|zhipu|智谱|(?:^|[\/_ .-])z[.-]?ai(?:[\/_ .-]|$)/i,'zhipu-color','Zhipu / GLM'],
 [/mimo|xiaomi|小米/i,'xiaomimimo','Xiaomi MiMo'],
 [/hunyuan|混元|tencent/i,'hunyuan-color','Tencent Hunyuan'],
 [/minimax|mini[-_ ]max|abab|海螺/i,'minimax-color','MiniMax'],
 [/gemini|gemma|google|nano[-_ ]banana/i,'gemini-color','Google Gemini'],
 [/qwen|qwq|qvq|通义|千问|alibaba/i,'qwen-color','Qwen'],
 [/grok|xai|x-ai/i,'grok','xAI'],
 [/mistral|mixtral|codestral|devstral|ministral/i,'mistral-color','Mistral'],
 [/llama|meta/i,'meta-color','Meta'],
 [/kimi|moonshot|月之暗面/i,'moonshot','Moonshot'],
 [/doubao|豆包|seed[-_ ](?:1|2)/i,'doubao-color','Doubao'],
 [/baichuan|百川/i,'baichuan-color','Baichuan'],
 [/wenxin|ernie|文心/i,'wenxin-color','Wenxin'],
 [/stepfun|step[-_ ]?[123]|阶跃星辰/i,'stepfun-color','StepFun'],
 [/(?:^|[\/_ .-])yi(?:[\/_ .-]|$)|零一万物|01[.-]?ai/i,'yi-color','01.AI'],
 [/internlm|书生/i,'internlm-color','InternLM'],
 [/nemotron|nvidia/i,'nvidia-color','NVIDIA'],
 [/cohere|command[-_ ](?:r|a)/i,'cohere-color','Cohere'],
 [/longcat|龙猫/i,'longcat-color','LongCat'],
 [/(?:^|[\/_ .-])ling(?:[\/_ .-]|$)|百灵/i,'ling-color','Ling'],
 [/ollama/i,'ollama','Ollama'],
 [/gpt|chatgpt|openai|(?:^|[\/_-])o[134](?:[\/_-]|$)/i,'openai','OpenAI']
];
function modelVendor(name){return modelLogoRules.find(([rule])=>rule.test(name||''))||[null,null,'其他模型']}
function modelLogo(name){const [,file,vendor]=modelVendor(name);if(file){const img=elem('img','model-logo');img.src='/astra/models/icons/'+file+'.svg';img.alt=vendor;img.title=vendor;img.draggable=false;img.onerror=()=>img.replaceWith(modelLogo(''));if(file==='openai'||file==='grok'||file==='moonshot'||file==='ollama'||file==='xiaomimimo')img.classList.add('monochrome-logo');return img}const svg=svgIcon('cube');svg.classList.add('model-logo','cube-model-logo');svg.setAttribute('aria-label','默认模型');return svg}
function chevron(){const svg=svgIcon('chevron');svg.classList.add('chevron');return svg}
function busyButton(button,busy,label){if(busy){button.dataset.label=button.textContent;button.textContent=label||'处理中…'}else button.textContent=button.dataset.label;button.disabled=busy}
export {elem,svgIcon,modelLogo,chevron,busyButton};
export function actionButton(text,action,kind) {
  const button=elem("button",kind,text);
  button.type="button";
  button.addEventListener("click",action);
  return button;
}
