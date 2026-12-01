import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

// `npm run dev` talks to `vdp release serve` on :8765 (VDP_API overrides).
export default defineConfig({
  plugins: [sveltekit()],
  server: {
    port: 5173,
    proxy: { '/api': process.env.VDP_API ?? 'http://localhost:8765' },
  },
});
