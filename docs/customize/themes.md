# Themes

Ferret ships nine themes from the GitHub, Dracula and One Dark Pro families, plus
**Ferret Dark** and **Ferret Light**. Pick one in **Settings › Themes & Mode**, and
optionally switch with the system's light and dark mode.

## The theme studio

**Edit** a theme to change it over a sample window, with the result next to the current
one. Ferret works out the hover, selection and focus shades from the accent and warns when
a text would be hard to read. Themes can be renamed, duplicated, starred and exported;
drop a `.toml` on Settings to install it after seeing it.

You can also choose the fonts of the interface and of code, a text size for the sidebar,
the list and the previewer, plain or colored file icons, a color per extension, the
corners of buttons and cards, the accent of your system, and the hours of the light and
dark themes.

## Icons and a see-through window

**Settings › Themes & Mode › File icons** has four families: **Material**, with an icon for each
language and tool; **Neon**, of light over dark glass; **Classic**, cardboard folders and sheets
of paper; and **Those of the System**, of the theme of the desktop. **Plain icons** draws them in one color instead.

**Opacity of the window** lets the desktop be seen through it, down to 40 %. Menus and dialogs stay
solid. The first time, Ferret has to be opened again. On Linux with X11 the desktop needs a
compositor, and a Windows computer without a graphics driver always has a solid window.

## Your own theme

A theme is a small TOML file in the `themes` folder inside the
[config folder](/customize/files). **Settings › Themes & Mode › Open themes folder**
opens it. Ferret watches the folder: save the file and the theme updates at once, no
restart needed. A file with a mistake shows the error in Settings and as a
notification, and the other themes keep working.

```toml
# ~/.config/ferret-rs/themes/midnight.toml
schema = 2
name = "Midnight"
dark = true

[colors]
background = "#0d1117"
surface = "#161b22"
surface_raised = "#1c2128"
sunken = "#090c10"
text = "#e6edf3"
text_muted = "#8b949e"
accent = "#58a6ff"
accent_text = "#0d1117"
border = "#30363d"
selection = "#1f3a5f"
hover = "#21262d"
danger = "#f85149"
warning = "#d29922"
success = "#3fb950"
done = "#d2a8ff"
link = "#58a6ff"
scrollbar = "#6e7681"
focus = "#58a6ff"
```

`dark` tells Ferret which base style to start from. Colors are `#rrggbb`. A token you
leave out keeps the value of the base dark or light theme, so a theme can be as short
as a single accent color.

## Tokens

| Token | Used for |
|---|---|
| `background` | The window and content background |
| `surface` | Panels: sidebar, previewer, toolbar |
| `surface_raised` | Menus, dialogs, cards |
| `sunken` | Inputs and wells |
| `text` / `text_muted` | Main and secondary text |
| `accent` / `accent_text` | Buttons, active items, and text drawn on them |
| `border` | Lines and outlines |
| `selection` | Selected rows and tiles |
| `hover` | Rows and buttons under the pointer |
| `danger` / `warning` / `success` | Destructive actions, warnings, done states |
| `done` | Completed items in the copier |
| `link` | Links |
| `scrollbar` | Scroll bars |
| `focus` | Keyboard focus ring |

The two bundled files in the repository,
[`themes/ferret-dark.toml`](https://github.com/jigonzalez930209/ferret/blob/main/themes/ferret-dark.toml)
and `ferret-light.toml`, are good starting points.
