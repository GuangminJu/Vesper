// Extracted from AstraAgent (MIT). No network calls; the host owns persistence and submission.
let iuiViewNumber = 0;
const iuiText = value => value;

function elem(tag, className = '', content = '') {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.textContent = content;
  return node;
}
function iuiButton(label, callback, className = '') {
  const button = elem('button', className, label);
  button.type = 'button';
  button.onclick = callback;
  return button;
}
function iuiNumber(value) {
  return typeof value === 'number' ? new Intl.NumberFormat(undefined, {maximumFractionDigits: 6}).format(value) : String(value ?? '');
}
function iuiChange(entry, path, value) {
  entry.saved = {...entry.saved, [path]: value};
  entry.onChange(Object.freeze({[path]: value}));
  iuiRefresh(entry);
}

function iuiRefresh(entry) {
  const {view, data} = entry;
  for (const {input, path, option, output, feedback, block} of view.controls) {
    const value = entry.saved[path];
    if (input.type === 'checkbox') input.checked = value === true;
    else if (input.type === 'radio') input.checked = value === option;
    else if (input !== input.ownerDocument.activeElement) input.value = value ?? '';
    if (output) output.textContent = iuiNumber(value);
    if (feedback) {
      const item = block.items.find(candidate => candidate.id === value);
      feedback.textContent = item ? (item.correct ? '回答正确' : '再想一想') + ' ' + item.description : '';
    }
  }
  for (const [id, elements] of view.outputs) {
    elements.forEach((output, index) => {
      const result = data.outputs?.[id]?.[index];
      output.textContent = result?.value == null ? '填写有效数值后显示结果' :
        iuiNumber(result.value) + (result.unit ? ' ' + result.unit : '');
    });
  }
}
function iuiLabel(label, input) {
  const field = elem('label', 'iui-field');
  field.append(elem('span', '', label), input);
  return field;
}
function iuiTable(block, section) {
  const filter = elem('input');
  filter.type = 'search'; filter.placeholder = iuiText('筛选表格'); filter.setAttribute('aria-label', filter.placeholder);
  const scroll = elem('div', 'iui-table-scroll'); scroll.tabIndex = 0; scroll.setAttribute('aria-label', block.title || iuiText('数据表格'));
  const table = elem('table'), head = elem('thead'), heading = elem('tr'), body = elem('tbody');
  const caption = elem('caption', 'sr-only', block.title || iuiText('数据表格'));
  let sort = -1, ascending = true;
  function draw() {
    let rows = block.rows.filter(row => row.some(cell => String(cell ?? '').toLocaleLowerCase().includes(filter.value.toLocaleLowerCase())));
    if (sort >= 0) rows = rows.slice().sort((a, b) => (typeof a[sort] === 'number' && typeof b[sort] === 'number' ? a[sort] - b[sort] : String(a[sort] ?? '').localeCompare(String(b[sort] ?? ''), undefined, {numeric: true})) * (ascending ? 1 : -1));
    body.replaceChildren();
    for (const row of rows) { const tr = elem('tr'); for (const cell of row) tr.append(elem('td', '', iuiNumber(cell))); body.append(tr); }
    if (!rows.length) { const cell = elem('td', '', iuiText('没有匹配结果')); cell.colSpan = block.columns.length; const row = elem('tr'); row.append(cell); body.append(row); }
    [...heading.children].forEach((cell, index) => {
      if (sort === index) cell.setAttribute('aria-sort', ascending ? 'ascending' : 'descending');
      else cell.removeAttribute('aria-sort');
    });
  }
  block.columns.forEach((column, index) => {
    const cell = elem('th'); cell.scope = 'col';
    const button = iuiButton(column, () => { ascending = sort === index ? !ascending : true; sort = index; draw(); });
    button.setAttribute('aria-label', column); cell.append(button); heading.append(cell);
  });
  filter.oninput = draw;
  head.append(heading); table.append(caption, head, body); scroll.append(table); section.append(filter, scroll); draw();
}
function iuiChart(block, section) {
  const toggles = elem('div', 'iui-chart-legend'), plot = elem('div', 'iui-chart');
  const visible = new Set(block.series.map((_, index) => index));
  function draw() {
    plot.replaceChildren();
    const maximum = Math.max(1, ...block.series.flatMap((series, index) => visible.has(index) ? series.values.map(Math.abs) : []));
    block.labels.forEach((label, index) => {
      const row = elem('div', 'iui-chart-row'); row.append(elem('span', 'iui-chart-label', label));
      const bars = elem('div', 'iui-chart-bars');
      block.series.forEach((series, number) => {
        if (!visible.has(number)) return;
        const value = series.values[index], line = elem('div', 'iui-chart-line');
        const track = elem('div', 'iui-chart-track'), bar = elem('span', 'iui-chart-bar');
        bar.style.setProperty('--bar-width', Math.abs(value) / maximum * 50 + '%');
        bar.dataset.negative = String(value < 0); bar.dataset.series = number % 6;
        track.append(bar); line.append(track, elem('span', 'iui-chart-value', series.label + ' ' + iuiNumber(value))); bars.append(line);
      });
      row.append(bars); plot.append(row);
    });
  }
  block.series.forEach((series, index) => {
    const button = iuiButton(series.label, () => { if (visible.has(index)) visible.delete(index); else visible.add(index); button.setAttribute('aria-pressed', String(visible.has(index))); plot.dataset.updated = ''; draw(); });
    button.setAttribute('aria-pressed', 'true'); toggles.append(button);
  });
  section.append(toggles, plot); draw();
}
function iuiBlock(block, entry, view) {
  const section = elem('section', 'iui-block iui-' + block.type);
  if (block.title) section.append(elem('h4', '', block.title));
  if (block.text) section.append(elem('p', 'iui-description', block.text));
  if (block.type === 'text') return section;
  if (block.type === 'table') { iuiTable(block, section); return section; }
  if (block.type === 'chart') { iuiChart(block, section); return section; }
  if (block.type === 'metrics' || block.type === 'cards') {
    const grid = elem('div', 'iui-card-grid');
    for (const item of block.items) {
      const card = elem('div', 'iui-card'); card.append(elem('strong', '', item.label));
      if (item.value !== '') card.append(elem('span', 'iui-metric', iuiNumber(item.value)));
      if (item.description) card.append(elem('p', '', item.description)); grid.append(card);
    }
    section.append(grid); return section;
  }
  if (['checklist', 'choices', 'quiz'].includes(block.type)) {
    const group = elem('fieldset', 'iui-options');
    group.append(elem('legend', 'sr-only', block.title || entry.data.document.title));
    const feedback = elem('p', 'iui-quiz-feedback'); feedback.setAttribute('role', 'status');
    for (const item of block.items) {
      const input = elem('input'); input.type = block.type === 'checklist' ? 'checkbox' : 'radio';
      if (input.type === 'checkbox') input.dataset.nativeCheckbox = '';
      input.name = 'iui-' + view.number + '-' + block.id; input.value = item.id;
      const path = block.type === 'checklist' ? block.id + '/' + item.id : block.id;
      input.onchange = () => iuiChange(entry, path, input.type === 'checkbox' ? input.checked : item.id);
      const label = elem('label', 'iui-option'), copy = elem('span'); copy.append(elem('strong', '', item.label));
      if (item.description && block.type !== 'quiz') copy.append(elem('small', '', item.description));
      label.append(input, copy); group.append(label);
      view.controls.push({input, path, option: input.type === 'radio' ? item.id : undefined, feedback: block.type === 'quiz' ? feedback : null, block});
    }
    section.append(group); if (block.type === 'quiz') section.append(feedback);
    return section;
  }
  if (block.type === 'form') {
    const form = elem('div', 'iui-fields');
    for (const field of block.fields) {
      const input = elem(field.type === 'select' ? 'select' : 'input');
      if (field.type === 'select') for (const option of field.options) input.append(new Option(option, option));
      else input.type = field.type;
      if (field.type === 'checkbox') input.dataset.nativeCheckbox = '';
      input.required = field.required;
      if (field.type === 'text') input.maxLength = 4000;
      if (field.type === 'number' || field.type === 'range') { input.min = field.min; input.max = field.max; input.step = field.step; }
      const output = field.type === 'range' ? elem('output') : null;
      const label = iuiLabel(field.label + (field.required ? ' *' : ''), input);
      if (output) label.append(output);
      const path = block.id + '/' + field.id;
      input.oninput = () => {
        if (!input.validity.valid && input.value !== '') { view.status.textContent = input.validationMessage; return; }
        const value = field.type === 'checkbox' ? input.checked : ['number', 'range'].includes(field.type) && input.value !== '' ? Number(input.value) : input.value;
        iuiChange(entry, path, value);
      };
      view.controls.push({input, path, output}); form.append(label);
    }
    section.append(form);
    const outputs = [];
    for (const result of block.outputs) { const value = elem('output', 'iui-result-value'); const resultRow = elem('div', 'iui-result'); resultRow.append(elem('span', '', result.label), value); section.append(resultRow); outputs.push(value); }
    view.outputs.set(block.id, outputs);
  }
  return section;
}
function iuiResultText(entry) {
  const lines = [entry.data.document.title];
  for (const block of entry.data.document.blocks) {
    if (block.type === 'checklist') for (const item of block.items) lines.push((entry.data.state[block.id + '/' + item.id] ? '[x] ' : '[ ] ') + item.label);
    if (block.type === 'choices' || block.type === 'quiz') { const item = block.items.find(item => item.id === entry.data.state[block.id]); if (item) lines.push((block.title || entry.data.document.title) + ' · ' + item.label); }
    if (block.type === 'form') {
      for (const field of block.fields) lines.push(field.label + ' = ' + iuiNumber(entry.data.state[block.id + '/' + field.id]));
      for (const output of entry.data.outputs[block.id] || []) if (output.value !== null) lines.push(output.label + ' = ' + iuiNumber(output.value) + ' ' + output.unit);
    }
    if (block.prompt) lines.push(block.prompt);
  }
  return lines.join('\n');
}
// snapshot must come from the validated Python engine; create a new mount for a changed definition.
export function mount(host, snapshot, {onChange = () => {}, onSubmit, onDraft} = {}) {
  const view = {number: ++iuiViewNumber, controls: [], outputs: new Map(), status: elem('span', 'iui-status')};
  const entry = {view, data: snapshot, saved: {...snapshot.state}, onChange};
  const node = elem('section', 'intelligent-ui');
  const definition = snapshot.document;
  node.dataset.iuiPurpose = definition.purpose;
  node.append(elem('h3', '', definition.title));
  if (definition.description) node.append(elem('p', 'iui-description', definition.description));
  const blocks = elem('div', 'iui-blocks');
  blocks.dataset.layout = definition.layout;
  for (const block of definition.blocks) blocks.append(iuiBlock(block, entry, view));
  node.append(blocks);
  const footer = elem('footer', 'iui-footer');
  view.status.setAttribute('role', 'status');
  footer.append(view.status);
  if (definition.purpose !== 'display') {
    const reply = elem('textarea');
    reply.rows = 2; reply.maxLength = 4000;
    reply.oninput = () => iuiChange(entry, '$reply', reply.value);
    node.append(iuiLabel('补充回答', reply));
    view.controls.push({input: reply, path: '$reply'});
    if (onSubmit && definition.purpose === 'confirmation') {
      footer.append(iuiButton('取消', () => onSubmit('cancel')), iuiButton('确认', () => onSubmit('confirm')));
    } else if (onSubmit) footer.append(iuiButton('提交回答', () => onSubmit()));
  } else if (onDraft) footer.append(iuiButton('将结果加入输入框', () =>
    onDraft(iuiResultText({...entry, data: {...entry.data, state: entry.saved}}))));
  node.append(footer);
  host.replaceChildren(node);
  iuiRefresh(entry);
  return {
    refresh(updated, pending = {}) {
      entry.data = updated;
      entry.saved = {...updated.state, ...pending};
      iuiRefresh(entry);
    },
    setStatus(message) { view.status.textContent = message; },
    dispose() { node.remove(); },
  };
}
