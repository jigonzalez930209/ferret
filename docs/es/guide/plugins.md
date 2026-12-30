# Complementos

Los complementos enseñan cosas nuevas a Ferret: ver más tipos de archivo, añadir acciones al
menú del botón derecho o mostrar el estado de un repositorio de Git.

## Instalar uno

1. Abre **Ajustes › Complementos** y elige **Tienda**.
2. Pulsa **Instalar** en el que quieras.
3. Actívalo con el ojo de su tarjeta, en **Instalados**. Un complemento no hace nada hasta
   entonces.

Su ayuda aparece aquí, en **Complementos**, en cuanto lo instalas, y se va cuando lo
desinstalas. El signo de interrogación de su tarjeta también la abre.

## Qué añaden

Además de vistas previas y acciones, un complemento puede añadir (Ferret 0.47):

- **Columnas** a la lista: elígelas con el botón derecho sobre los títulos.
- **Miniaturas** de sus archivos en la cuadrícula, y su **texto** para buscar con `content:`.
- Formatos para **Convertir a…**, en el menú de los archivos.
- **Sitios** en la barra lateral, que se abren como una carpeta.

## Catálogos de otros

Al final de la **Tienda**, **Catálogos de otros** añade uno con su dirección y su clave, que te da
quien lo publica. Sus complementos siempre dicen **No oficial** y de dónde son, y no pueden tomar el
nombre de otro. Nadie de Ferret los revisa: añade solo los que sean de confianza.

## Cuando varios sirven para lo mismo

La vista previa tiene un botón, **Se muestra con…**, para elegir cuál lo muestra. Ferret lo
recuerda para todos los archivos de ese tipo.

## Tus archivos están seguros

- En Linux con bubblewrap, los complementos funcionan **aislados**: pueden leer archivos, pero
  no cambiarlos, usar internet ni abrir otros programas.
- En Windows (Ferret 0.35) también funcionan **aislados**: no pueden cambiar archivos ni abrir otros
  programas. Allí el aislamiento no puede quitarles internet.
- El que necesita más **pregunta la primera vez**. Puedes cambiar tu respuesta en su ficha.
- **Ajustes › Complementos › Permisos** los tiene todos en una tabla: qué puede hacer cada uno y su
  memoria. Elige varios para quitarles todos los permisos a la vez.
- Sin ese aislamiento, un complemento tiene tus permisos, como cualquier programa. Instala
  solo los que sean de confianza.
- Si un complemento se cuelga, se detiene, y Ferret nunca lo espera.

## Crear uno

Un complemento es una carpeta con un `plugin.toml` y un programa en cualquier lenguaje. Mira
[cómo escribir uno](/plugins/writing) (en inglés).
