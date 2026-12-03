import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// KDS runs on a wall-mounted tablet; the api-client targets the ROS server
// URL directly (no proxy) exactly like the POS app.
export default defineConfig({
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
