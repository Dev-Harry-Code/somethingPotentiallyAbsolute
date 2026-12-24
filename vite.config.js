import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwind from '@tailwindcss/vite';
import { fileURLToPath, URL } from 'node:url';

export default defineConfig({
  root: 'ui',
  plugins: [react(), tailwind()],
  resolve: { alias: { '@': fileURLToPath(new URL('./ui', import.meta.url)) } },
  build: { outDir: '../dist', emptyOutDir: true },
  clearScreen: false
});
