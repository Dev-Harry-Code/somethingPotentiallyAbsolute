const splash = document.getElementById('startup-splash');
if (splash) {
  const workspace = document.querySelector('.shell');
  const toolbar = document.getElementById('window-bar');
  workspace.inert = toolbar.inert = true;
  window.setTimeout(() => {
    workspace.inert = toolbar.inert = false;
    splash.classList.add('leaving');
  }, 3100);
  window.setTimeout(() => splash.remove(), 3600);
}
