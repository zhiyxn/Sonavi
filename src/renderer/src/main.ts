import { VueQueryPlugin } from '@tanstack/vue-query'
import { createPinia } from 'pinia'
import { createApp } from 'vue'
import { installTauriBridgeIfNeeded } from './bridge/tauri-bridge'
import App from './App.vue'
import './styles/tailwind.css'
import './styles/tokens.css'
import './styles/base.css'

installTauriBridgeIfNeeded()

const application = createApp(App)

application.use(createPinia())
application.use(VueQueryPlugin)
application.mount('#app')
