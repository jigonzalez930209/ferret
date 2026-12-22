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

## Cuando varios sirven para lo mismo

La vista previa tiene un botón, **Se muestra con…**, para elegir cuál lo muestra. Ferret lo
recuerda para todos los archivos de ese tipo.

## Tus archivos están seguros

- En Linux con bubblewrap, los complementos funcionan **aislados**: pueden leer archivos, pero
  no cambiarlos ni usar internet.
- El que necesita más **lo pide la primera vez**. Puedes cambiar la respuesta en su tarjeta.
- Sin ese aislamiento, un complemento tiene tus permisos, como cualquier programa. Instala
  solo los que sean de confianza.
- Si un complemento se cuelga, se detiene, y Ferret nunca lo espera.

## Crear uno

Un complemento es una carpeta con un `plugin.toml` y un programa en cualquier lenguaje. Mira
[cómo escribir uno](/plugins/writing) (en inglés).
