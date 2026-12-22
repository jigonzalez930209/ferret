import { defineConfig } from 'vitepress'

const repo = 'https://github.com/jigonzalez930209/ferret'

export default defineConfig({
  title: 'Ferret',
  description: 'A fast, native file explorer for Linux, Windows and macOS, written in Rust.',
  // Served from https://jigonzalez930209.github.io/ferret/
  base: '/ferret/',
  cleanUrls: true,
  lastUpdated: true,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: '/ferret/logo.svg' }]],
  themeConfig: {
    logo: '/logo.svg',
    nav: [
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
