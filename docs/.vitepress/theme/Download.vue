<script setup>
import { onMounted, ref } from 'vue'
import { useData } from 'vitepress'
import { packages, system } from './packages.js'

const { lang } = useData()
const found = ref([])
const computer = ref(null)
const version = ref('')

const texts = {
  en: { title: 'Download Ferret', for: 'for', all: 'Other systems and sums' },
  es: { title: 'Descargar Ferret', for: 'para', all: 'Otros sistemas y sumas' },
}
const text = () => texts[lang.value.slice(0, 2)] ?? texts.en

onMounted(async () => {
  const data = navigator.userAgentData
  const hints = await data?.getHighEntropyValues(['architecture']).catch(() => null)
  computer.value = system(navigator.userAgent, navigator.platform, hints?.architecture)
  if (!computer.value) return
  try {
    const answer = await fetch('https://api.github.com/repos/jigonzalez930209/ferret/releases/latest')
    if (!answer.ok) return
    const release = await answer.json()
    version.value = release.tag_name
    found.value = packages(computer.value, release.assets)
  } catch {
    // Without an answer the button "Download" above still leads to the releases.
  }
})
</script>

<template>
  <section v-if="found.length" class="download">
    <h2>{{ text().title }} {{ version }}</h2>
    <p>
      {{ text().for }} {{ { windows: 'Windows', macos: 'macOS', linux: 'Linux' }[computer.os] }}
      {{ computer.os === 'macos' ? 'Apple silicon' : computer.arch === 'aarch64' ? 'ARM64' : 'x86-64' }}
    </p>
    <p class="choices">
      <a v-for="(one, i) in found" :key="one.name" :href="one.url" :class="{ first: i === 0 }">{{ one.label }}</a>
    </p>
    <a href="https://github.com/jigonzalez930209/ferret/releases">{{ text().all }}</a>
  </section>
</template>

<style scoped>
.download { margin-top: 48px; text-align: center; }
.download h2 { border: 0; margin: 0 0 4px; padding: 0; }
.choices { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
.choices a {
  border: 1px solid var(--vp-c-divider);
  border-radius: 20px;
  padding: 4px 18px;
  text-decoration: none;
}
.choices a.first {
  background: var(--vp-button-brand-bg);
  border-color: transparent;
  color: var(--vp-button-brand-text);
}
</style>
