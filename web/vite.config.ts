import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

function buildTimestamp(): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return [
    now.getFullYear(),
    pad(now.getMonth() + 1),
    pad(now.getDate()),
    pad(now.getHours()),
    pad(now.getMinutes()),
    pad(now.getSeconds()),
  ].join('');
}

const buildTs = buildTimestamp();

export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    outDir: '../crates/ld-api/assets/web',
    emptyOutDir: true,
    chunkSizeWarningLimit: 1800,
    rollupOptions: {
      output: {
        entryFileNames: `assets/[name].${buildTs}.js`,
        chunkFileNames: `assets/[name].${buildTs}.js`,
        assetFileNames: `assets/[name].${buildTs}[extname]`,
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      '/api': 'http://127.0.0.1:8899',
      '/health': 'http://127.0.0.1:8899',
    },
  },
});
