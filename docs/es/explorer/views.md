# Lista, cuadrícula, columnas y mapa de uso del disco

Cambia de vista con los botones de la barra, el menú **Ver** o
<kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> / <kbd>4</kbd> /
<kbd>5</kbd>. Ferret recuerda la
vista que eliges **para cada carpeta**. Las que nunca has cambiado usan la predeterminada de
los Ajustes.

## Lista

![Vista de lista](/screenshots/list-preview.png)

Nombre, tamaño y fecha de modificación en columnas. Haz clic en el título de una columna
para ordenar por ella, y otra vez para invertir el orden: una flecha junto al título indica
la dirección. Las carpetas van primero y los nombres se ordenan de forma natural (`file2`
antes que `file10`).

**Ancho de las columnas.** Arrastra la línea entre dos títulos; la columna del nombre ocupa
el resto y los nombres largos terminan en «…». Haz doble clic en una línea para volver a los
anchos de fábrica. Los anchos se guardan, y si la ventana es muy estrecha se encogen antes
el tamaño y la fecha que los nombres.

**Columnas de los complementos.** Con el botón derecho sobre los títulos eliges las de los
complementos que tengas (páginas, artista, cámara…). Se puede ordenar por ellas, cambiar su ancho y
usarlas en el filtro por su nombre, como en `pages:>10`.

**Tamaño de las carpetas.** Una carpeta muestra su número de elementos y el tamaño de todo
lo que contiene, `12 elementos / 3.4 GB`. Mientras se mide, unos puntos en movimiento siguen
al número. Ordenar por tamaño usa estos datos cuando ya están.

Se miden en segundo plano y **se recuerdan de una vez para otra** en una pequeña base de
datos de tu carpeta de caché (`folder-sizes.redb`). Volver a medir solo lee las carpetas que
cambiaron, así que es rápido incluso en árboles grandes. Para que los números sean
correctos:

- una carpeta cuyo contenido cambió (algo añadido, quitado o renombrado) se lee de nuevo;
- lo recordado se vuelve a leer a los tres días, lo que detecta también los archivos que
  crecieron sin cambiar de sitio;
- <kbd>Ctrl</kbd>+<kbd>R</kbd> (Actualizar) y cualquier cambio hecho con Ferret miden otra
  vez; **Analizar de nuevo**, en el mapa de uso del disco, lo lee todo.

En **Ajustes › General › Uso del disco** puedes dejar nombres, patrones o carpetas fuera de
los tamaños y del mapa, igual que de los informes.

La medida no sale del disco de la carpeta (no cuenta otros sistemas de archivos montados) ni
sigue enlaces simbólicos.

### Carpetas que se abren dentro de la lista

La flecha de una carpeta muestra lo que tiene debajo de su línea, sin salir de donde estás. Con el teclado,
<kbd>→</kbd> la abre y <kbd>←</kbd> la cierra. Funciona mientras los archivos no estén bajo encabezados, y se
desactiva en **Ajustes › Comportamiento › Las carpetas se abren dentro de la lista**.

## Cuadrícula

![Vista de cuadrícula](/screenshots/grid.png)

Mosaicos grandes con **miniaturas** de las imágenes (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF).
Se preparan en segundo plano y las 600 más recientes quedan en memoria, así que volver atrás
es inmediato.

## Columnas

![Vista de columnas](/screenshots/columns.png)

Columnas de Miller, como en el Finder de macOS: al seleccionar una carpeta su contenido se
abre en la columna siguiente, y puedes recorrer un árbol profundo sin perderte.

## Mapa de uso del disco

![Mapa de uso del disco](/screenshots/map.png)

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>U</kbd>, **Analizar uso del disco** en el menú de una
carpeta o **Ver › Mapa de uso del disco** (<kbd>Ctrl</kbd>+<kbd>4</kbd> en la pestaña
actual) muestran en qué se va el espacio, de cuatro formas:

- **Mapa de rectángulos**: rectángulos proporcionales con las subcarpetas dentro.
- **Anillos**: anillos concéntricos de hasta 4 niveles; haz clic en el centro para subir.
- **Cascada**: barras horizontales de arriba abajo con el tamaño y la proporción de hasta 4
  niveles.
- **Burbujas**: círculos proporcionales, para comparar de un vistazo.

En todas ellas:

- Apunta a un elemento para ver su tamaño y porcentaje; haz clic para seleccionarlo y clic
  derecho para su menú.
- Haz doble clic en una carpeta para abrir su mapa; atrás, adelante, subir y la ruta recorren
  los mapas sin cambiar la forma elegida.
- En una ventana ancha, una leyenda lo muestra todo por tamaño.
- El botón de actualizar (**Volver a medir las carpetas**) lo lee todo otra vez.

El mapa se abre en su propia pestaña y nunca se recuerda como vista de una carpeta.

## Fotos

<kbd>Ctrl</kbd>+<kbd>5</kbd> muestra solo las fotos y los vídeos de la carpeta, enteros y uno al lado de otro, bajo el
mes en que se hicieron (la fecha de la cámara o, si falta, la del archivo). Los botones de arriba cambian a años o días y llevan
directamente a uno; el control deslizante, o <kbd>Ctrl</kbd> con la rueda, cambia el tamaño. Las
carpetas están encima, a un clic.

## Archivos bajo encabezados

**Ver › Agrupar por tipo** (o fecha, inicial, tamaño) pone los archivos de cualquier vista bajo encabezados: tipo, fecha, inicial o
tamaño. Un clic en un encabezado selecciona sus archivos.

## Un vistazo a una carpeta

Deja el ratón quieto sobre una carpeta y Ferret muestra sus primeros archivos. Se desactiva en
**Ajustes › Comportamiento › Ver lo que hay en una carpeta al pasar el ratón**.

## Archivos en la nube

En las carpetas de Dropbox, OneDrive, Nextcloud e iCloud Drive, una pequeña marca indica si
un archivo está solo en línea, en este equipo, siempre guardado aquí, o es una copia en
conflicto. Apunta a ella para leerla. Solo se usa lo que el propio servicio escribe en el
disco: Ferret no entra en tu cuenta.

En Windows, el botón derecho sobre uno de estos archivos o carpetas ofrece **Conservar siempre en este equipo** y
**Liberar espacio**. El servicio lo hace a su ritmo.

## Archivos ocultos

<kbd>Ctrl</kbd>+<kbd>H</kbd> muestra u oculta los archivos ocultos en todas las vistas y
pestañas: los que empiezan por un punto, los que Windows marca como ocultos y los que ocultas
tú.

Para ocultar algo, haz clic derecho sobre ello y elige **Ocultar en Ferret**. El archivo no
cambia y los demás programas lo siguen viendo: es una lista propia de Ferret, que sigue lo que
renombras o mueves. Con los ocultos a la vista, **Dejar de ocultar** en el mismo menú lo
devuelve; **Ajustes › General** lo hace con todos a la vez.
