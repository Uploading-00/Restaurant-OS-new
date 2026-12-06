import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// The Rust server runs on the LAN; during desktop development the Vite dev
// server proxies nothing — the api-client targets ROS server URL directly.
export default defineConfig({
  // Relative asset URLs: the production server hosts every app under its
  // own path prefix (ROS_WEB_DIR — /admin/, /pos/, …), so absolute /assets
  // paths would collide between bundles. Dev servers and Tauri are unaffected.
  base: './',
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
