# Qué valoran los usuarios

Estudio hecho el 29 de diciembre de 2026 para decidir qué entra en Ferret `v0.43.0` – `v0.50.0` y en los plugins
oficiales `v0.14.0` – `v0.20.0`. El plan que sale de aquí está en el [roadmap](/project/roadmap) (en inglés).

## De dónde sale

- **Votos (👍) en los proyectos públicos** de Files, Arke, RustyFiles, COSMIC Files, GNOME Files, Nemo, Thunar, Yazi,
  Double Commander, Explorer++, Marta, QuickLook y PowerToys, leídos ese día.
- **Dos debates largos de Hacker News**: [File Pilot](https://news.ycombinator.com/item?id=43091466) y
  [un gestor nativo para Mac](https://news.ycombinator.com/item?id=48814952).
- **Datos propios de Ferret**: sus cuatro incidencias y las descargas de cada paquete y plugin.
- **El código de Ferret**, para saber qué falta de verdad.

Lo que no dice: quien vota suele ser usuario avanzado, y los votos se acumulan con los años, así que un proyecto
viejo tiene más. KDE no da los votos de Dolphin en sus datos públicos. No se ha entrevistado a nadie. Las descargas
de Ferret son pocas e incluyen nuestras propias pruebas: dan un orden, no un tamaño.

## Qué piden y qué tiene Ferret

| Lo que piden | Votos | Ferret 0.42 |
|---|---|---|
| Versión para Linux de un gestor moderno | Arke 79, RustyFiles 62 | **Lo tiene** |
| Versión para macOS | Arke 44 | Preliminar desde `v0.54.0`, completa en `v0.55.0` |
| Saltar a un archivo escribiendo | GNOME 136 | Lo tiene |
| Árbol de carpetas, y carpetas que se abren dentro de la lista | Files 93 + 14, COSMIC 26, Marta 14 | **Falta** |
| Buscar en todo al instante | Files 66 | Tiene índice; el sistema no lo mantiene al día |
| Vista de columnas | COSMIC 61, Files 38 | Lo tiene |
| Rápido y fiable | Files 48 | En parte: ver abajo |
| Ferret en las ventanas Abrir y Guardar de otros programas | Arke 46 + 15 + 7, Files 17, Nemo 11 | **Falta** |
| SFTP, FTP, WebDAV | Files 43 + 19 + 11, Yazi 56 | Lo tiene |
| Los iconos que Windows da a los archivos | Arke 40 + 6 | **Falta** |
| Conflictos, cola y pausa de copias | GNOME 17 + 16 + 11, COSMIC 19 | Pausa y velocidad sí; **sin cola**, y conflictos sin imagen |
| Elegir qué terminal se abre | GNOME 22 | **Falta** |
| Archivo nuevo desde una plantilla | GNOME 30 | **Falta** |
| Deslizar con dos dedos para volver | GNOME 26 | **Falta** |
| Estado de Git en los archivos | Arke 24 + 21 | Lo tiene (plugin) |
| Elegir qué lleva el menú del botón derecho | PowerToys 270, Files 19 + 8 | Solo entradas fijadas; **sin el menú de otros programas en Windows** |
| Enlaces: crearlos, verlos y seguirlos | COSMIC 17 + 12, Files 17 | **No se pueden crear** |
| Abrir o cambiar algo como administrador | COSMIC 13 + 12, GNOME 11, Marta 8 | **Falta** |
| Menú al arrastrar con el botón derecho | Files 18 | **Falta** |
| Renombrar muchos archivos | Arke 22, COSMIC 14, Marta 8 | Lo tiene |
| Etiquetas | Arke 19, Marta 10 | Lo tiene |
| Vista previa de Photoshop y diseño | PowerToys 77 + 21 | PSD sí; **`.ai`, `.eps`, `.dds`, `.tga` no** |
| Vista previa de Office | Plugin de QuickLook con 585 estrellas, el primero de todos | Lo tiene |

## Qué significa

1. **El hueco es ser igual en todos los sistemas.** Lo más votado en los dos rivales nuevos más seguidos es Linux, y
   lo tercero en Arke es macOS. Ferret ya está en Linux y Windows con el mismo aspecto y las mismas teclas.
2. **Velocidad y confianza van antes que funciones.** Es el motivo que se da para dejar el Explorador de Windows, y
   también para dejar Files. Los rivales publican tiempos comparados; Ferret, ninguno. Su copiador va archivo a
   archivo, y los rivales copian varios a la vez.
3. **Lo que falla hoy es lo básico.** De eso tratan las tres incidencias abiertas: una carpeta que sigue pareciendo
   vacía tras copiar en ella ([#54](https://github.com/jigonzalez930209/ferret/issues/54)), un borrado denegado en
   Google Drive ([#55](https://github.com/jigonzalez930209/ferret/issues/55)) y una papelera que falla sin decir por
   qué ([#56](https://github.com/jigonzalez930209/ferret/issues/56)). Van primero.
4. **Ferret es difícil de encontrar.** Solo está en GitHub: ni winget, ni Scoop, ni Flathub, ni AUR. No tiene
   paquetes ARM64, y Arke sí. Habla dos idiomas.
5. **Sustituir al gestor del sistema tiene que ser completo.** Quien se cambia vuelve a ver el viejo en Abrir y
   Guardar, en el botón derecho y en «mostrar en la carpeta».
6. **Los 40 plugins son la diferencia.** Ningún rival visto aquí enseña tanto sin otros programas. Los más
   descargados son Markdown, documentos, PDF, Office, código, SVG y Git: pulir esos vale más que añadir otros.

## Avisos que dan los rivales

- Los antivirus marcan RustyFiles. Uno de los archivos señalados es `rustyfiles_dialog.dll`, por su nombre el de las
  ventanas Abrir y Guardar (no se ha leído su código). **Ferret no inyectará nada en otros programas.**
- Una web falsa reparte malware con el nombre de RustyFiles. La página y el README tienen que decir dónde se publica
  Ferret.
- RustyFiles hace también una barra de aplicaciones y el tiempo, y parte de sus peticiones va de eso; una pide
  quitar la barra. **Ferret sigue siendo un gestor de archivos.**
- Las estrellas de un proyecto de pocas semanas dicen poco de cuánto se usa. Aquí no son una meta.

## macOS: lo que hay que decidir

| Asunto | Lo que se sabe |
|---|---|
| Firma | El programa de Apple cuesta 99 USD al año. Un particular [no puede pedir el gratuito](https://developer.apple.com/support/fee-waiver) |
| Sin firma | Cada usuario tiene que permitir el programa a mano. Homebrew [anunció](https://brew.sh/2025/11/12/homebrew-5.0.0) que su catálogo desactiva los programas sin firmar desde septiembre de 2026; un catálogo propio seguiría sirviendo |
| Máquinas | GitHub [retira sus Mac con Intel en otoño de 2027](https://github.com/actions/runner-images/issues/13008). El objetivo principal es Apple silicon |
| Permisos | macOS pregunta por cada carpeta protegida; un gestor necesita **Acceso total al disco**, que solo da el usuario |
| Sustituir al Finder | No se ha encontrado una vía oficial. Hay que probarlo antes de prometerlo |
| Aislamiento de los plugins | No existe aún para macOS: Linux y Windows tienen el suyo |

## Cómo lo sabremos

Sin telemetría: Ferret no envía nada.

- Incidencias sobre archivos que se pierden, se bloquean o no se ven: **ninguna abierta más de una versión**.
- Tiempos publicados, con el script que los mide, frente al Explorador, GNOME Files y Dolphin.
- Descargas por paquete, antes y después de estar en cada catálogo.
- Desde la `v0.44.0`, al menos tres personas que no la escribieron prueban cada versión.
