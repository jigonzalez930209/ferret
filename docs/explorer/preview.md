# Previewer

The panel on the right shows the selected item. Toggle it with <kbd>Space</kbd>, the
toolbar button or **View › Previewer**.

| Kind | What you see |
|---|---|
| Source code and text | Syntax highlighting for 100+ languages, up to 2,000 lines (256 KB) |
| Markdown | Headings, paragraphs, lists, quotes and code blocks |
| Images | A scaled preview (files up to 80 MB) and the original size |
| Binary files | A hex and ASCII dump of the first bytes |
| Folders | Structured list of folders and files with icons and sizes (or item counts); double-click to open |
| Plugin formats | Whatever an enabled [previewer plugin](/plugins/) renders, such as CSV tables |

Below the preview: size, permissions and modification time, plus **Details** and
**Open**.

Previews load on a background worker. Moving the selection quickly cancels the
previews you skipped, so a huge file never holds up the next one.
