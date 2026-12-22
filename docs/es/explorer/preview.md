# Vista previa

El panel de la derecha muestra el elemento seleccionado. Se muestra u oculta con
<kbd>Espacio</kbd>, el botón de la barra o el menú **Ver**.

| Tipo | Qué se ve |
|---|---|
| Texto | El texto tal cual, hasta 2.000 líneas (256 KB). **Cargar más** lee lo siguiente |
| Imágenes | La imagen, centrada, y su tamaño original (archivos de hasta 80 MB) |
| Archivos binarios | Los primeros bytes en hexadecimal y ASCII |
| Carpetas | Su contenido con iconos y tamaños; doble clic para abrir |
| Formatos de complementos | Lo que dibuje un [complemento](/plugins/) activado: Markdown, HTML, código en color, PDF, Office, SVG, tablas CSV |

## Imágenes, documentos y planos

Todos se mueven igual:

- <kbd>Ctrl</kbd> y la rueda, o dos dedos en el panel táctil, acercan donde está el puntero.
  Arrastra para moverte, y pulsa el porcentaje para volver a verlo entero.
- Una imagen con partes transparentes tiene detrás un tablero de cuadros.
- Las páginas de un PDF, un documento de Word o una presentación van una debajo de otra. La
  barra dice en qué página estás y pasa a la siguiente, y una búsqueda va a la página de la
  palabra.
- <kbd>Shift</kbd>+<kbd>Espacio</kbd>, o un doble clic, lo abre en toda la ventana. Ahí,
  <kbd>←</kbd> y <kbd>→</kbd> pasan a los otros archivos del mismo tipo, y <kbd>↑</kbd> y
  <kbd>↓</kbd> a las otras páginas.

## Elegir con qué se muestra

Cuando un complemento puede mostrar el elemento, un botón bajo su nombre dice cuál lo hace:
**Se muestra con Git**. Haz clic para cambiar a otro complemento o a la **vista propia de
Ferret**. En un repositorio de Git, por ejemplo, eliges entre su historia y sus archivos.

Ferret lo recuerda para todo lo de ese tipo: todos los `.csv`, todas las carpetas o todos los
repositorios de Git. Las elecciones están juntas en **Ajustes › Complementos**, en **Con qué se
muestra cada tipo**; **Automático** deja que decida Ferret otra vez.

## Sonido y vídeo

Las canciones y los vídeos se reproducen ahí mismo, con pausa, posición y volumen. Se usan
`ffmpeg` y `ffplay`; si no están, el archivo se abre en tu reproductor habitual.

Debajo están el tamaño, los permisos y la fecha de modificación, con **Detalles** y
**Abrir**.

La vista previa se prepara en segundo plano. Si cambias rápido de selección, las que
saltaste se cancelan: un archivo enorme nunca retrasa al siguiente.
