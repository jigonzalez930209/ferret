# La copiadora

Todo lo que se copia o mueve, al pegar o con **Copiar en…** (<kbd>F5</kbd>) y **Mover a…**
(<kbd>F6</kbd>), pasa por el motor de copia de Ferret en segundo plano. Puedes seguir
explorando, empezar más copias o cerrar su ventana mientras trabaja.

![La copiadora](/screenshots/copier.png)

## Qué se ve

- **El archivo actual y la velocidad**, una barra con el porcentaje y el **tiempo que
  falta**.
- **La velocidad media**, el tiempo transcurrido y cuántos archivos van del total.
- Una gráfica con la **velocidad** de los últimos dos minutos.
- La **lista de archivos** con el estado de cada uno: en espera, copiando, verificando,
  hecho, omitido o con error.
- El **registro** de problemas.

## Controles

- **Pausar / Continuar** actúan entre dos fragmentos: la pausa es inmediata incluso a mitad
  de un archivo grande.
- **Cancelar** se detiene tras el fragmento actual y borra el archivo a medio escribir.
- **Verificar** (BLAKE3 o SHA-256, en Ajustes › Motor de copia) vuelve a leer cada archivo
  copiado y compara las sumas de comprobación. Se puede activar o desactivar durante la
  copia.

- **Reintentar** copia solo lo que falló. Si en Windows otro programa tiene el archivo, se dice
  cuál es.

## Varias copias

En discos duros y USB, donde dos copias a la vez tardan más que una detrás de otra, la segunda
espera su turno. **Empezar ya** no espera y **Siguiente** la pone antes que las demás. En Ajustes ›
Motor de copia › **Una copia detrás de otra** se elige cuándo: en discos duros y USB, siempre o
nunca.

Los archivos pequeños se copian varios a la vez donde eso ayuda: ocho en un SSD, cuatro en una
unidad de red y uno en el resto. Se cambia en **Archivos pequeños a la vez**.

## Al terminar

Una copia en la que todo quedó hecho u omitido, sin errores ni avisos, cierra su ventana sola
a los pocos segundos, con una cuenta atrás. Si pones el puntero encima se queda abierta.
Elige cuánto espera, o **Nunca**, en Ajustes › Motor de copia › **Cerrar al terminar**. Si
hubo algún problema se queda abierta para que leas el registro.

## Segura por diseño

- Los datos se escriben en un archivo oculto `.nombre.ferret-part` que **solo recibe su
  nombre cuando está completo**: un corte o una cancelación nunca dejan un archivo a medias
  con el nombre real.
- **Mover dentro del mismo disco es cambiar el nombre**: inmediato, sea cual sea el tamaño.
- Una carpeta no se puede copiar dentro de sí misma.
- Se conservan las fechas y los permisos.
- **Un error no detiene el resto.** Un archivo que no se puede leer se anota y se marca, y lo
  demás se copia. El resumen dice cuántos se hicieron, se omitieron y fallaron.

## Conflictos

Si el destino ya existe, la copiadora sigue la regla de Ajustes › Motor de copia, o pregunta:

| Opción | Efecto |
|---|---|
| Sobrescribir | Reemplaza el archivo que hay |
| Sobrescribir si es más nuevo | Lo reemplaza solo si el origen es más reciente |
| Omitir | Conserva el que hay |
| Renombrar | Conserva los dos: la copia recibe un nombre libre como `foto (2).jpg` |

La misma respuesta se puede aplicar al resto de la copia.
