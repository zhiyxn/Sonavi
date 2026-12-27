import { resolve } from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import { defineConfig, type Plugin } from 'vite'

function rendererCspPlugin(): Plugin {
  return {
    name: 'sonavi-renderer-csp',
    transformIndexHtml: {
      order: 'pre',
      handler(html, context) {
        const connectSources = context.server
          ? "'self' ipc: http://ipc.localhost https://ipc.localhost ws://localhost:*"
          : "'self' ipc: http://ipc.localhost https://ipc.localhost"
        return html.replace('__SONAVI_CONNECT_SOURCES__', connectSources)
      }
    }
  }
}

export default defineConfig({
  root: resolve('src/renderer'),
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1'
  },
  resolve: {
    alias: {
      '@': resolve('src/renderer/src')
    }
  },
  build: {
    outDir: resolve('dist-renderer'),
    emptyOutDir: true,
    rollupOptions: {
      input: resolve('src/renderer/index.html')
    }
  },
  plugins: [rendererCspPlugin(), vue(), tailwindcss()]
})
