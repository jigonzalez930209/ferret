# Navegación, pestañas e historial

## Moverse

| Acción | Cómo |
|---|---|
| Abrir una carpeta | Doble clic, o <kbd>Intro</kbd> sobre la selección |
| Carpeta superior | <kbd>Alt</kbd>+<kbd>↑</kbd>, <kbd>Retroceso</kbd> o el botón ↑ |
| Atrás / adelante | <kbd>Alt</kbd>+<kbd>←</kbd> / <kbd>Alt</kbd>+<kbd>→</kbd>, las flechas de la barra o los **botones laterales del ratón** |
| Carpeta personal | <kbd>Alt</kbd>+<kbd>Inicio</kbd> |
| Escribir una ruta | <kbd>Ctrl</kbd>+<kbd>L</kbd> y después <kbd>Intro</kbd>. `~` es tu carpeta personal. <kbd>Esc</kbd> cancela. |
| Saltar a una superior | Haz clic en una parte de la ruta |

Cada pestaña tiene su propio historial. Ir a una carpeta después de volver atrás borra el
historial hacia adelante, como en un navegador web.

## Ir a cualquier sitio

<kbd>Ctrl</kbd>+<kbd>G</kbd> pide parte de un nombre. Primero salen las carpetas que más visitas, luego tus lugares y
destacados, y después todo lo que hay en las carpetas con [búsqueda instantánea](search.md#busqueda-instantanea). Los
acentos dan igual, y las pequeñas erratas también cuando nada tiene el nombre exacto. <kbd>Intro</kbd> va allí y
<kbd>Ctrl</kbd>+<kbd>Intro</kbd> lo abre en una pestaña nueva.

Lo que visitas se queda en este equipo. En **Ajustes › Comportamiento** se puede desactivar y borrar.

## Pestañas

- <kbd>Ctrl</kbd>+<kbd>T</kbd> abre una pestaña en la carpeta actual.
- Haz clic con el botón central en una carpeta, o elige **Abrir en una pestaña nueva** en su
  menú.
- <kbd>Alt</kbd>+<kbd>1</kbd> … <kbd>Alt</kbd>+<kbd>9</kbd> van a una pestaña por su
  posición; <kbd>Ctrl</kbd>+<kbd>W</kbd> cierra la actual.
- Arrastra una pestaña por la barra para moverla, a la **otra mitad** de una ventana
  dividida (<kbd>F3</kbd>) o **fuera de la ventana**: si hay otra ventana de Ferret bajo el
  puntero la recibe, y si no se abre en una nueva.

**Ajustes › Comportamiento › Una pestaña nueva abre** elige la carpeta actual, la personal o Mi PC.
Mi PC también tiene tus carpetas favoritas, los últimos archivos y las pestañas guardadas.

**Abrir las carpetas con Ferret** (en la paleta de comandos o en Ajustes › Comportamiento) hace de
Ferret el gestor de archivos del escritorio, en Linux y en Windows. **Devolver las carpetas al
sistema** lo deshace.

En Windows, las carpetas, las unidades y <kbd>Win</kbd>+<kbd>E</kbd> abren Ferret, solo para tu
usuario. Al desinstalar Ferret se devuelven; con el `.zip`, devuélvelas antes de borrarlo.
Desde un script: `ferret-rs --take-folders` y `ferret-rs --give-back-folders`.

## Servidores y unidades de red

**Mi equipo › Ubicaciones de red** conecta con servidores y los abre como carpetas:

| | SMB (Windows, NAS) | WebDAV (Nextcloud…) | SFTP | FTP |
|---|---|---|---|---|
| Linux, con GVFS o KDE | Sí | Sí | Sí | Sí |
| Windows, macOS | Sí | Sí | Sí | Sí |

El propio Windows limita los archivos de un servidor WebDAV a 50 MB, salvo que se cambie su
configuración.

En Windows y macOS, y en un Linux sin ninguno de los dos, Ferret abre él mismo los servidores SFTP, FTP y
FTPS:

- La primera vez muestra la **huella** de un servidor SFTP para que la aceptes. Se guarda en el
  archivo `known_hosts` de SSH y, si más adelante el servidor es otro, Ferret no se conecta.
- SFTP usa tu contraseña, las claves de tu carpeta `.ssh` o el agente de SSH. La contraseña
  también abre una clave que tenga frase.
- Puedes ver las carpetas, previsualizar, copiar en los dos sentidos, crear carpetas, renombrar y
  eliminar. No se reemplaza nada: un nombre ocupado recibe un número. En un servidor no hay
  papelera.
- Al abrir un archivo se abre **una copia**: lo que cambies en ella no va al servidor.
- FTPS necesita un certificado firmado por una autoridad pública. FTP no protege nada: úsalo solo
  en una red de confianza.

En KDE es el sistema quien abre los servidores y los móviles (necesita `kio-fuse`). Él mismo pide
las contraseñas, y cierra lo que no se usa, así que no hay **Desconectar**.

Con GVFS, **Recordar la contraseña en el llavero del sistema** la guarda ahí, nunca en los
ajustes de Ferret. Si se pierde la conexión, la carpeta ofrece **Conectar otra vez** y
vuelve a donde estabas. Las carpetas que ya has visto muestran su último contenido mientras
el servidor responde.

Los equipos con Windows, y los NAS que se anuncian como ellos, aparecen ahí cuando están en la
misma red; en Linux, también los servidores que usan mDNS. Se puede desactivar en **Ajustes**.

En Windows, las unidades asignadas aparecen entre los dispositivos, y `\\equipo` en la barra
de ruta muestra sus carpetas compartidas.

Los servidores guardados se quedan en la barra lateral, en **Servidores**, conectados o no. Un clic conecta y abre la
carpeta. Un punto verde indica que está conectado; si un servidor no responde, Ferret lo dice y ofrece **Reintentar**.
Con el botón derecho se edita, se desconecta o se quita. En **Ajustes › General** se oculta la sección.

## Memorias USB y tarjetas

Haz clic derecho en una, en la barra lateral o en **Mi equipo**:

- **Expulsar** permite sacarla sin riesgo. Si un programa la está usando, Ferret dice cuál. En
  Windows mira los archivos de la unidad durante unos segundos: en una muy llena puede no dar con él.
- **Cambiar el nombre de la unidad…** le da otro nombre.
- **Formatear…** borra todo lo que hay en ella, y **no se puede deshacer**. Para seguir hay que
  escribir el nombre de la unidad. **exFAT** es lo habitual; **FAT32** es para aparatos antiguos. En
  Windows, su propia ventana pregunta cómo.

Ferret se niega con los discos del equipo, con la unidad desde la que funciona, con las que tienen
varias partes, y con una que no sea la misma que al abrir el diálogo. En Windows tampoco ofrece los
discos externos: solo memorias y tarjetas.

## Teléfonos

En Linux, los teléfonos vinculados con **KDE Connect** aparecen en Dispositivos mientras está en
marcha. Un clic abre sus archivos, y **Enviar a…** en el menú de un archivo se lo envía.

## La barra lateral

- **Inicio, Recientes, Destacados, Papelera.** *Recientes* muestra los archivos usados hace
  poco (en Linux, los de la lista del escritorio). *Destacados* muestra lo que marcaste con
  **Añadir a Destacados** en su menú.
- **Tus carpetas**: Documentos, Descargas, Música, Imágenes, Vídeos y Escritorio, si
  existen.
- **Dispositivos**: cada disco montado, con una barra de uso y su espacio libre (unidades en
  Windows, volúmenes en macOS, sistemas de archivos montados en Linux).

Haz clic derecho en una entrada para abrirla en una pestaña nueva o quitarla de Destacados.

Pulsa con el botón derecho en una parte vacía de la barra lateral para tener más:

- **Árbol de carpetas**: unas dentro de otras. Se abre donde estás y acepta archivos soltados encima. Con el teclado,
  <kbd>→</kbd> abre una carpeta y <kbd>←</kbd> la cierra.
- **Pestañas en la barra lateral**: una encima de otra, útil cuando hay muchas. Si ocultas la barra, vuelven encima de
  los archivos.

## Actualizar

Ferret vuelve a leer una carpeta después de sus propias operaciones (copiar, mover,
renombrar, eliminar). Pulsa <kbd>Ctrl</kbd>+<kbd>R</kbd> para ver los cambios de otros
programas.
