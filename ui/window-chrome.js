const $ = id => document.getElementById(id);
const nativeWindow = window.__TAURI__?.window?.getCurrentWindow();
const run = operation => {
  if (!nativeWindow) return;
  Promise.resolve().then(operation).catch(error => console.error('Window action failed', error));
};

$('window-minimize').onclick = () => run(() => nativeWindow.minimize());
$('window-maximize').onclick = () => run(() => nativeWindow.toggleMaximize());
$('window-close').onclick = () => run(() => nativeWindow.close());

const bar = $('window-bar');
bar.addEventListener('mousedown', event => {
  if (event.button !== 0 || event.target.closest('button, #theme-switch, .window-controls')) return;
  if (event.detail === 2) run(() => nativeWindow.toggleMaximize());
  else run(() => nativeWindow.startDragging());
});

const sidebarToggle = $('toggle-sidebar');
function setSidebar(collapsed) {
  document.body.classList.toggle('sidebar-collapsed', collapsed);
  sidebarToggle.setAttribute('aria-expanded', String(!collapsed));
  localStorage.setItem('spa-sidebar-collapsed', String(collapsed));
}
setSidebar(localStorage.getItem('spa-sidebar-collapsed') === 'true');
sidebarToggle.onclick = () => setSidebar(!document.body.classList.contains('sidebar-collapsed'));

if (nativeWindow) {
  const edges = {
    North: 'n', NorthEast: 'ne', East: 'e', SouthEast: 'se',
    South: 's', SouthWest: 'sw', West: 'w', NorthWest: 'nw'
  };
  for (const [direction, edge] of Object.entries(edges)) {
    const handle = document.createElement('div');
    handle.className = 'resize-handle resize-' + edge;
    handle.setAttribute('aria-hidden', 'true');
    handle.addEventListener('pointerdown', event => {
      if (event.button === 0) {
        event.preventDefault();
        run(() => nativeWindow.startResizeDragging(direction));
      }
    });
    document.body.append(handle);
  }
} else {
  document.querySelector('.window-controls').hidden = true;
}
