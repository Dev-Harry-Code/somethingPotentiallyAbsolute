import React, { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { createPortal } from 'react-dom';
import { MagicCard } from './magic/magic-card';
import { applyAppearance, getAppearance } from './appearance';
import './magic.css';
import './style.css';
import './app.js';
import './window-chrome.js';
import './file-panel.js';
import './startup.js';

function Portal({ id, children }) {
  const target = document.getElementById(id);
  return target ? createPortal(children, target) : null;
}

function ThemeIcon({ light }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {light ? <><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M19 5l-1.5 1.5m-11 11L5 19"/></> :
      <path d="M20 15.5A8.5 8.5 0 0 1 8.5 4a8.5 8.5 0 1 0 11.5 11.5Z"/>}
  </svg>;
}

function Icon({ name }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><use href={'#' + name}/></svg>;
}

const suggestions = [
  ['layers', 'Explore a project', 'Map the architecture', 'Explore this codebase and explain its architecture.'],
  ['spark', 'Build a feature', 'Start with a plan', 'Implement a new feature in this project. First inspect the relevant files and propose an approach.'],
  ['code', 'Fix a bug', 'Investigate and edit', 'Find and fix a bug in this project. Ask me for details if needed.']
];

function StudioInterface() {
  const [theme, setTheme] = useState(() => getAppearance().mode);
  useEffect(() => {
    const update = event => setTheme(event.detail.mode);
    window.addEventListener('spa-appearance', update);
    return () => window.removeEventListener('spa-appearance', update);
  }, []);
  return <>
    <Portal id="theme-switch">
      <button type="button" className="toolbar-button theme-toggle"
        title={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
        aria-label={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
        onClick={() => applyAppearance(theme === 'dark' ? 'light' : 'dark', getAppearance().color)}>
        <ThemeIcon light={theme === 'dark'}/>
      </button>
    </Portal>
    <Portal id="suggestions">
      {suggestions.map(([icon, title, sub, prompt]) =>
        <MagicCard key={title} className="suggestion-card" gradientFrom="var(--accent-line)" gradientTo="var(--accent-soft)" gradientColor="var(--accent)" gradientOpacity={0.06}>
          <button type="button" data-prompt={prompt}>
            <span className="suggestion-icon"><Icon name={icon}/></span>
            <strong>{title}</strong><small>{sub}</small><span className="card-arrow" aria-hidden="true">↗</span>
          </button>
        </MagicCard>)}
    </Portal>
  </>;
}

createRoot(document.getElementById('magic-root')).render(<StudioInterface/>);
