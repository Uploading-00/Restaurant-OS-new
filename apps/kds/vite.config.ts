import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// KDS runs on a wall-mounted tablet; the api-client targets the ROS server
// URL directly (no proxy) exactly like the POS app.
export default defineConfig({
  // Relative asset URLs: the production server hosts every app under its
  // own path prefix (ROS_WEB_DIR — /admin/, /pos/, …), so absolute /assets
  // paths would collide between bundles. Dev servers and Tauri are unaffected.
  base: './',
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5175,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    outDir: 'dist',
  },
});
