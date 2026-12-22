# Filtrar y buscar

El cuadro de la barra de herramientas hace dos cosas.

## Filtrar mientras escribes

Al escribir, la carpeta actual se reduce a los nombres que contienen el texto (sin distinguir
mayúsculas). Es inmediato incluso con decenas de miles de elementos. Vacía el cuadro o pulsa
<kbd>Esc</kbd> para verlo todo otra vez.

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
| `content:"dos palabras"` | Archivos con ese texto dentro |
| `re:^IMG_\d+` | Nombres que cumplen una expresión regular |

Cada filtro en uso aparece bajo la barra; haz clic en él para quitarlo. Los resultados dicen
en qué carpeta están, y su menú tiene **Mostrar en su carpeta**. **Ajustes › Comportamiento ›
La búsqueda omite lo que ignora Git** deja fuera lo que indica `.gitignore`.

## Búsqueda instantánea

**Ajustes › Comportamiento** puede guardar los nombres de las carpetas que elijas en un
pequeño índice, para que buscar en ellas sea inmediato incluso en discos lentos. Tú decides
qué carpetas, qué dejar fuera y cuánto puede ocupar. Sigue los cambios por sí solo y se puede
borrar en cualquier momento.
