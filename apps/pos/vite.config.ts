import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// The Rust server runs on the LAN; during desktop development the Vite dev
// server proxies nothing — the api-client targets ROS server URL directly.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    outDir: 'dist',
  },
});
