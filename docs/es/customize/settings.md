# Ajustes

Abre los Ajustes con <kbd>Ctrl</kbd>+<kbd>,</kbd>, su botón en la ventana o **Editar ›
Ajustes…**. Los cambios se aplican y se guardan al momento.

![Ajustes](/screenshots/settings.png)

| Página | Qué controla |
|---|---|
| **Temas y modo** | El tema, seguir el modo claro u oscuro del sistema, reducir movimiento, temas propios, color de acento, densidad, **tamaño del texto** y **escala de la interfaz** |
| **Comportamiento** | Abrir con un clic, carpetas primero, qué hace escribir, historial y consejos |
| **Complementos** | Los instalados, activar o desactivar cada uno, errores al cargarlos |
| **Atajos** | Todos los atajos de teclado |
| **Motor de copia** | La verificación y su algoritmo, la regla de conflictos, el tamaño del búfer, cuándo se cierra la ventana al terminar |
| **General** | Idioma, vista predeterminada, archivos ocultos, vista previa, y **Olvidar** las vistas recordadas de cada carpeta |

Al principio se ven las opciones más usadas; **Todas las opciones** muestra el resto. El
cuadro de búsqueda encuentra una opción en cualquier página y te lleva a ella.

## Idioma

Ferret habla inglés y español, y tiene borradores en portugués, francés, alemán, italiano y
chino simplificado que [cualquiera puede corregir](../../develop/translating.md). Sigue el idioma del sistema; en **Ajustes › General** se elige
otro.

## Llevarte tus ajustes

**Ajustes › General › Exportar ajustes…** guarda temas, atajos, distribución y opciones en un
archivo. Las carpetas, etiquetas, servidores y permisos de los complementos no se incluyen, y
al importar se conservan los que tengas. **Restablecer todos los ajustes…** vuelve a los de
fábrica del mismo modo.

Si `settings.toml` tiene un error, Ferret dice en qué línea, usa los valores de fábrica y
conserva tu archivo como `settings.toml.broken`.

## Ferret en una memoria USB

Crea una carpeta llamada `ferret-portable-data` junto al programa (o junto a la AppImage) y Ferret
lo guardará todo en ella: ajustes, temas, complementos y sus datos, y lo que recuerda de las
carpetas. Nada de eso queda en el ordenador, salvo las contraseñas que le pidas recordar, que las
guarda el sistema. **Ajustes › General** dice cuándo Ferret es portátil. Quita la carpeta y
volverá a usar los ajustes del ordenador.

## Barras y distribuciones

Haz clic derecho en la barra de herramientas, la barra lateral, la cabecera de la lista o la
barra de estado para elegir qué muestran. **Ajustes › General › Barra de herramientas**
cambia el orden arrastrando. Los títulos de la barra lateral pliegan su sección, y su menú la
mueve. Haz clic derecho en una carpeta de ahí para **Icono y color…**. **Ver › Guardar
distribución…** conserva los paneles abiertos y sus anchos.

**Ver › Guardar estas pestañas…** guarda las carpetas abiertas con un nombre. Escríbelo en la
paleta de comandos (<kbd>Ctrl</kbd>+<kbd>K</kbd>) para cambiar a ellas; **Atrás** vuelve a las de
antes.

## Tamaño del texto y escala

Están en **Temas y modo › Tamaño**, en porcentajes, 100 % de fábrica.

- **Tamaño del texto** (de 75 % a 150 %) agranda solo las letras: nombres, menús, vista
  previa, diálogos. Las filas crecen con el texto para que no se corte nada.
- **Escala de la interfaz** (de 75 % a 200 %) lo agranda todo, como el zoom de un navegador
  web. <kbd>Ctrl</kbd>+<kbd>+</kbd> y <kbd>Ctrl</kbd>+<kbd>-</kbd> la cambian,
  <kbd>Ctrl</kbd>+<kbd>0</kbd> vuelve al 100 %, y **Ver › Acercar / Alejar / Tamaño real**
  hacen lo mismo.

## El archivo de ajustes

Los ajustes están en `settings.toml`, en la [carpeta de configuración](/customize/files).
Ferret lo escribe en un archivo temporal y después le da su nombre, así que nunca queda a
medias. Puedes editarlo a mano con Ferret cerrado. Lo que falte o no se conozca toma su valor
de fábrica. La [página en inglés](/customize/settings#the-settings-file) enumera las claves,
que no se traducen.

## Nombres de los temas incluidos

`github-light`, `github-dark`, `github-dark-dimmed`, `dracula`, `dracula-soft`,
`alucard`, `one-dark-pro`, `one-dark-pro-darker`, `one-dark-pro-light`.
