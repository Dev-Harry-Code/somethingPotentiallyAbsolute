const modes = ['dark', 'light'];
const colors = ['zinc', 'blue', 'purple', 'teal'];
const modeSelect = document.getElementById('color-mode');
const colorSelect = document.getElementById('color-theme');

export function getAppearance() {
  const mode = localStorage.getItem('spa-theme');
  const color = localStorage.getItem('spa-color-theme');
  return { mode: modes.includes(mode) ? mode : 'dark', color: colors.includes(color) ? color : 'zinc' };
}

export function applyAppearance(mode, color) {
  if (!modes.includes(mode) || !colors.includes(color)) return;
  const root = document.documentElement;
  root.dataset.theme = mode;
  root.dataset.color = color;
  root.classList.toggle('dark', mode === 'dark');
  localStorage.setItem('spa-theme', mode);
  localStorage.setItem('spa-color-theme', color);
  modeSelect.value = mode;
  colorSelect.value = color;
  window.dispatchEvent(new CustomEvent('spa-appearance', { detail: { mode, color } }));
}

const initial = getAppearance();
applyAppearance(initial.mode, initial.color);
modeSelect.onchange = colorSelect.onchange = () => applyAppearance(modeSelect.value, colorSelect.value);
