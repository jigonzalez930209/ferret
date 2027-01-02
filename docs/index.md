---
layout: home

hero:
  name: Ferret
  text: A file explorer that never makes you wait
  tagline: Native, fast and keyboard-friendly. Linux and Windows, written in Rust.
  image:
    src: /logo.svg
    alt: Ferret
  actions:
    - theme: brand
      text: Get started
      link: /guide/introduction
    - theme: alt
      text: In one minute
      link: /one-minute
    - theme: alt
      text: Download
      link: https://github.com/jigonzalez930209/ferret/releases
    - theme: alt
      text: Write a plugin
      link: /plugins/

features:
  - icon: ⚡
    title: Nothing blocks the window
    details: Listing, search, previews, thumbnails, hashing and copies all run in the background and can be cancelled.
  - icon: 🗂️
    title: Three views, remembered per folder
    details: A sortable list, a grid with cached thumbnails and Miller columns. Each folder keeps the view you chose.
  - icon: 👁️
    title: Previewer
    details: Images, hex dumps, folder contents and plugin previews for Markdown, HTML, code and documents, right next to the list.
  - icon: 🚚
    title: A real copier
    details: Queue, pause and resume, live and average speed, ETA, checksum verification, conflict rules and an error log that never stops the batch.
  - icon: 🎨
    title: Themes
    details: Nine built-in themes plus your own TOML themes, reloaded the moment you save them.
  - icon: 🧩
    title: Plugins in any language
    details: A plugin is a folder with a manifest and a program that answers one JSON line. Add menu actions and previewers.
---

<Download />

<div style="margin-top: 48px">

![Ferret with the list view and the previewer](/screenshots/list-preview.png)

</div>
