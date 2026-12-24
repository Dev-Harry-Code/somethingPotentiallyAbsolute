const toggle = document.getElementById('toggle-file-panel');
const close = document.getElementById('close-file-panel');
const panel = document.getElementById('file-panel');

function setFilePanel(open, remember = true) {
  document.body.classList.toggle('file-panel-collapsed', !open);
  toggle.setAttribute('aria-expanded', String(open));
  panel.hidden = !open;
  if (remember) localStorage.setItem('spa-file-panel-open', String(open));
}

const saved = localStorage.getItem('spa-file-panel-open');
setFilePanel(saved === null ? window.matchMedia('(min-width: 1180px)').matches : saved === 'true', false);
toggle.onclick = () => setFilePanel(panel.hidden);
close.onclick = () => { setFilePanel(false); toggle.focus(); };
