# Seleccionar y trabajar con archivos

## Seleccionar

| Acción | Cómo |
|---|---|
| Seleccionar uno | Clic |
| Añadir o quitar uno | <kbd>Ctrl</kbd>+clic |
| Seleccionar un tramo | <kbd>Shift</kbd>+clic o <kbd>Alt</kbd>+clic, o <kbd>Shift</kbd>+flechas |
| Seleccionar con un recuadro | Arrastrar desde el espacio vacío, o desde una fila lejos de su icono y su nombre |
| Añadir un recuadro a lo seleccionado | <kbd>Shift</kbd>+arrastrar o <kbd>Alt</kbd>+arrastrar; <kbd>Ctrl</kbd>+arrastrar invierte lo que toca |
| Seleccionar todo | <kbd>Ctrl</kbd>+<kbd>A</kbd> |
| Mover el cursor | <kbd>↑</kbd> <kbd>↓</kbd>, <kbd>Inicio</kbd>, <kbd>Fin</kbd>, <kbd>Re Pág</kbd>, <kbd>Av Pág</kbd> |
| No seleccionar nada | Clic en el espacio vacío |

## Operaciones

| Operación | Atajo | Notas |
|---|---|---|
| Carpeta nueva | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | Pide un nombre |
| Archivo nuevo | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd> | Archivo vacío |
| Renombrar | <kbd>F2</kbd> | Ahí mismo; <kbd>Intro</kbd> guarda y <kbd>Esc</kbd> cancela |
| Copiar / Cortar | <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> | |
| Pegar | <kbd>Ctrl</kbd>+<kbd>V</kbd> | En la carpeta actual, o **Pegar en la carpeta** en el menú de otra |
| Copiar en… / Mover a… | <kbd>F5</kbd> / <kbd>F6</kbd> | Elige la carpeta de destino |
| Mover a la papelera | <kbd>Supr</kbd> | Usa la papelera del sistema |
| Eliminar para siempre | <kbd>Shift</kbd>+<kbd>Supr</kbd> | Siempre pregunta antes |
| Copiar la ruta | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Rutas completas, una por línea |
| Abrir con su programa | <kbd>Ctrl</kbd>+<kbd>Intro</kbd> | Los archivos también se abren con <kbd>Intro</kbd> |

Todo lo que se copia o mueve pasa por [la copiadora](/es/explorer/copier), así que la ventana
nunca se bloquea. Una copia en la misma carpeta recibe un nombre libre (`informe (2).pdf`).

## El portapapeles y otros programas

Los archivos copiados o cortados en Ferret se pegan en otros exploradores (el de Windows, Archivos
de GNOME, Dolphin, Thunar…), y los de otros programas se pegan en Ferret, con
<kbd>Ctrl</kbd>+<kbd>V</kbd> o desde el menú. Si se cortaron, se mueven. En una terminal o en un
editor de texto obtienes sus rutas.

## Menús contextuales

Haz clic derecho en un archivo o carpeta para ver sus acciones, como **Abrir en una pestaña
nueva**, **Añadir a Destacados**, las de los complementos y **Detalles**. En el espacio vacío
de una carpeta están **Carpeta nueva**, **Archivo nuevo**, **Pegar**, **Seleccionar todo**,
**Mostrar archivos ocultos**, **Actualizar** y **Detalles de la carpeta…**

Los controles que hay arriba en el menú de un archivo abren **Ajustes → General → Menú del botón derecho**: cambia el
orden, pon entradas en **Más…** u ocúltalas. Lo oculto se sigue encontrando al escribir su nombre, y **Menú original**
lo devuelve todo.

## Convertir

**Convertir a…**, en el menú de los archivos, muestra los formatos en que se pueden escribir todos los
elegidos: las imágenes con Ferret, y otros con los complementos que tengas. El archivo nuevo queda
junto al original, que no cambia, y <kbd>Ctrl</kbd>+<kbd>Z</kbd> lo deshace.

## Plantillas

Los archivos de la carpeta de plantillas del sistema (`~/Plantillas` en Linux) están en el menú **Nuevo** de todas las
carpetas. Pulsa con el botón derecho en cualquier archivo o carpeta y elige **Usar como plantilla** para añadirlo;
**Carpeta de plantillas** abre el sitio donde están.

## Enlaces

**Crear enlace** hace un enlace junto al original, y **Pegar como enlace** enlaza en esta carpeta lo que has copiado.
Los enlaces llevan una flecha pequeña, y los que han perdido su original, una cadena rota. **Ir a donde apunta**
muestra el original. **Crear enlace duro** da a un archivo un segundo nombre en el mismo disco.

En Windows los enlaces piden el modo de desarrollador o ser administrador; sin eso, Ferret hace un acceso directo.

## Arrastrar con el botón derecho

Al soltar, pregunta: **Copiar aquí**, **Mover aquí** o **Enlazar aquí**.

## Como administrador

Cuando algo se rechaza por falta de permiso, el mensaje tiene el botón **Como administrador**. El sistema te pide la
contraseña y solo se hace esa operación; Ferret nunca se ejecuta como administrador. Nunca escribe encima de lo que
hay, y no se puede deshacer desde Ferret.

## Deshacer

<kbd>Ctrl</kbd>+<kbd>Z</kbd> deshace lo último que se movió, copió, creó, envió a la
papelera, renombró o etiquetó, también después de cerrar Ferret. **Editar › Historial de
deshacer…** lo muestra. Deshacer nunca sobrescribe nada: si algo estorba, se detiene y lo
dice. Una copia que reemplazó u omitió archivos no se puede deshacer. Las copias deshechas
van a la papelera.

## Dos carpetas

<kbd>F3</kbd> divide la ventana. **Ver › Marcar diferencias** señala lo que está solo en un
lado, es más nuevo o es distinto; **Ver › Actualizar el otro lado…** muestra lo que falta o
está anticuado en el otro lado y lo copia, y puede mover a la papelera lo que solo está allí.

<kbd>Shift</kbd>+<kbd>F3</kbd> añade una tercera y una cuarta carpeta, y <kbd>Ctrl</kbd>+<kbd>F3</kbd> cierra la que está delante.
**Ver** las pone en columnas seguidas, en dos columnas o una encima de otra.

## Carpetas sincronizadas

**Ver › Carpetas sincronizadas…** mantiene iguales dos carpetas: un portátil y una memoria USB, o una carpeta y su copia
en otro disco. Cada pareja queda guardada.

1. Escribe las dos carpetas, o usa las que están en pantalla.
2. Elige **en los dos sentidos** o **solo hacia la derecha**, donde la izquierda no se toca nunca.
3. Pulsa **Comparar**. Verás cada cosa que se copiaría, y todavía no cambia nada.
4. Desmarca lo que no quieras y pulsa **Sincronizar**.

Ferret anota lo que tenían las dos carpetas, y así distingue un archivo nuevo de uno que se borró en el otro lado. Los
borrados solo pasan al otro lado si lo pides, y van a la papelera. Cuando un archivo cambió en los dos lados, Ferret no
toca ninguno hasta que digas cuál se queda. Si una carpeta aparece vacía de repente, como cuando su unidad no está
conectada, se para y lo dice.

Funciona cuando se lo pides, no en segundo plano, y con carpetas del equipo: discos, memorias USB y servidores que monta
el sistema.

## La ventana de Abrir y Guardar

En Linux, Ferret puede ser la ventana con la que otros programas abren y guardan archivos: **Ajustes › Comportamiento ›
Abrir y guardar archivos con Ferret**. **Devolver Abrir y Guardar** la deja como estaba.

Sirve para los programas que piden esa ventana al escritorio: los de Flatpak y Snap, los hechos con GTK 4, y Chrome, Edge
y los que se construyen como ellos. Firefox lo hace cuando `widget.use-xdg-desktop-portal.file-picker` vale `1` en
`about:config`. Los demás siguen con su propia ventana.

En esa ventana solo se ven los archivos que el programa acepta, <kbd>Esc</kbd> la cierra, y Ferret pregunta antes de
sustituir un archivo. Para scripts: `ferret-rs --take-file-window` y `ferret-rs --give-back-file-window`.

Windows no deja cambiar su ventana. Copia en Ferret la ruta de la carpeta con
<kbd>Ctrl</kbd>+<kbd>Mayús</kbd>+<kbd>C</kbd>, pégala donde va el nombre y pulsa <kbd>Intro</kbd>: la ventana va allí.

## El cajón

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd> reúne la selección en un cajón debajo de los archivos, desde tantas carpetas como
quieras; allí copias o mueves todo a la carpeta que está delante. También se abre al arrastrar
archivos. Si los mantienes sobre una carpeta, se abre, y puedes seguir bajando sin soltarlos.

## Archivos comprimidos

Ábrelos como una carpeta. Arrastra elementos fuera para extraer solo esos, o suelta archivos
encima para añadirlos. Si un archivo ya existe, la pregunta muestra los dos, con sus
imágenes.
