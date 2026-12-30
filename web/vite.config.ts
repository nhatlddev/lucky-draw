import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { defineConfig, type Plugin } from 'vite';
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

function gzipPrecompressPlugin(outDir: string): Plugin {
  return {
    name: 'ld-gzip-precompress',
    apply: 'build',
    closeBundle() {
      const assetsDir = path.resolve(__dirname, outDir, 'assets');
      if (!fs.existsSync(assetsDir)) {
        return;
      }

      for (const name of fs.readdirSync(assetsDir)) {
        if (!name.endsWith('.js') && !name.endsWith('.css')) {
          continue;
        }

        const fullPath = path.join(assetsDir, name);
        const raw = fs.readFileSync(fullPath);
        const gz = zlib.gzipSync(raw, { level: 9 });
        if (gz.length < raw.length) {
          fs.writeFileSync(`${fullPath}.gz`, gz);
        }
      }
    },
  };
}

const buildTs = buildTimestamp();
const outDir = '../crates/ld-api/assets/web';

export default defineConfig({
  plugins: [react(), tailwindcss(), gzipPrecompressPlugin(outDir)],
  build: {
    outDir,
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
