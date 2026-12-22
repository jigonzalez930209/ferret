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

## Pestañas

- <kbd>Ctrl</kbd>+<kbd>T</kbd> abre una pestaña en la carpeta actual.
- Haz clic con el botón central en una carpeta, o elige **Abrir en una pestaña nueva** en su
  menú.
- <kbd>Alt</kbd>+<kbd>1</kbd> … <kbd>Alt</kbd>+<kbd>9</kbd> van a una pestaña por su
  posición; <kbd>Ctrl</kbd>+<kbd>W</kbd> cierra la actual.
- Arrastra una pestaña por la barra para moverla, a la **otra mitad** de una ventana
  dividida (<kbd>F3</kbd>) o **fuera de la ventana**: si hay otra ventana de Ferret bajo el
  puntero la recibe, y si no se abre en una nueva.

## Servidores y unidades de red

**Mi equipo › Ubicaciones de red** conecta con servidores y los abre como carpetas:

| | SMB (Windows, NAS) | WebDAV (Nextcloud…) | SFTP | FTP |
|---|---|---|---|---|
| Linux, con GVFS | Sí | Sí | Sí | Sí |
| Windows | Sí | Sí | Con SSHFS-Win | No |
| macOS | Sí | Sí | No | No |

SFTP en Windows necesita los programas libres [WinFsp](https://winfsp.dev) y
[SSHFS-Win](https://github.com/winfsp/sshfs-win) (`winget install SSHFS-Win.SSHFS-Win`).
SSHFS-Win no comprueba quién es el servidor: úsalo en redes de confianza.

El propio Windows limita los archivos de un servidor WebDAV a 50 MB, salvo que se cambie su
configuración.

En Linux, **Recordar la contraseña en el llavero del sistema** la guarda ahí, nunca en los
ajustes de Ferret. Si se pierde la conexión, la carpeta ofrece **Conectar otra vez** y
vuelve a donde estabas. Las carpetas que ya has visto muestran su último contenido mientras
el servidor responde.

En Windows, las unidades asignadas aparecen entre los dispositivos, y `\\equipo` en la barra
de ruta muestra sus carpetas compartidas.

## La barra lateral

- **Inicio, Recientes, Destacados, Papelera.** *Recientes* muestra los archivos usados hace
  poco (en Linux, los de la lista del escritorio). *Destacados* muestra lo que marcaste con
  **Añadir a Destacados** en su menú.
- **Tus carpetas**: Documentos, Descargas, Música, Imágenes, Vídeos y Escritorio, si
  existen.
- **Dispositivos**: cada disco montado, con una barra de uso y su espacio libre (unidades en
  Windows, volúmenes en macOS, sistemas de archivos montados en Linux).

Haz clic derecho en una entrada para abrirla en una pestaña nueva o quitarla de Destacados.

## Actualizar

Ferret vuelve a leer una carpeta después de sus propias operaciones (copiar, mover,
renombrar, eliminar). Pulsa <kbd>Ctrl</kbd>+<kbd>R</kbd> para ver los cambios de otros
programas.
