import { renderMarkdown } from './markdown.js';
const $ = id => document.getElementById(id);
const api = window.__TAURI__;
const invoke = (name, args = {}) => api.core.invoke(name, args);
let current = null, busy = false, pending = null;
const expanded = new Set();
const attachments = new Set();
const projectExpanded = new Map();
let treeVersion = 0;
const icon = name => {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS(svg.namespaceURI, 'use');
  use.setAttribute('href', '#' + name); svg.append(use); return svg;
};
function notice(message) {
  $('notice').textContent = message || ''; $('notice').hidden = !message;
}
const PERMISSION_MODES = {
  'request-review': { label: 'Request Review', icon: 'shield', cls: 'mode-request-review' },
  'auto':           { label: 'Auto',           icon: 'spark',  cls: 'mode-auto' },
  'turbo':          { label: 'Turbo',          icon: 'bolt',   cls: 'mode-turbo' },
};
function permissionMode() { return localStorage.getItem('spa-permission-mode') || 'request-review'; }
function renderPermissionMode() {
  const mode = permissionMode();
  const cfg = PERMISSION_MODES[mode] || PERMISSION_MODES['request-review'];
  const pill = $('permission-mode');
  pill.className = 'mode-pill ' + cfg.cls;
  pill.innerHTML = '<svg><use href="#' + cfg.icon + '"></use></svg><span id="permission-mode-label">' + cfg.label + '</span><svg class="caret" aria-hidden="true"><use href="#chevron-down"/></svg>';
  pill.setAttribute('aria-expanded', String(!$('permission-menu').hidden));
  for (const item of $('permission-menu').querySelectorAll('.permission-item')) {
    const on = item.dataset.mode === mode;
    item.setAttribute('aria-checked', String(on));
  }
}
$('permission-mode').addEventListener('click', e => {
  e.stopPropagation();
  const menu = $('permission-menu');
  menu.hidden = !menu.hidden;
  renderPermissionMode();
});
$('permission-menu').addEventListener('click', e => {
  const item = e.target.closest('.permission-item');
  if (!item) return;
  localStorage.setItem('spa-permission-mode', item.dataset.mode);
  $('permission-menu').hidden = true;
  renderPermissionMode();
});
document.addEventListener('click', e => {
  if (!$('permission-menu').hidden && !$('permission-menu').contains(e.target) && e.target.id !== 'permission-mode' && !$('permission-mode').contains(e.target)) {
    $('permission-menu').hidden = true;
    renderPermissionMode();
  }
});
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && !$('permission-menu').hidden) {
    $('permission-menu').hidden = true;
    $('permission-mode').focus();
    renderPermissionMode();
  }
});
function renderPlanMode() {
  const on = planMode();
  const pill = $('plan-mode');
  pill.setAttribute('aria-pressed', String(on));
  pill.title = on ? 'Plan mode is ON — the agent only writes PLAN.md and changes nothing else. Click to turn off.' : 'Plan mode — the agent drafts a plan in PLAN.md and changes nothing until you approve it';
}
$('plan-mode').addEventListener('click', () => {
  localStorage.setItem('spa-plan-mode', planMode() ? 'off' : 'on');
  renderPlanMode();
  notice(planMode() ? 'Plan mode on — the agent will draft PLAN.md and stop before changing anything.' : 'Plan mode off — the agent works normally.');
});
function planReady(view) {
  $('plan-ready').hidden = !(view && view.planReady);
}
$('plan-execute').addEventListener('click', () => {
  localStorage.setItem('spa-plan-mode', 'off');
  renderPlanMode();
  $('plan-ready').hidden = true;
  $('prompt').value = 'The plan in PLAN.md is approved. Implement it now, following it step by step.';
  $('composer').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true }));
});
$('plan-dismiss').addEventListener('click', () => { $('plan-ready').hidden = true; });
function planMode() { return localStorage.getItem('spa-plan-mode') === 'on'; }
function permissionRules() { return $('permission-rules').value; }
function settings() {
  const provider = $('provider').value;
  if (provider === 'ollama') return {
    provider, baseUrl:$('ollama-url').value.trim(),
    model:$('ollama-model').value.trim(), apiKey:'', contextSize:Number($('context-size').value),
    permissionMode: permissionMode(), rules: permissionRules(), planMode: planMode()
  };
  return {provider, baseUrl:$('base-url').value.trim(), model:$('model').value.trim(),
    apiKey:$('api-key').value.trim(), contextSize:8192, permissionMode: permissionMode(),
    rules: permissionRules(), planMode: planMode()};
}
function status(label, working = false) {
  $('status-text').textContent = label;
  $('status-dot').classList.toggle('busy', working);
}
function setBusy(value) {
  busy = value;
  $('send').title = value ? 'Stop agent' : 'Send message';
  $('send').replaceChildren(icon(value ? 'square' : 'arrow'));
  $('new').disabled = $('choose').disabled = $('attach').disabled = value;
  $('choose-tree').disabled = value;
  $('attach-files').disabled = value;
  $('prompt').disabled = value;
  if (!value) status('Idle');
}
function shortName(path) { return path.split(/[\\/]/).filter(Boolean).pop() || path; }
function resetView() {
  current = null; pending = null; expanded.clear(); resetStreaming(); resetTokenRate();
  $('messages').replaceChildren();
  $('approval').replaceChildren(); $('approval').hidden = true;
  $('welcome').hidden = false; $('welcome').style.display = '';
  $('workspace-name').textContent = 'No folder open';
  $('workspace-name').removeAttribute('title');
  $('context-label').textContent = 'Open workspace';
  notice('');
}
// Two-step inline delete button: first click arms it, second click confirms. Reverts on its own after a few seconds.
function armConfirm(button, confirmLabel, action) {
  if (button.dataset.armed === 'true') {
    clearTimeout(Number(button.dataset.timer));
    button.dataset.armed = 'false';
    button.classList.remove('confirming');
    button.textContent = '';
    button.append(icon('trash'));
    action();
    return;
  }
  button.dataset.armed = 'true';
  button.classList.add('confirming');
  button.textContent = confirmLabel;
  button.dataset.timer = String(setTimeout(() => {
    button.dataset.armed = 'false';
    button.classList.remove('confirming');
    button.textContent = '';
    button.append(icon('trash'));
  }, 4000));
}
function renderAttachments() {
  const list = $('attachment-list');
  list.replaceChildren();
  list.hidden = attachments.size === 0;
  for (const path of attachments) {
    const chip = document.createElement('div'); chip.className = 'attachment-chip'; chip.title = path;
    const name = document.createElement('span'); name.textContent = shortName(path);
    const remove = document.createElement('button'); remove.type = 'button'; remove.textContent = '×';
    remove.setAttribute('aria-label', 'Remove ' + shortName(path));
    remove.onclick = () => { attachments.delete(path); renderAttachments(); };
    chip.append(icon('file'), name, remove); list.append(chip);
  }
}
$('attach-files').onclick = async () => {
  if (busy || !api) return;
  try {
    const paths = await invoke('pick_attachments');
    for (const path of paths) attachments.add(path);
    renderAttachments();
    $('prompt').focus();
  } catch (e) { notice(String(e)); }
};
function thinkingDetails(text, open = false) {
  const details = document.createElement('details'); details.className = 'thinking';
  if (open) details.open = true;
  const summary = document.createElement('summary'); summary.textContent = 'Thinking';
  const body = document.createElement('div'); body.className = 'thinking-body'; body.textContent = text || '';
  details.append(summary, body);
  return details;
}
let streamingBox = null, streamingThinking = null, streamingBody = null, thinkingHasText = false;
let streamingText = '', livePending = false;
let rateChars = 0, rateStartedAt = 0, rateTimer = null;
function resetStreaming() {
  streamingBox = streamingThinking = streamingBody = null; thinkingHasText = false;
  streamingText = ''; livePending = false;
}
function resetTokenRate() {
  rateChars = 0; rateStartedAt = 0;
  clearInterval(rateTimer); rateTimer = null;
  $('token-rate').hidden = true;
}
function noteRateChars(text) {
  rateChars += text.length;
  if (!rateStartedAt) rateStartedAt = Date.now();
  if (rateTimer) return;
  rateTimer = setInterval(() => {
    if (!rateStartedAt) return;
    const elapsed = (Date.now() - rateStartedAt) / 1000;
    const perSecond = (rateChars / 4) / elapsed;
    const el = $('token-rate');
    el.textContent = '≈ ' + perSecond.toFixed(1) + ' tok/s';
    el.hidden = false;
  }, 400);
}
function showFinalRate(tokensPerSecond, tokens) {
  clearInterval(rateTimer); rateTimer = null;
  const el = $('token-rate');
  el.textContent = tokensPerSecond.toFixed(1) + ' tok/s · ' + tokens + ' tok';
  el.hidden = false;
}
function appendDelta(kind, text) {
  if (!text) return;
  if (!streamingBox) {
    streamingBox = document.createElement('article');
    streamingBox.className = 'message assistant streaming';
    streamingThinking = thinkingDetails('', true);
    streamingThinking.hidden = true;
    streamingBody = document.createElement('div'); streamingBody.className = 'content';
    streamingBox.append(streamingThinking, streamingBody);
    $('messages').append(streamingBox);
  }
  noteRateChars(text);
  if (kind === 'thinking') {
    streamingThinking.hidden = false; thinkingHasText = true;
    streamingThinking.querySelector('.thinking-body').textContent += text;
    status('Thinking', true);
  } else {
    if (thinkingHasText) streamingThinking.open = false;
    streamingText += text;
    status('Responding', true);
    // Re-render the markdown on a short throttle so the answer looks formatted from the first tokens.
    if (!livePending) {
      livePending = true;
      setTimeout(() => {
        if (streamingBody) { streamingBody.replaceChildren(); renderMarkdown(streamingBody, streamingText); }
        livePending = false;
      }, 80);
    }
  }
  scrollBottom();
}
function message(role, content, reasoning) {
  if (role === 'tool') {
    const detail = document.createElement('details'); detail.className = 'tool-result';
    const summary = document.createElement('summary'); summary.textContent = 'Tool result';
    const pre = document.createElement('pre'); pre.textContent = content;
    detail.append(summary, pre); $('messages').append(detail); return;
  }
  const box = document.createElement('article'); box.className = 'message ' + role;
  if (role === 'assistant' && reasoning) box.append(thinkingDetails(reasoning));
  const body = document.createElement('div'); body.className = 'content';
  if (role === 'user') body.textContent = content;
  else renderMarkdown(body, content);
  box.append(body); $('messages').append(box);
}
function scrollBottom() { $('scroll').scrollTop = $('scroll').scrollHeight; }
function deletePathsOf(a) { return Array.isArray(a.paths) ? a.paths : [a.path].filter(Boolean); }
function deleteSelection() {
  const boxes = [...$('approval').querySelectorAll('.delete-item input[data-path]')];
  if (!boxes.length) return undefined;
  return boxes.filter(box => box.checked).map(box => box.dataset.path);
}
function renderApproval(outcome) {
  const panel = $('approval'); panel.replaceChildren(); panel.hidden = true; pending = null;
  if (!outcome || outcome.status !== 'approval') return;
  pending = outcome;
  const a = outcome.action;
  const deletePaths = a.kind === 'delete' ? deletePathsOf(a) : [];
  const title = document.createElement('strong');
  title.textContent = a.kind === 'run' ? 'Approve command' : a.kind === 'delete'
    ? (deletePaths.length > 1 ? `Approve deleting ${deletePaths.length} files` : 'Approve file delete')
    : a.kind === 'download' ? 'Approve download'
    : 'Approve file ' + (a.kind === 'edit' ? 'edit' : 'write');
  const detail = document.createElement('pre');
  detail.textContent = a.kind === 'run' ? JSON.stringify({program:a.program, args:a.args}, null, 2) :
    a.kind === 'edit' ? a.path + '\n\n− ' + a.old + '\n+ ' + a.new :
    a.kind === 'download' ? a.url + '\n\n→ ' + a.path :
    a.kind === 'delete' ? 'Tick the files below — only the ticked ones go to the Recycle Bin. Restore them any time from there.' :
    a.path + '\n\n' + a.content;
  const buttons = document.createElement('div'); buttons.className = 'actions';
  let approveBtn = null;
  const alwaysLabel = { write: 'Always allow writes', edit: 'Always allow edits', delete: 'Always allow deletes', run: 'Always allow commands', download: 'Always allow downloads' }[a.kind];
  const buttonsSpec = [['Decline',false,null],['Approve',true,null]];
  if (alwaysLabel) buttonsSpec.push([alwaysLabel, true, a.kind]);
  for (const [label, allow, alwaysAllow] of buttonsSpec) {
    const button = document.createElement('button');
    button.className = allow ? (alwaysAllow ? 'secondary always-allow' : 'primary' + (a.kind === 'delete' ? ' danger' : '')) : 'secondary';
    button.textContent = label;
    if (alwaysAllow) button.title = 'Approve this and every future one for the rest of this conversation';
    button.onclick = () => decide(allow, alwaysAllow);
    buttons.append(button);
    if (allow && !alwaysAllow) approveBtn = button;
  }
  const parts = [title, detail];
  if (a.kind === 'write' && a.similar) {
    const warn = document.createElement('div');
    warn.className = 'approval-warning';
    warn.textContent = `A similar file already exists: ${a.similar}. This looks like a new copy of it. If you meant to change that file, press Decline and tell the agent to edit it in place.`;
    parts.push(warn);
  }
  if (a.kind === 'delete') {
    const proposed = new Set(deletePaths);
    const all = Array.isArray(a.files_in_workspace) && a.files_in_workspace.length ? a.files_in_workspace : [...proposed];
    const toolbar = document.createElement('div'); toolbar.className = 'delete-toolbar';
    const toggle = document.createElement('button'); toggle.type = 'button'; toggle.className = 'delete-select-all'; toggle.textContent = 'Select all';
    const count = document.createElement('span'); count.className = 'delete-count';
    const list = document.createElement('div'); list.className = 'delete-list';
    for (const p of all) {
      const item = document.createElement('label'); item.className = 'delete-item'; item.title = p;
      const box = document.createElement('input'); box.type = 'checkbox'; box.dataset.path = p; box.checked = proposed.has(p);
      const span = document.createElement('span'); span.textContent = p;
      item.append(box, span); list.append(item);
    }
    const update = () => {
      const boxes = [...list.querySelectorAll('input[data-path]')];
      const checked = boxes.filter(box => box.checked).length;
      count.textContent = `${checked} of ${boxes.length} ticked`;
      approveBtn.disabled = checked === 0;
      toggle.textContent = checked === boxes.length ? 'Unselect all' : 'Select all';
    };
    toggle.onclick = () => {
      const boxes = [...list.querySelectorAll('input[data-path]')];
      const every = boxes.every(box => box.checked);
      boxes.forEach(box => { box.checked = !every; });
      update();
    };
    list.addEventListener('change', update);
    toolbar.append(toggle, count);
    parts.push(toolbar, list);
    update();
  }
  parts.push(buttons);
  panel.append(...parts);
  panel.hidden = false;
}
function render(view) {
  current = view; resetStreaming(); $('messages').replaceChildren();
  $('welcome').hidden = !!view.messages.length;
  $('welcome').style.display = view.messages.length ? 'none' : '';
  view.messages.forEach(m => message(m.role, m.content, m.reasoningContent));
  $('workspace-name').textContent = shortName(view.workspace);
  $('workspace-name').title = view.workspace;
  $('context-label').textContent = shortName(view.workspace);
  renderApproval(view.outcome); planReady(view); notice(view.error);
  if (view.outcome?.status === 'cancelled') notice('Agent stopped.');
  if (pending) status('Approval needed', true);
  scrollBottom();
}
async function history() {
  const rows = await invoke('list_sessions');
  $('history').replaceChildren();
  if (!rows.length) {
    const empty = document.createElement('div'); empty.className = 'workspace-name muted';
    empty.textContent = 'No sessions yet'; $('history').append(empty);
  }
  const projects = new Map();
  for (const row of rows) {
    if (!projects.has(row.workspace)) projects.set(row.workspace, []);
    projects.get(row.workspace).push(row);
  }
  for (const [workspace, sessions] of projects) {
    const group = document.createElement('details');
    group.className = 'project-group' + (workspace === current?.workspace ? ' current-project' : '');
    group.open = projectExpanded.get(workspace) ?? true;
    const heading = document.createElement('summary');
    heading.title = workspace;
    const name = document.createElement('span'); name.textContent = shortName(workspace);
    const count = document.createElement('small'); count.textContent = String(sessions.length);
    const projectDelete = document.createElement('button');
    projectDelete.type = 'button'; projectDelete.className = 'project-delete icon-button';
    projectDelete.title = 'Delete all chats in this project';
    projectDelete.setAttribute('aria-label', 'Delete all chats in this project');
    projectDelete.append(icon('trash'));
    projectDelete.onclick = e => {
      e.preventDefault(); e.stopPropagation();
      if (busy) return;
      armConfirm(projectDelete, 'Delete all?', async () => {
        try {
          await invoke('delete_workspace_sessions', { workspace });
          if (current?.workspace === workspace) resetView();
          await refresh();
        } catch (err) { notice(String(err)); }
      });
    };
    heading.append(icon('folder'), name, count, projectDelete);
    heading.onclick = () => projectExpanded.set(workspace, !group.open);
    const list = document.createElement('div'); list.className = 'project-sessions';
      for (const row of sessions) {
        const wrap = document.createElement('div'); wrap.className = 'history-row-wrap';
        const btn = document.createElement('button'); btn.className = 'history-row' + (row.id === current?.id ? ' active' : '');
        if (row.id === current?.id) btn.setAttribute('aria-current', 'true');
        const label = document.createElement('span'); label.textContent = row.title;
        const rowDelete = document.createElement('button');
        rowDelete.type = 'button'; rowDelete.className = 'row-delete icon-button';
        rowDelete.title = 'Delete chat';
        rowDelete.setAttribute('aria-label', 'Delete chat: ' + row.title);
        rowDelete.append(icon('trash'));
        rowDelete.onclick = e => {
          e.stopPropagation();
          if (busy) return;
          armConfirm(rowDelete, 'Delete?', async () => {
            try {
              await invoke('delete_session', { id: row.id });
              if (current?.id === row.id) resetView();
              await refresh();
            } catch (err) { notice(String(err)); }
          });
        };
        btn.append(icon('chat'), label); btn.title = row.title;
        btn.onclick = () => load(row.id);
        wrap.append(btn, rowDelete); list.append(wrap);
      }
    group.append(heading, list); $('history').append(group);
  }
}
async function tree() {
  const version = ++treeVersion;
  const fragment = document.createDocumentFragment();
  if (!current) {
    const empty = document.createElement('p'); empty.className = 'tree-empty';
    empty.textContent = 'Open a project to browse its files.'; $('tree').replaceChildren(empty); return;
  }
  async function append(path, depth) {
    const entries = await invoke('list_files',{path});
    if (version !== treeVersion) return;
    for (const item of entries.slice(0,250)) {
      const btn = document.createElement('button'); btn.className = 'tree-row' + (item.directory ? ' directory' : '');
      btn.style.paddingLeft = (8 + depth * 13) + 'px';
      const label = document.createElement('span'); label.textContent = item.name;
      btn.append(icon(item.directory ? 'folder' : 'file'), label);
      if (item.directory) btn.setAttribute('aria-expanded', String(expanded.has(item.path)));
      btn.title = item.path;
      btn.onclick = async () => {
        if (busy) return;
        if (item.directory) {
          expanded.has(item.path) ? expanded.delete(item.path) : expanded.add(item.path);
          try { await tree(); } catch(e) { notice(String(e)); }
        } else {
          try {
            $('preview-content').textContent = await invoke('read_file',{path:item.path});
            $('preview-title').textContent = item.path; $('preview-dialog').showModal();
          } catch(e) { notice(String(e)); }
        }
      };
      fragment.append(btn);
      if (item.directory && expanded.has(item.path) && depth < 8) await append(item.path, depth+1);
    }
  }
  await append('',0);
  if (version !== treeVersion) return;
  if (!fragment.childNodes.length) {
    const empty = document.createElement('p'); empty.className = 'tree-empty';
    empty.textContent = 'No files to show.'; fragment.append(empty);
  }
  $('tree').replaceChildren(fragment);
}
async function refresh() { await Promise.all([history(), tree()]); }
async function load(id) {
  if (busy) return;
  try { expanded.clear(); render(await invoke('load_session',{id})); await refresh(); }
  catch(e) { notice(String(e)); }
}
async function create(workspace) {
  expanded.clear(); render(await invoke('new_session',{workspace})); await refresh(); $('prompt').focus();
}
async function choose() {
  if (busy) return;
  try { const workspace = await invoke('pick_folder'); if (workspace) await create(workspace); }
  catch(e) { notice(String(e)); }
}
$('choose').onclick = $('choose-tree').onclick = $('attach').onclick = choose;
$('new').onclick = async () => {
  if (busy) return;
  if (!current) return choose();
  try { await create(current.workspace); } catch(e) { notice(String(e)); }
};
function ready() {
  const s = settings();
  if (!s.model || !s.baseUrl) {
    notice(s.provider === 'ollama' ? 'Detect your Ollama models in Settings first.' : 'Enter a model ID in Settings first.');
    try { $('settings-dialog').showModal(); } catch { /* dialog API unavailable (e.g. headless) */ }
    return false;
  }
  return true;
}
$('composer').onsubmit = async e => {
  e.preventDefault();
  if (busy) { await invoke('stop'); status('Stopping',true); return; }
  const prompt = $('prompt').value.trim();
  if (!prompt) return;
  if (!current) { await choose(); if (!current) return; }
  if (pending) { notice('Resolve the pending action first.'); return; }
  if (!ready()) return;
  const paths = [...attachments];
  const text = paths.length ? prompt + '\n\nAttached file paths (local references, contents not included):\n' + paths.join('\n') : prompt;
  notice(''); $('welcome').style.display = 'none'; message('user',text);
  attachments.clear(); renderAttachments();
  $('prompt').value = ''; setBusy(true); status('Thinking',true); resetTokenRate(); scrollBottom();
  try { render(await invoke('submit',{text,settings:settings()})); await refresh(); }
  catch(e) { notice(String(e)); }
  finally { setBusy(false); if (pending) status('Approval needed',true); }
};
async function decide(approve, alwaysAllow) {
  if (!pending || busy || !ready()) return;
  const id = pending.id;
  const command = {id, approve, settings:settings()};
  if (alwaysAllow) command.alwaysAllow = alwaysAllow;
  if (approve && pending.action && pending.action.kind === 'delete') {
    const selection = deleteSelection();
    if (selection) command.selection = selection;
  }
  setBusy(true); status('Working',true); notice(''); resetTokenRate();
  $('approval').hidden = true;
  try { render(await invoke('decide', command)); await refresh(); if (alwaysAllow) notice('Always allowed for this conversation.'); }
  catch(e) { notice(String(e)); $('approval').hidden = false; }
  finally { setBusy(false); if (pending) status('Approval needed',true); }
}
$('prompt').onkeydown = e => {
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); $('composer').requestSubmit(); }
};
document.addEventListener('keydown', e => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'n') { e.preventDefault(); $('new').click(); }
});
document.addEventListener('click', e => {
  const b = e.target.closest('[data-prompt]');
  if (!b) return;
  $('prompt').value = b.dataset.prompt; $('prompt').focus();
});
$('settings').onclick = () => $('settings-dialog').showModal();
$('close-settings').onclick = () => $('settings-dialog').close();
$('close-preview').onclick = () => $('preview-dialog').close();
function providerChanged() {
  const local = $('provider').value === 'ollama';
  $('local-settings').hidden = !local; $('cloud-settings').hidden = local;
  $('local-settings').querySelectorAll('input,select').forEach(el => el.disabled = !local);
  $('cloud-settings').querySelectorAll('input,select').forEach(el => el.disabled = local);
}
$('provider').onchange = providerChanged;
function parseParam(size) {
  if (!size) return 0;
  const moe = String(size).match(/([\d.]+)\s*x\s*([\d.]+)\s*b/i);
  if (moe) return parseFloat(moe[1]) * parseFloat(moe[2]);
  const b = String(size).match(/([\d.]+)\s*b/i);
  if (b) return parseFloat(b[1]);
  const m = String(size).match(/([\d.]+)\s*m/i);
  if (m) return parseFloat(m[1]) / 1000;
  return 0;
}
function paramScore(model) {
  const parsed = parseParam(model.parameter_size);
  return parsed > 0 ? parsed : (model.size || 0) / 1e9;
}
function modelOptionLabel(model) {
  const bits = [model.name];
  if (model.parameter_size) bits.push(String(model.parameter_size).toUpperCase());
  if (model.quantization_level) bits.push(model.quantization_level);
  if (model.size) bits.push((model.size / 1e9).toFixed(1) + ' GB');
  return bits.join(' · ');
}
$('refresh-models').onclick = async () => {
  if (!api) return;
  const info = $('ollama-info'); info.textContent = 'Connecting to Ollama…';
  $('refresh-models').disabled = true;
  const select = $('ollama-model'); const previous = select.value;
  try {
    const models = await invoke('list_ollama_models',{baseUrl:$('ollama-url').value.trim()});
    select.replaceChildren();
    if (!models.length) {
      const option = document.createElement('option'); option.value = ''; option.textContent = 'No models installed — pull one first';
      select.append(option); select.value = '';
      info.textContent = 'No models found. Run e.g. ollama pull qwen3:8b in PowerShell, then detect again.';
    } else {
      for (const model of models) {
        const option = document.createElement('option');
        option.value = model.name; option.textContent = modelOptionLabel(model);
        select.append(option);
      }
      const keep = previous && models.some(m => m.name === previous);
      const best = models.reduce((a, b) => (paramScore(b) > paramScore(a) ? b : a));
      select.value = keep ? previous : best.name;
      info.textContent = keep
        ? `Kept “${previous}”. ${models.length} model(s) available.`
        : `Selected “${best.name}” — the largest installed model.`;
    }
    modelLabel();
  } catch(e) {
    select.replaceChildren();
    const option = document.createElement('option'); option.value = ''; option.textContent = 'Detection failed — Ollama unreachable';
    select.append(option); select.value = '';
    info.textContent = 'Could not reach Ollama at ' + $('ollama-url').value.trim() + '. ' + String(e);
    modelLabel();
  }
  finally { $('refresh-models').disabled = false; }
};
$('ollama-url').addEventListener('change', () => {
  const select = $('ollama-model');
  select.replaceChildren();
  const option = document.createElement('option'); option.value = ''; option.textContent = 'Server changed — detect models again';
  select.append(option); select.value = '';
  $('ollama-info').textContent = 'The Ollama URL changed — detect models again before sending.';
  modelLabel();
});
function modelLabel() {
  const s = settings();
  $('model-label').textContent = s.provider === 'ollama' ? 'Ollama · ' + (s.model || 'No model selected') :
    s.model ? 'Cloud · ' + s.model : 'Model not configured';
}
$('settings-form').onsubmit = e => {
  e.preventDefault();
  localStorage.setItem('spa-provider', $('provider').value);
  localStorage.setItem('spa-model', $('model').value);
  localStorage.setItem('spa-base-url', $('base-url').value);
  localStorage.setItem('spa-ollama-url', $('ollama-url').value);
  localStorage.setItem('spa-ollama-model', $('ollama-model').value);
  localStorage.setItem('spa-context-size', $('context-size').value);
  localStorage.setItem('spa-permission-rules', $('permission-rules').value);
  modelLabel(); $('settings-dialog').close();
};
async function init() {
  $('provider').value = localStorage.getItem('spa-provider') ||
    (localStorage.getItem('spa-base-url') ? 'cloud' : 'ollama');
  $('model').value = localStorage.getItem('spa-model') || '';
  $('base-url').value = localStorage.getItem('spa-base-url') || 'https://api.openai.com/v1';
  $('ollama-url').value = localStorage.getItem('spa-ollama-url') || 'http://127.0.0.1:11434';
  const savedModel = localStorage.getItem('spa-ollama-model') || '';
  const select = $('ollama-model');
  select.replaceChildren();
  const placeholder = document.createElement('option');
  placeholder.value = savedModel;
  placeholder.textContent = savedModel || 'No models — detect them in Settings';
  placeholder.selected = true;
  select.append(placeholder);
  $('context-size').value = localStorage.getItem('spa-context-size') || '8192';
  $('permission-rules').value = localStorage.getItem('spa-permission-rules') || '';
  providerChanged();
  modelLabel();
  if (!api) { notice('Open this interface in the Tauri desktop app to use the agent.'); return; }
  try {
    await api.event.listen('agent-status', e => status(String(e.payload),true));
    await api.event.listen('agent-delta', e => {
      const payload = e.payload || {};
      appendDelta(payload.kind === 'thinking' ? 'thinking' : 'text', String(payload.text ?? ''));
    });
    await api.event.listen('agent-stats', e => {
      const payload = e.payload || {};
      const tps = Number(payload.tokensPerSecond), tokens = Number(payload.tokens);
      if (Number.isFinite(tps)) showFinalRate(tps, Number.isFinite(tokens) ? tokens : 0);
    });
    const rows = await invoke('list_sessions');
    if (rows.length) await load(rows[0].id); else await history();
  } catch(e) { notice(String(e)); }
}
init();
renderPermissionMode();
renderPlanMode();
