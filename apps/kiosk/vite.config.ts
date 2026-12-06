import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  // Relative asset URLs: the production server hosts every app under its
  // own path prefix (ROS_WEB_DIR — /admin/, /pos/, …), so absolute /assets
  // paths would collide between bundles. Dev servers and Tauri are unaffected.
  base: './',
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5177,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    outDir: 'dist',
  },
});
