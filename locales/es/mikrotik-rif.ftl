# MikroTik RIF Viewer — Español
# Los identificadores que falten aquí se toman del fichero inglés.

app-title = MikroTik RIF Viewer

## Pantalla de bienvenida
welcome-blurb = Abre una captura de soporte de RouterOS y lee todos los módulos que contiene. Todo se procesa en tu equipo: no se sube nada.
welcome-start = Empezar

## Inicio
drop-title = Arrastra aquí tu supout.rif
drop-title-hover = Suelta el archivo para abrirlo
drop-hint = o haz clic para elegir un archivo · todo se procesa en tu equipo

## Animación de apertura
phase-reading = Leyendo archivo…
phase-indexing = Indexando módulos…
phase-preparing = Preparando vista…
detail-indexing = Leyendo la estructura de la captura
detail-read-of = { $done } de { $total }
detail-read = { $size } leídos
detail-modules-found = { $count ->
    [one] { $count } módulo detectado
   *[other] { $count } módulos detectados
}

## Estado y pie
status-ready = Listo
status-decoding = Decodificando módulo…
status-decoding-inline = Decodificando…
status-saved = Guardado en { $path }
status-indexed = { $count ->
    [one] { $count } módulo indexado
   *[other] { $count } módulos indexados
}
status-copied = { $count ->
    [one] { $count } byte copiado al portapapeles
   *[other] { $count } bytes copiados al portapapeles
}
footer-build = v{ $version } · { $os } · { $arch }

## Etiquetas del workspace
label-modules = Módulos
label-line-numbers = Números de línea
label-no-capture = sin captura
label-compressed = { $size } comprimidos
label-counter = { $position } / { $total }
label-copy-suffix = · copia { $count }
label-find-counter = { $position } / { $total }
label-find-searching = Buscando…
empty-selection = Elige un módulo en la lista para ver su contenido
empty-filter = Ningún módulo coincide con tu búsqueda
empty-no-readable = No hay módulos legibles en esta captura

## Pistas de entrada
hint-filter = Filtrar módulos
hint-find = Texto en este módulo
hint-find-keys = Enter siguiente · Mayús+Enter anterior · Esc cerrar

## Botones
button-open = Abrir…
button-copy = Copiar
button-save-as = Guardar como…
button-previous = Anterior
button-next = Siguiente
button-clear = Limpiar
button-toggle-rail = Mostrar u ocultar la lista de módulos
button-find = Buscar en este módulo

## Errores y estado del módulo
module-unreadable = Este módulo no se pudo indexar.
module-empty = Este módulo está vacío.
label-internal = interno
error-open = No se pudo abrir { $path }: { $reason }
error-open-unreadable = No se pudo leer el archivo: { $detail }
error-open-dir = Es un directorio, no un archivo
error-open-not-file = No es un archivo regular
error-open-large = Archivo demasiado grande (>512 MiB)
error-module = No se pudo leer el módulo { $index }: { $reason }
error-save = No se pudo guardar: { $reason }

## Diálogos nativos
dialog-open-title = Abrir una captura de RouterOS
dialog-filter-name = Captura de RouterOS

## Actualizaciones
update-available = La versión { $version } está disponible
update-check = Buscar actualizaciones
update-now = Actualizar ahora
update-later = Más tarde
update-skip = Omitir esta versión
update-auto = Buscar actualizaciones automáticamente
update-privacy = Una comprobación por inicio: se envían el nombre y la versión de la app a api.github.com. Sin datos de la captura ni identificadores.

## Ajustes
button-settings = Ajustes
button-settings-update = Ajustes — la versión { $version } está disponible
button-open-capture = Abrir otra captura…
settings-title = Ajustes
settings-close = Cerrar
settings-tab-general = General
settings-tab-updates = Actualizaciones
settings-tab-about = Acerca de
settings-theme = Tema
theme-system = Sistema
theme-light = Claro
theme-dark = Oscuro
settings-language = Idioma
settings-language-system = Idioma del sistema
update-checking = Buscando actualizaciones…
update-up-to-date = Estás al día
update-current-version = Versión { $version }
update-current-build = compilación { $hash }
update-build-tooltip = Commit { $commit } · SHA-256 { $hash }
update-downloading = Descargando actualización…
update-verified = Verificado con SHA-256
update-ready = Listo para instalar
update-install = Descargar e instalar
update-download-dmg = Descargar el .dmg
update-macos-hint = Arrastra la app a Aplicaciones para terminar.
update-retry = Reintentar
update-open-page = Abrir la página de la versión
update-never-checked = Aún no se ha comprobado
update-last-checked = Comprobado por última vez { $when }
update-changelog = Novedades
update-changelog-hint = Notas de las versiones publicadas
time-just-now = ahora mismo
time-minutes-ago = hace { $count } min
time-hours-ago = hace { $count } h
time-days-ago = hace { $count } d
about-version = Versión { $version }
about-copyright = Copyright © 2026 balakar94
about-license = Publicado bajo la licencia MIT.
about-license-link = Ver licencia
about-repository = Código fuente en GitHub
about-credits-heading = Créditos
about-credits-body = Creado con egui/eframe y otros crates de Rust de código abierto. Tipografías incluidas: Inter, JetBrains Mono y Noto Sans SC, cada una bajo la SIL Open Font License 1.1; los textos completos de las licencias y los avisos de terceros se instalan con la aplicación.
about-trademark = MikroTik RIF Viewer es un proyecto independiente, no está afiliado ni cuenta con el respaldo o patrocinio de MikroTik. "MikroTik" y "RouterOS" son marcas registradas de sus respectivos propietarios y se usan solo para describir la interoperabilidad.

## Anomalías estructurales
notes-warning = { $count ->
    [one] { $count } anomalía estructural detectada
   *[other] { $count } anomalías estructurales detectadas
}
notes-details-show = Mostrar detalles
notes-details-hide = Ocultar detalles
notes-dismiss = Descartar esta advertencia
note-kind-nested-open = Sección reabierta antes de cerrarse
note-kind-stray-close = Marcador de cierre fuera de cualquier módulo
note-kind-trailing-text = Texto después del último módulo
notes-entry = { $kind } · desplazamiento { $offset }
notes-more = … y { $count } más

## Búsqueda en todos los módulos
button-search-all = Buscar en todos los módulos
hint-search-all = Texto en todos los módulos
button-search-all-run = Buscar
button-cancel = Cancelar
search-all-progress = { $position } / { $total } analizados
search-all-hits = { $count ->
    [one] { $count } módulo coincide
   *[other] { $count } módulos coinciden
}
search-all-no-hits = Ningún módulo contiene ese texto
label-search-hit = coincidencia
