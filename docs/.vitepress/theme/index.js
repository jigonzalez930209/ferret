import DefaultTheme from 'vitepress/theme'
import Download from './Download.vue'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('Download', Download)
  },
}
