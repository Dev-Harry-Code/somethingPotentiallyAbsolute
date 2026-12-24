// Render a small Markdown subset with DOM nodes so model text cannot insert HTML.
function inline(parent, value) {
  const tokens = /(\x60[^\x60\n]+\x60|\*\*[^*\n]+\*\*|__[^_\n]+__|\*[^*\n]+\*|\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))/g;
  let end = 0;
  for (const match of value.matchAll(tokens)) {
    parent.append(document.createTextNode(value.slice(end, match.index)));
    const token = match[0];
    if (token.startsWith(String.fromCharCode(96))) {
      const code = document.createElement('code'); code.textContent = token.slice(1, -1); parent.append(code);
    } else if (token.startsWith('**') || token.startsWith('__')) {
      const strong = document.createElement('strong'); inline(strong, token.slice(2, -2)); parent.append(strong);
    } else if (token.startsWith('*')) {
      const em = document.createElement('em'); em.textContent = token.slice(1, -1); parent.append(em);
    } else {
      const link = token.match(/^\[([^\]]+)\]\((https?:\/\/[^)]+)\)$/);
      const a = document.createElement('a'); a.textContent = link[1]; a.href = link[2];
      a.target = '_blank'; a.rel = 'noreferrer'; parent.append(a);
    }
    end = match.index + token.length;
  }
  parent.append(document.createTextNode(value.slice(end)));
}

const fence = line => line.match(/^\s*(\x60{3,}|~{3,})\s*([\w+-]*)\s*$/);
const heading = line => line.match(/^\s{0,3}(#{1,6})\s+(.+?)\s*#*\s*$/);
const listItem = line => line.match(/^(\s*)([-+*]|\d+\.)\s+(.+)$/);
const rule = line => /^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/.test(line);
const cells = line => line.trim().replace(/^\||\|$/g, '').split('|').map(s => s.trim());
const tableRule = line => line.includes('|') && cells(line).every(c => /^:?-{3,}:?$/.test(c));
const quote = line => /^\s*>\s?/.test(line);

function addList(parent, lines, start) {
  const stack = [];
  let i = start;
  for (; i < lines.length; i++) {
    const item = listItem(lines[i]);
    if (!item || rule(lines[i])) break;
    const indent = item[1].length;
    const ordered = /^\d/.test(item[2]);
    while (stack.length && indent < stack.at(-1).indent) stack.pop();
    let level = stack.at(-1);
    if (level && indent === level.indent && ordered !== level.ordered) {
      stack.pop(); level = stack.at(-1);
    }
    if (!level || indent > level.indent) {
      const list = document.createElement(ordered ? 'ol' : 'ul');
      if (ordered) list.start = parseInt(item[2], 10);
      (level?.last || parent).append(list);
      level = { indent, ordered, list, last: null }; stack.push(level);
    }
    const li = document.createElement('li'); inline(li, item[3]);
    level.list.append(li); level.last = li;
  }
  return i;
}

export function renderMarkdown(parent, source) {
  const lines = source.replace(/\r\n?/g, '\n').split('\n');
  let i = 0;
  const startsBlock = n => n >= lines.length || !lines[n].trim() || fence(lines[n]) ||
    heading(lines[n]) || listItem(lines[n]) || rule(lines[n]) || quote(lines[n]) ||
    (n + 1 < lines.length && lines[n].includes('|') && tableRule(lines[n + 1]));
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) { i++; continue; }
    const f = fence(line), h = heading(line);
    if (f) {
      const codeLines = []; i++;
      while (i < lines.length && !(fence(lines[i])?.[1][0] === f[1][0] && fence(lines[i])[1].length >= f[1].length)) {
        codeLines.push(lines[i++]);
      }
      if (i < lines.length) i++;
      const pre = document.createElement('pre'), code = document.createElement('code');
      code.textContent = codeLines.join('\n'); pre.append(code); parent.append(pre);
    } else if (h) {
      const el = document.createElement('h' + h[1].length); inline(el, h[2]); parent.append(el); i++;
    } else if (rule(line)) {
      parent.append(document.createElement('hr')); i++;
    } else if (listItem(line)) {
      i = addList(parent, lines, i);
    } else if (quote(line)) {
      const quoted = [];
      while (i < lines.length && quote(lines[i])) quoted.push(lines[i++].replace(/^\s*>\s?/, ''));
      const block = document.createElement('blockquote'); renderMarkdown(block, quoted.join('\n')); parent.append(block);
    } else if (i + 1 < lines.length && line.includes('|') && tableRule(lines[i + 1])) {
      const wrap = document.createElement('div'); wrap.className = 'table-scroll';
      const table = document.createElement('table'), head = document.createElement('thead'), body = document.createElement('tbody');
      const row = (values, tag) => {
        const tr = document.createElement('tr');
        for (const value of values) { const cell = document.createElement(tag); inline(cell, value); tr.append(cell); }
        return tr;
      };
      head.append(row(cells(line), 'th')); i += 2;
      while (i < lines.length && lines[i].includes('|') && lines[i].trim()) body.append(row(cells(lines[i++]), 'td'));
      table.append(head, body); wrap.append(table); parent.append(wrap);
    } else {
      const paragraph = [line.trim()]; i++;
      while (!startsBlock(i)) paragraph.push(lines[i++].trim());
      const p = document.createElement('p'); inline(p, paragraph.join(' ')); parent.append(p);
    }
  }
}
