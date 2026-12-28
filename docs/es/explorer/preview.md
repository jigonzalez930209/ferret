# Vista previa

El panel de la derecha muestra el elemento seleccionado. Se muestra u oculta con
<kbd>Espacio</kbd>, el botón de la barra o el menú **Ver**.

| Tipo | Qué se ve |
|---|---|
| Texto | El texto tal cual, hasta 2.000 líneas (256 KB). **Cargar más** lee lo siguiente |
| Imágenes | La imagen, centrada, y su tamaño original (archivos de hasta 80 MB) |
| Accesos directos de Windows | Adónde van |
| Otros archivos | Su icono. **Mostrar sus bytes** los abre en hexadecimal y ASCII |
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
  <kbd>←</kbd> y <kbd>→</kbd> pasan a los otros archivos del mismo tipo, y <kbd>RePág</kbd> y
  <kbd>AvPág</kbd> a las otras páginas. <kbd>↑</kbd> y <kbd>↓</kbd> también, o recorren una página
  que no cabe.
- En toda la ventana, <kbd>F</kbd> o un doble clic enseña la página entera y <kbd>W</kbd> la pone
  tan ancha como la ventana. <kbd>+</kbd>, <kbd>-</kbd> y <kbd>0</kbd> cambian el tamaño.

### Ordenar las páginas

Cuando su complemento sabe hacerlo, como el de PDF, un documento en toda la ventana tiene el botón
**Ordenar las páginas**:

- Arrastra una página a otro sitio. Con <kbd>Ctrl</kbd> y <kbd>Shift</kbd> eliges varias, como con
  los archivos.
- <kbd>Supr</kbd> quita las elegidas, dos botones las giran y <kbd>Ctrl</kbd>+<kbd>Z</kbd> deshace.
- **Guardar una copia** hace un documento nuevo al lado de este, que no cambia.

### Contenido

Si un documento tiene títulos o marcadores, el botón **Contenido** los muestra, y cada uno lleva a su
sitio. En un documento por páginas está junto al número de página.

### Rellenar formularios

Un PDF con un formulario muestra **Rellenar el formulario** en el panel, y en toda la ventana sus
campos están en azul sobre la página:

- Escribe en ellos, marca las casillas y elige en las listas. <kbd>Tab</kbd> va al siguiente y
  <kbd>Esc</kbd> sale del campo.
- **Guardar una copia** hace un documento nuevo al lado de este, que no cambia. Si queda vacío un
  campo obligatorio, primero se marca en rojo; pulsa otra vez para guardar igualmente.
- Lo escrito se conserva mientras miras otros archivos, hasta que cierras Ferret.

### Medir una imagen

En toda la ventana, pulsa <kbd>M</kbd> o **Medir**:

- Marca dos puntos para una distancia, o varios para seguir una línea. Un doble clic la termina.
- Vuelve a hacer clic en el primer punto para rodear algo y saber su área.
- Se mide en píxeles hasta que hay una escala. Dibuja una línea sobre algo que conozcas, pulsa
  **Fijar la escala…** y escribe cuánto mide, como `25 mm`. Algunos complementos ya dan la escala.

Sin el ratón, las flechas llevan el punto, más deprisa con <kbd>Mayús</kbd>, <kbd>Espacio</kbd> lo pone
e <kbd>Intro</kbd> termina la línea.

<kbd>Esc</kbd> quita la línea y después la regla.

### Textos en una imagen

Cuando un complemento encuentra textos en una imagen, quedan marcados encima. Haz clic en uno, o
arrastra sobre varios, y <kbd>Ctrl</kbd>+<kbd>C</kbd> los copia. <kbd>Ctrl</kbd>+<kbd>A</kbd> los
selecciona todos.

## Comparar dos archivos

Selecciona dos archivos y pulsa <kbd>Alt</kbd>+<kbd>D</kbd>:

- **Los textos** van línea a línea, seguidos o lado a lado.
- **Las imágenes** tienen entre ellas una cortina que se arrastra. **Diferencias** muestra en rojo
  lo que cambia, y **Lado a lado** mueve las dos a la vez. La rueda acerca y el botón derecho mueve.
- **Los documentos y las tablas** que un complemento sabe leer van lado a lado, por párrafos y
  filas, con las palabras que cambian. Si el archivo también es texto, pulsa **Como documentos**.

## Modelos 3D

Con el complemento **3D Models**, arrastra para girar el modelo hacia donde quieras, usa la rueda
para acercarlo y arrastra con el botón derecho para moverlo. Está sobre un suelo cuadriculado; los
botones de debajo ocultan el suelo, vuelven a la primera vista y hacen que gire solo. Hay más:

- **Cortar con un plano** enseña lo que hay dentro. Elige el eje (X, Y o Z), arrastra la barra para
  mover el plano y quita un lado o el otro. Lo macizo se ve rayado.
- **Bordes de los triángulos** dibuja la malla sobre el modelo.
- **Piezas**, cuando el modelo las tiene: el ojo oculta una, y su nombre la deja sola.

Una esquina dice cuánto mide el modelo y su volumen. No hay volumen si la superficie tiene
agujeros, porque entonces no tiene interior.

## Elegir con qué se muestra

Cuando un complemento puede mostrar el elemento, un botón bajo su nombre dice cuál lo hace:
**Se muestra con Git**. Haz clic para cambiar a otro complemento o a la **vista propia de
Ferret**. En un repositorio de Git, por ejemplo, eliges entre su historia y sus archivos.

Ferret lo recuerda para todo lo de ese tipo: todos los `.csv`, todas las carpetas o todos los
repositorios de Git. Las elecciones están juntas en **Ajustes › Complementos**, en **Con qué se
muestra cada tipo**; **Automático** deja que decida Ferret otra vez.

## Sonido y vídeo

Las canciones y los vídeos se reproducen ahí mismo, con pausa, posición y volumen. Un doble
clic, o <kbd>Intro</kbd>, los reproduce en toda la ventana: <kbd>Espacio</kbd> pausa,
<kbd>←</kbd> y <kbd>→</kbd> pasan a los otros archivos, y <kbd>Esc</kbd> pausa y vuelve. En la
vista previa, <kbd>Esc</kbd> también pausa. Se usan `ffmpeg` y `ffplay`; si no están, el
archivo se abre en tu reproductor habitual.

Las imágenes se abren en Ferret de la misma forma. Para abrirlo todo con sus aplicaciones,
apaga **Abrir sonido, vídeo e imágenes en Ferret** en **Ajustes › Comportamiento**; para uno
solo, <kbd>Ctrl</kbd>+<kbd>Intro</kbd>.

Debajo están la fecha de modificación y si es de solo lectura, con **Detalles** y **Abrir**.
Los permisos y las sumas de comprobación están en los detalles.

La vista previa se prepara en segundo plano. Si cambias rápido de selección, las que
saltaste se cancelan: un archivo enorme nunca retrasa al siguiente.
