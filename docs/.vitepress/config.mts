import { defineConfig } from 'vitepress'

const repo = 'https://github.com/jigonzalez930209/ferret'

export default defineConfig({
  title: 'Ferret',
  description: 'A fast, native file explorer for Linux and Windows, written in Rust.',
  // Served from https://jigonzalez930209.github.io/ferret/
  base: '/ferret/',
  cleanUrls: true,
  lastUpdated: true,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: '/ferret/logo.svg' }]],
  locales: {
    root: { label: 'English', lang: 'en' },
    es: {
      label: 'Español',
      lang: 'es',
      link: '/es/guide/first-steps',
      description: 'Un explorador de archivos rápido y nativo para Linux y Windows.',
      themeConfig: {
        nav: [
          { text: 'En un minuto', link: '/es/one-minute' },
          { text: 'Guía', link: '/es/guide/first-steps' },
          { text: 'Atajos', link: '/es/customize/shortcuts' },
          { text: 'Descargar', link: `${repo}/releases` },
        ],
        sidebar: [
          {
            text: 'Empezar',
            items: [
              { text: 'Primeros pasos', link: '/es/guide/first-steps' },
              { text: 'La ventana de un vistazo', link: '/es/guide/interface' },
              { text: 'Complementos', link: '/es/guide/plugins' },
            ],
          },
          {
            text: 'Explorador',
            items: [
              { text: 'Navegación y pestañas', link: '/es/explorer/navigation' },
              { text: 'Vistas', link: '/es/explorer/views' },
              { text: 'Trabajar con archivos', link: '/es/explorer/files' },
              { text: 'La copiadora', link: '/es/explorer/copier' },
              { text: 'Filtrar y buscar', link: '/es/explorer/search' },
              { text: 'Vista previa', link: '/es/explorer/preview' },
            ],
          },
          {
            text: 'Personalizar',
            items: [
              { text: 'Temas', link: '/es/customize/themes' },
              { text: 'Teclado y ratón', link: '/es/customize/shortcuts' },
              { text: 'Ajustes', link: '/es/customize/settings' },
            ],
          },
          {
            text: 'Proyecto',
            items: [{ text: 'Qué valoran los usuarios', link: '/es/project/users' }],
          },
        ],
      },
    },
  },
  themeConfig: {
    logo: '/logo.svg',
    nav: [
      { text: 'In one minute', link: '/one-minute' },
      { text: 'Guide', link: '/guide/introduction' },
      { text: 'Shortcuts', link: '/customize/shortcuts' },
      { text: 'Plugins', link: '/plugins/' },
      { text: 'Develop', link: '/develop/building' },
      { text: 'Changelog', link: '/project/changelog' },
      { text: 'Download', link: `${repo}/releases` },
    ],
    sidebar: [
      {
        text: 'Getting started',
        items: [
          { text: 'Introduction', link: '/guide/introduction' },
          { text: 'Installation', link: '/guide/installation' },
          { text: 'First steps', link: '/guide/first-steps' },
          { text: 'The window at a glance', link: '/guide/interface' },
          { text: 'Plugins', link: '/guide/plugins' },
        ],
      },
      {
        text: 'Explorer',
        items: [
          { text: 'Navigation, tabs and history', link: '/explorer/navigation' },
          { text: 'List, grid and columns', link: '/explorer/views' },
          { text: 'Selecting and file operations', link: '/explorer/files' },
          { text: 'Filter and search', link: '/explorer/search' },
          { text: 'Previewer', link: '/explorer/preview' },
          { text: 'Details and permissions', link: '/explorer/details' },
          { text: 'The copier', link: '/explorer/copier' },
        ],
      },
      {
        text: 'Customize',
        items: [
          { text: 'Settings', link: '/customize/settings' },
          { text: 'Themes', link: '/customize/themes' },
          { text: 'Keyboard and mouse', link: '/customize/shortcuts' },
          { text: 'Files and folders', link: '/customize/files' },
        ],
      },
      {
        text: 'Plugins',
        items: [
          { text: 'Overview', link: '/plugins/' },
          { text: 'Writing a plugin', link: '/plugins/writing' },
          { text: 'Protocol reference', link: '/plugins/protocol' },
          { text: 'Bundled examples', link: '/plugins/examples' },
        ],
      },
      {
        text: 'Develop',
        items: [
          { text: 'Building from source', link: '/develop/building' },
          { text: 'Architecture', link: '/develop/architecture' },
          { text: 'What depends on the system', link: '/develop/systems' },
          { text: 'Crates and examples', link: '/develop/crates' },
          { text: 'Translating', link: '/develop/translating' },
          { text: 'Testing', link: '/develop/testing' },
          { text: 'Releasing', link: '/develop/releasing' },
        ],
      },
      {
        text: 'Project',
        items: [
          { text: 'Roadmap', link: '/project/roadmap' },
          { text: 'What users value', link: '/project/users' },
          { text: 'How fast it is', link: '/project/times' },
          { text: 'The table of NTFS', link: '/project/ntfs-table' },
          { text: 'Contributing', link: '/project/contributing' },
          { text: 'Changelog', link: '/project/changelog' },
          { text: 'Security', link: '/project/security' },
          { text: 'License', link: '/project/license' },
        ],
      },
    ],
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: { pattern: `${repo}/edit/main/docs/:path`, text: 'Edit this page on GitHub' },
    search: { provider: 'local' },
    footer: {
      message: 'Released under the MIT or Apache-2.0 license.',
      copyright: 'Ferret contributors',
    },
  },
})
