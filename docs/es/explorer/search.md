# Filtrar y buscar

El cuadro de la barra de herramientas hace dos cosas.

## Filtrar mientras escribes

Al escribir, la carpeta actual se reduce a los nombres que contienen el texto (sin distinguir
mayúsculas). Es inmediato incluso con decenas de miles de elementos. Vacía el cuadro o pulsa
<kbd>Esc</kbd> para verlo todo otra vez.

El botón junto al filtro abre un menú con tipos, fechas, tamaños, las extensiones de la carpeta y
tus etiquetas: escribe el filtro por ti y puede guardarlo como colección.

## Buscar en las subcarpetas

Pulsa <kbd>Intro</kbd> en el cuadro para buscar en **todas las subcarpetas** de la actual.
Los resultados aparecen a medida que se encuentran. La búsqueda:

- mira los nombres (más abajo, cómo buscar en el contenido);
- omite lo oculto, salvo que se esté mostrando (<kbd>Ctrl</kbd>+<kbd>H</kbd>);
- no sigue enlaces simbólicos, así que no puede dar vueltas sin fin;
- se detiene a los 5.000 resultados;
- se cancela en cuanto vas a otra carpeta o empiezas otra búsqueda.

<kbd>Ctrl</kbd>+<kbd>F</kbd> lleva el cursor al cuadro desde cualquier sitio.

## Dentro de los archivos y otros filtros

| Escribe | Encuentra |
|---|---|
| `content:"dos palabras"` | Archivos con ese texto dentro, también los que sabe leer un complemento |
| `re:^IMG_\d+` | Nombres que cumplen una expresión regular |
| `duration:>10m` | Sonidos y vídeos más largos (también `90s`, `1h30m`, `<1:30`) |
| `width:>=1920`, `height:<600` | Imágenes y vídeos por su tamaño en píxeles |
| `dimensions:>=1920x1080` | Lo mismo, las dos medidas a la vez |

`duration:` y el tamaño de los vídeos necesitan FFmpeg (`ffprobe`) instalado.

Cada filtro en uso aparece bajo la barra; haz clic en él para quitarlo. Los resultados dicen
en qué carpeta están y, con `content:`, la línea donde está el texto. Su menú tiene **Mostrar en su carpeta**. **Ajustes › Comportamiento ›
La búsqueda omite lo que ignora Git** deja fuera lo que indica `.gitignore`.

## Búsqueda instantánea

**Ajustes › Comportamiento** puede guardar los nombres de las carpetas que elijas en un
pequeño índice, para que buscar en ellas sea inmediato incluso en discos lentos. Tú decides
qué carpetas, qué dejar fuera y cuánto puede ocupar. Sigue los cambios por sí solo y se puede
borrar en cualquier momento.

Marca **También lo que hay dentro de los archivos** y Ferret leerá además, poco a poco, los textos,
imágenes y vídeos de esas carpetas. Después, `content:` solo abre los archivos que pueden tener el
texto, y los filtros de duración y tamaño responden al momento. Los textos no se guardan, solo
marcas de lo que contienen, en un archivo que solo tú puedes leer. Lo que cambia se vuelve a leer.

**Al día en todo momento** hace que el sistema avise a Ferret de lo que cambia, y un archivo nuevo se encuentra en un
segundo más o menos. En Linux hay un límite de carpetas vigiladas; si se pasa, cada búsqueda mira el disco, y es más lenta.

## Reglas con complementos

Una regla de **Archivo › Reglas automáticas** puede dar cada archivo nuevo a un complemento.
Cuando este propone otro nombre o lugar, no se hace nada: espera en **Por revisar**, donde lo
aceptas o lo descartas. **Hacer lo que proponga sin preguntarme** lo hace al momento, solo dentro
de la carpeta de la regla. Las dos cosas se deshacen con <kbd>Ctrl</kbd>+<kbd>Z</kbd>.
