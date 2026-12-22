# Vista previa

El panel de la derecha muestra el elemento seleccionado. Se muestra u oculta con
<kbd>Espacio</kbd>, el botón de la barra o el menú **Ver**.

| Tipo | Qué se ve |
|---|---|
| Texto | El texto tal cual, hasta 2.000 líneas (256 KB). **Cargar más** lee lo siguiente |
| Imágenes | La imagen a escala (archivos de hasta 80 MB) y su tamaño original |
| Archivos binarios | Los primeros bytes en hexadecimal y ASCII |
| Carpetas | Su contenido con iconos y tamaños; doble clic para abrir |
| Formatos de complementos | Lo que dibuje un [complemento](/plugins/) activado: Markdown, HTML, código en color, PDF, Office, SVG, tablas CSV |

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
