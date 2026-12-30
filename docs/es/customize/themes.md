# Temas

Ferret trae nueve temas de las familias GitHub, Dracula y One Dark Pro, además de **Ferret
Dark** y **Ferret Light**. Elige uno en **Ajustes › Temas y modo** y, si quieres, que cambie
con el modo claro u oscuro del sistema.

## El estudio de temas

**Editar** un tema lo cambia sobre una ventana de muestra, con el resultado junto al actual.
Ferret calcula los tonos al apuntar, seleccionar y enfocar a partir del acento, y avisa si un
texto costaría leerse. Los temas se pueden renombrar, duplicar, destacar y exportar; suelta
un `.toml` sobre los Ajustes para verlo e instalarlo.

También puedes elegir las letras de la interfaz y del código, un tamaño de texto para la
barra lateral, la lista y la vista previa, iconos de archivo simples, rellenos o de colores,
un color por extensión, las esquinas de botones y tarjetas, el acento del sistema y las horas
de los temas claro y oscuro.

## Iconos y ventana transparente

**Ajustes › Temas y modo › Iconos de archivo** tiene cuatro familias: **Material**, con un icono para
cada lenguaje y herramienta; **Neón**, de luz sobre cristal oscuro; **Clásicos**, carpetas de cartón
y hojas de papel; y **los del sistema**, del tema del escritorio. **Iconos simples** los dibuja en un solo color.

**Opacidad de la ventana** deja ver el escritorio a través de ella, hasta el 40 %. Los menús y los
diálogos siguen opacos. La primera vez hay que abrir Ferret de nuevo. En Linux con X11 el escritorio
necesita un compositor, y un Windows sin controlador gráfico siempre tiene la ventana opaca.

## Tu propio tema

Un tema es un pequeño archivo TOML en la carpeta `themes`, dentro de la [carpeta de
configuración](/customize/files). **Ajustes › Temas y modo › Abrir la carpeta de temas** la
abre. Ferret la vigila: guarda el archivo y el tema cambia al momento. Si tiene un error, lo
dice en los Ajustes y en un aviso, y los demás temas siguen funcionando.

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

`dark` dice de qué estilo base partir. Los colores son `#rrggbb`. Lo que no pongas conserva el
valor del tema base, así que un tema puede ser solo un color de acento.

## Colores

| Nombre | Se usa en |
|---|---|
| `background` | El fondo de la ventana y del contenido |
| `surface` | Paneles: barra lateral, vista previa, barra de herramientas |
| `surface_raised` | Menús, diálogos y tarjetas |
| `sunken` | Cuadros de texto y zonas hundidas |
| `text` / `text_muted` | Texto principal y secundario |
| `accent` / `accent_text` | Botones, elementos activos y el texto sobre ellos |
| `border` | Líneas y contornos |
| `selection` | Filas y mosaicos seleccionados |
| `hover` | Filas y botones bajo el puntero |
| `danger` / `warning` / `success` | Acciones destructivas, avisos y estados correctos |
| `done` | Lo terminado en la copiadora |
| `link` | Enlaces |
| `scrollbar` | Barras de desplazamiento |
| `focus` | El borde de lo enfocado con el teclado |

Los dos archivos del repositorio,
[`themes/ferret-dark.toml`](https://github.com/jigonzalez930209/ferret/blob/main/themes/ferret-dark.toml)
y `ferret-light.toml`, son un buen punto de partida.
