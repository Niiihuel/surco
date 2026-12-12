# desktop: the window's views (view.rs, view/equalizer.rs).

## Updates
desktop-update-toast = Surco { $version } está disponible
desktop-update-toast-detail = Mirá qué trae y actualizá cuando quieras.
desktop-update-see = Ver novedades
desktop-update-current = Surco { $version } · tenés la { $current }
desktop-update-available = Actualización disponible
desktop-update = Actualizar
desktop-download = Descargar
desktop-update-installing = Instalando Surco { $version }
desktop-update-moment = Un momento…
desktop-update-downloading = Descargando Surco { $version }
desktop-update-keep-listening = Podés seguir escuchando mientras tanto.
desktop-update-ready = Surco { $version } está lista
desktop-update-restart-detail = Reiniciá para empezar a usarla.
desktop-restart-now = Reiniciar ahora
desktop-update-failed = No se pudo actualizar
desktop-update-mandatory-install = Esta versión de Surco ya no se puede usar. Instalá la { $version } para seguir.
desktop-update-mandatory-download = Esta versión de Surco ya no se puede usar. Descargá la { $version } para seguir.
desktop-update-now = Actualizar ahora
desktop-update-downloading-version = Descargando la versión { $version }…
desktop-downloading = Descargando…
desktop-update-installed = La versión { $version } ya está instalada.
desktop-update-failed-why = No se pudo actualizar: { $why }
desktop-update-mandatory = Actualización obligatoria
desktop-see-release = Ver la versión

## Playlists
desktop-playlist-starts-with = Empieza con «{ $title }».
desktop-create = Crear
desktop-new-playlist = Nueva playlist
desktop-new-playlist-detail = Juntá canciones bajo un nombre.
desktop-playlist-kind = Tipo
desktop-playlist-normal = Normal
desktop-playlist-collaborative = Colaborativa
desktop-playlist-collaborative-detail = Otras personas van a poder agregar canciones con un enlace. Por ahora queda marcada en este equipo: invitar llega con las cuentas.
desktop-playlist-normal-detail = Solo vos agregás y quitás canciones.
desktop-collaborative-playlist = Playlist colaborativa
desktop-playlist-eyebrow = PLAYLIST
desktop-collaborative-playlist-eyebrow = PLAYLIST COLABORATIVA
desktop-songs-copied = Canciones copiadas: pegalas en la otra app
desktop-copy-songs = Copiar canciones para otra app
desktop-missed-count = { $count ->
    [one] 1 canción no se encontró
   *[other] { $count } canciones no se encontraron
}
desktop-playlist-empty = Todavía no tiene canciones
desktop-playlist-empty-detail = Buscá una canción y elegí «Agregar a» en su menú.
desktop-playlist-gone = Esta playlist ya no existe
desktop-playlist-gone-detail = Fue eliminada de tu biblioteca.

## Importing
desktop-import-link-placeholder = Enlace de playlist o álbum público
desktop-import-link = Enlace
desktop-paste-link = Pegar enlace
desktop-paste-playlist-link = Pegar enlace de playlist
desktop-import-music = Importar música
desktop-import-unknown = No reconocimos ese enlace.
desktop-import-unknown-detail = Ese enlace no es de una playlist de Spotify, Apple Music, YouTube Music ni Deezer.
desktop-import-hint = Desde Spotify, Apple Music, YouTube Music, Deezer, Last.fm o un archivo CSV.
desktop-import-export-hint = Para llevar una playlist tuya a otra app, abrila y elegí «Copiar canciones».
desktop-import-list-link = Enlace de la lista
desktop-import-title = Importar de otras apps
desktop-import-detail = Queda como una playlist tuya, con las canciones que el catálogo tenga.
desktop-import-choose-title = Importar tu música
desktop-import-choose-subtitle = Elegí desde dónde traerla.
desktop-import-search-placeholder = Buscar una plataforma
desktop-import-no-platforms = No encontramos esa plataforma.
desktop-import-from-file = Desde un archivo
desktop-import-continue = Continuar
desktop-import-reading-source = Leyendo…
desktop-import-placeholder-spotify = https://open.spotify.com/playlist/...
desktop-import-placeholder-apple = https://music.apple.com/.../playlist/...
desktop-import-placeholder-youtube = https://music.youtube.com/playlist?list=...
desktop-import-placeholder-deezer = https://www.deezer.com/playlist/...
desktop-import-help-spotify = En Spotify, abrí una playlist o álbum público y elegí ⋯ › Compartir › Copiar enlace.
desktop-import-help-apple = En Apple Music, abrí una playlist o álbum público y elegí ⋯ › Compartir › Copiar enlace.
desktop-import-help-youtube = En YouTube Music, abrí una playlist o álbum público y elegí Compartir › Copiar vínculo.
desktop-import-help-deezer = En Deezer, abrí una playlist o álbum público y elegí Compartir › Copiar enlace.
desktop-import-lastfm-placeholder = Nombre de usuario de Last.fm
desktop-import-lastfm-help = Trae las canciones que marcaste con Me gusta de cualquier perfil público de Last.fm.
desktop-import-lastfm-key-placeholder = Clave de API de Last.fm
desktop-import-lastfm-key-help = Usá una clave gratuita de last.fm/api (o conectá Last.fm en Ajustes para no volver a escribirla).
desktop-import-file-button = Elegir archivo CSV
desktop-import-file-help-exportify = Desde Spotify: exportá tus playlists en CSV con Exportify (exportify.app).
desktop-import-file-help-tmm = Desde otras apps: usá «Exportar a archivo» de TuneMyMusic o cualquier CSV con columnas de título y artista.
desktop-import-review-title = Qué querés traer
desktop-import-review-subtitle = Revisá lo que leímos antes de buscar las canciones en el catálogo.
desktop-import-review-multi-subtitle = Elegí qué playlists querés importar a tu biblioteca.
desktop-import-start = { $count ->
    [one] Importar 1 canción
   *[other] Importar { $count } canciones
}
desktop-import-done-title = Importación completa
desktop-import-done-summary = { $playlists ->
    [one] Se importaron { $songs } en 1 playlist.
   *[other] Se importaron { $songs } en { $playlists } playlists.
}
desktop-import-open-playlist = Ver playlist
desktop-import-copied = Copiada
desktop-import-missed-count = { $count ->
    [one] 1 canción no se encontró
   *[other] { $count } canciones no se encontraron
}
desktop-import-imported-label = { $count ->
    [one] canción importada
   *[other] canciones importadas
}
desktop-import-missed-label = no encontradas
desktop-import-missed-hint = No estaban en el catálogo. Buscalas a mano o copiá la lista para no perderlas.
desktop-import-missed-more = y { $count } más
desktop-import-report-title = Tu importación terminó
desktop-import-report-detail = { $songs ->
    [one] 1 canción importada
   *[other] { $songs } canciones importadas
}{ $missed ->
    [0] {""}
    [one] {" · "}1 no encontrada
   *[other] {" · "}{ $missed } no encontradas
}
desktop-import-report-open = Ver detalle
desktop-copy-list = Copiar la lista
desktop-missed-title-short = No se encontraron
desktop-missed-title = Canciones que no se encontraron
desktop-missed-detail = No están en el catálogo con ese nombre. Podés buscarlas a mano y agregarlas.
desktop-import-picture = Música de otras apps que llega a Surco
desktop-import-dismiss = No mostrar más
desktop-import-card-title = Importá tu música desde otras apps
desktop-import-card-detail = Traé tus playlists, canciones y artistas.
desktop-import-running = Importando tu playlist
desktop-import-searching = Buscando { $done } de { $of } canciones…
desktop-import-reading = Leyendo la playlist…
desktop-import-wait = Podés ocultar esto y seguir escuchando: la playlist aparece en tu biblioteca cuando termina.
desktop-import-hide = Ocultar
desktop-import-failed = No se pudo importar la playlist

## Confirmations
desktop-this-playlist = esta playlist
desktop-delete-playlist-title = ¿Eliminar «{ $name }»?
desktop-delete-playlist-detail = La playlist se borra de tu biblioteca. Las canciones no se tocan.
desktop-clear-downloads-title = ¿Eliminar las descargas?
desktop-clear-downloads-detail = Ya no vas a tener acceso a lo que descargaste en este equipo.
desktop-clear-queue-title = ¿Borrar la cola?
desktop-clear-queue-detail = Se quitan las canciones que agregaste a la cola. Lo que venía sonando sigue.
desktop-clear-recent-title = ¿Borrar el historial de reproducciones?
desktop-clear-recent-detail = Los accesos rápidos de Inicio quedan vacíos.
desktop-confirm = Confirmar acción

## News
desktop-news = Novedades
desktop-news-detail = Los últimos lanzamientos de los artistas que seguís.
desktop-news-new = Nuevo
desktop-news-earlier = Anterior
desktop-news-empty = Todavía no hay novedades
desktop-news-empty-detail = Seguí a tus artistas favoritos y acá te avisamos cuando saquen algo.

## Sharing
desktop-copy-link = Copiar enlace
desktop-copy-artist-link = Copiar enlace del artista
desktop-artist-radio = Ir a la radio del artista
desktop-share-detail = El enlace la abre en YouTube Music; pegado en el buscador de Surco, se abre acá.
desktop-share = Compartir

## Top bar
desktop-browse = Explorar
desktop-show-library = Mostrar tu biblioteca
desktop-hide-library = Ocultar tu biblioteca
desktop-show-now-playing = Mostrar lo que suena
desktop-home = Inicio

## Library
desktop-saved-for-you = Guardado para vos
desktop-playlists = Playlists
desktop-search-library = Buscar en tu biblioteca
desktop-search-in = Buscar en { $place }
desktop-close-search = Cerrar la búsqueda
desktop-sort-by = Clasificar por
desktop-sort-added = Agregados recientemente
desktop-sort-alphabetical = Alfabético
desktop-view-as = Ver como
desktop-view-compact = Lista compacta
desktop-view-list = Lista predeterminada
desktop-view-compact-grid = Cuadrícula compacta
desktop-view-grid = Cuadrícula predeterminada
desktop-pinned = Fijado
desktop-options-of = Opciones de { $name }
desktop-pin = Fijar arriba
desktop-unpin = Desfijar
desktop-library-not-found = No encontramos «{ $query }». Probá escribirlo de otra forma.
desktop-library-no-artists = Seguí a un artista desde su página y aparece acá.
desktop-library-no-albums = Guardá un álbum desde su página y aparece acá.

## Home and browsing
desktop-home-empty = Buscá algo para escuchar
desktop-home-empty-detail = Escribí una canción o un artista arriba y apretá Enter.
desktop-listen-again = Volver a escuchar
desktop-made-for-you = Hecho para vos
desktop-artists-to-discover = Artistas para descubrir
desktop-favorite-artists = Tus artistas favoritos
desktop-albums-for-you = Discos para vos
desktop-because-you-played = Porque escuchaste «{ $title }»
desktop-your-albums = Tus álbumes
desktop-your-artists = Tus artistas
desktop-now-playing-view = Vista Reproduciendo
desktop-connect-device = Conectar a un dispositivo
desktop-sleep = Temporizador para dormir
desktop-sleep-minutes = { $minutes } minutos
desktop-sleep-end = Al terminar la canción
desktop-sleep-off = Desactivar el temporizador
desktop-sleep-left = Se detiene en { $minutes } min
desktop-sleep-at-end = Se detiene al terminar la canción
desktop-recommended-today = Recomendado para hoy
desktop-inspired-recent = Inspirado en lo que escuchaste hace poco
desktop-for-fans-of = Para fans de
desktop-more-of = Más de
desktop-news-from-followed = Novedades de tus artistas
desktop-explore-genres = Explorá géneros
desktop-forward = Adelante
desktop-your-mixes = Tus mixes
desktop-mix = Mix
desktop-mix-of = Mix de { $artist }
desktop-mix-with = { $artists } y más
desktop-mix-repeat = En repetición
desktop-mix-repeat-detail = Lo que más sonó estos días
desktop-moment = Tu momento
desktop-moment-title = Tu { $day } { $part }
desktop-moment-morning = por la mañana
desktop-moment-afternoon = por la tarde
desktop-moment-evening = por la noche
desktop-moment-late = de madrugada
desktop-moment-detail = Para esta hora: { $artists } y más
desktop-day-monday = lunes
desktop-day-tuesday = martes
desktop-day-wednesday = miércoles
desktop-day-thursday = jueves
desktop-day-friday = viernes
desktop-day-saturday = sábado
desktop-day-sunday = domingo
desktop-search-tile = Búsqueda
desktop-forget-search = Quitar «{ $query }»
desktop-recent-searches = Búsquedas recientes
desktop-browse-all = Explorar todo

## A track's menu
desktop-add-to-queue = Agregar a la cola
desktop-play-next = Poner a continuación
desktop-remove-like = Quitar de Tus me gusta
desktop-add-to-new-playlist = Agregar a una playlist nueva
desktop-add-to = Agregar a
desktop-remove-from-playlist = Quitar de esta playlist
desktop-go-to-album = Ir al álbum
desktop-go-to-artist = Ir al artista
desktop-remove-download = Quitar descarga
desktop-download-offline = Descargar para escuchar sin conexión

## Pages
desktop-open-failed = No se pudo abrir
desktop-song-tap = Tocá la tapa para escucharla.
desktop-duration = Duración
desktop-columns = Columnas
desktop-search-failed = No se pudo buscar
desktop-see-downloads = Ver descargas
desktop-try-other-words = Probá con otras palabras.
desktop-shuffle-on = Activar aleatorio
desktop-smart-shuffle-on = Activar aleatorio con recomendaciones
desktop-shuffle-off = Desactivar aleatorio
desktop-search-page = Buscar en esta página
desktop-sort-list-order = Orden de la lista
desktop-sort-button = Ordenar
desktop-subscribers = { $subscribers } suscriptores
desktop-singles = Sencillos y EP
desktop-save = Guardar
desktop-in-library = En tu biblioteca
desktop-download-failed = No se pudo descargar
desktop-downloads-empty = Nada descargado
desktop-downloads-empty-detail = Lo que descargues desde el menú de una canción queda acá, para escucharlo sin conexión.
desktop-downloads-count = { $count ->
    [one] 1 canción en este equipo
   *[other] { $count } canciones en este equipo
}
desktop-downloads-saving = { $saved } en este equipo, { $saving } descargando
desktop-liked-empty = Todavía no marcaste nada
desktop-liked-empty-detail = El corazón de la barra de abajo guarda acá lo que te gusta.

## Settings
desktop-crossfade = Crossfade
desktop-crossfade-off = No
desktop-crossfade-detail = Mezcla el final de una canción con el comienzo de la siguiente.
desktop-autoplay = Reproducción automática
desktop-autoplay-detail = Cuando termina lo que estás escuchando, sigue con algo similar.
desktop-system-output = Predeterminado del sistema
desktop-system-output-named = Sistema: { $name }
desktop-output-default = { $name } · predeterminado
desktop-output-missing = Salida guardada no disponible
desktop-output-device = Dispositivo de salida
desktop-output-device-detail = Parlantes, auriculares o una salida Bluetooth.
desktop-outputs-searching = Buscando salidas de audio…
desktop-outputs-error = No pudimos consultar las salidas. { $error }
desktop-outputs-none = No se encontraron salidas adicionales. Podés seguir usando la predeterminada del sistema.
desktop-outputs-count = { $count ->
    [one] { $count } salida disponible en este equipo.
   *[other] { $count } salidas disponibles en este equipo.
}
desktop-refresh-outputs = Actualizar salidas
desktop-connections = Conexiones y dispositivos
desktop-connections-footer = Emparejá tus auriculares o parlantes desde la configuración Bluetooth del sistema. Después, actualizá las salidas y elegilos arriba.
desktop-audio-output = Salida de audio
desktop-catalog = Catálogo de música
desktop-catalog-detail = Dónde buscás y de dónde salen artistas y álbumes. El audio siempre llega desde YouTube.
desktop-quality-up-to = Hasta { $kbps } kbps
desktop-quality = Calidad
desktop-normalize = Normalizar el volumen
desktop-normalize-detail = Baja las canciones más fuertes para que todas suenen al mismo nivel.
desktop-mono = Audio mono
desktop-mono-detail = Los dos parlantes reproducen lo mismo.
desktop-quality-footer = La calidad cambia desde la próxima canción.
desktop-display = Visualización
desktop-show-library-setting = Mostrar biblioteca
desktop-show-library-detail = Tus playlists, artistas y álbumes en el panel izquierdo.
desktop-show-now-playing-detail = La tapa, la letra y el artista en el panel derecho.
desktop-clips = Reproducir videos automáticamente
desktop-clips-detail = Reemplaza la carátula por el video cuando está visible Lo que suena.
desktop-npv-on-play = Mostrar el panel Estás escuchando al hacer clic en Reproducir
desktop-settings-search = Buscar en Configuración
desktop-compact-library = Usar la vista compacta de la biblioteca
desktop-canvas-detail = Efectos visuales breves y en repetición cuando se reproduce una canción.
desktop-reduce-motion = Reducir movimiento
desktop-reduce-motion-detail = Los cambios de una vez, sin animaciones.
desktop-sort = Orden
desktop-sort-recent = Recientes
desktop-view = Vista
desktop-import-settings = Importar música de otras apps
desktop-import-settings-detail = Playlists de Spotify, Apple Music, YouTube Music y Deezer, tus Me gusta de Last.fm o un archivo CSV.
desktop-about = Acerca de
desktop-version = Versión
desktop-licenses = Licencias de terceros
desktop-licenses-detail = Motor de audio adaptado de zuno (Apache-2.0). Tarjeta de pista según Spell UI (MIT). Íconos de Lucide (ISC) y Bootstrap Icons (MIT). Catálogo con ytmapi-rs (MIT).
desktop-storage = Almacenamiento y privacidad
desktop-delete-downloads = Eliminar todas las descargas
desktop-clear-recent = Borrar abiertos recientemente
desktop-clear-recent-settings-detail = Álbumes y artistas de Inicio

## What plays
desktop-hide-panel = Ocultar este panel
desktop-lyrics-eyebrow = LETRA
desktop-show-lyrics = Mostrar la letra
desktop-open-queue = Abrir la cola
desktop-next-eyebrow = A CONTINUACIÓN
desktop-about-artist = Acerca del artista
desktop-show-cover = Ver la tapa
desktop-show-video = Ver el video
desktop-exit-fullscreen = Salir de pantalla completa (Esc)
desktop-song-video = Video de la canción
desktop-song-audio = Cambiar a audio
desktop-exit-cinema = Salir del modo cine
desktop-fullscreen = Pantalla completa
desktop-up-next = Lo que viene
desktop-queue-detail = La cola, en su orden real
desktop-now-playing = Sonando
desktop-nothing-yet = Nada por ahora
desktop-nothing-playing = Nada sonando
desktop-nothing-playing-detail = Elegí una canción y acá aparece.
desktop-lyrics-nothing-detail = Elegí una canción y acá aparece su letra.
desktop-lyrics-missing = Letra no disponible
desktop-lyrics-missing-detail = El servicio todavía no tiene la letra de esta canción.
desktop-search-again = Volver a buscar
desktop-lyrics-failed = No se pudo cargar la letra
desktop-lyrics-unsynced = Letra sin sincronización · { $source }
desktop-recommended = Recomendada
desktop-remove-from-queue = Quitar de la cola
desktop-next-up = A continuación
desktop-in-queue = En la cola
desktop-queue-empty = Nada en la cola
desktop-queue-empty-detail = Elegí una canción y acá aparece lo que sigue.
desktop-previous = Anterior
desktop-next = Siguiente
desktop-repeat = Repetir
desktop-lyrics = Letra
desktop-lyrics-expand = Ampliar reproductor
desktop-lyrics-restore = Mostrar paneles laterales
desktop-lyrics-resume = Volver a la línea actual
desktop-queue = Cola
desktop-mute = Silenciar
desktop-unmute = Activar sonido

## Equalizer
desktop-equalizer-custom = Personalizado
desktop-equalizer-gain = Ganancia
desktop-equalizer-preamp = Previo
desktop-equalizer-reset = Restablecer

## Profile
desktop-profile = Perfil
desktop-profile-playlists = { $count ->
    [one] 1 playlist
   *[other] { $count } playlists
}
desktop-profile-following = { $count ->
    [one] 1 artista seguido
   *[other] { $count } artistas seguidos
}
desktop-profile-liked = { $count ->
    [one] 1 canción que te gusta
   *[other] { $count } canciones que te gustan
}
desktop-profile-only-you = Solo lo ves vos
desktop-top-artists = Artistas más escuchados
desktop-top-tracks = Canciones más escuchadas
desktop-your-playlists = Tus playlists
desktop-profile-details = Detalles del perfil
desktop-profile-details-detail = Tu nombre y tu foto quedan en esta computadora.
desktop-profile-name = Nombre
desktop-profile-edit = Cambiar el nombre
desktop-choose-photo = Elegir foto
desktop-remove-photo = Quitar foto
desktop-add-to-playlist = Agregar a una playlist
desktop-profile-top-artists = Artistas más escuchados este mes
desktop-profile-top-tracks = Canciones más escuchadas este mes
desktop-profile-public-playlists = Playlists públicas
desktop-profile-following-section = Siguiendo
desktop-profile-by = De { $name }
desktop-profile-public-count = { $count ->
    [one] 1 playlist pública
   *[other] { $count } playlists públicas
}
desktop-profile-following-count = { $count ->
    [one] 1 seguido
   *[other] { $count } seguidos
}
desktop-profile-edit-menu = Editar perfil
desktop-replay = Wrapped
desktop-profile-name-placeholder = Agregá un nombre visible
desktop-profile-name-required = El nombre visible es obligatorio.

## Handing the account over
desktop-handoff = Pasar a otro dispositivo
desktop-handoff-detail = Tus datos viven en este dispositivo. Pasalos a tu teléfono o a tu computadora en la misma red, con un código o su QR.
desktop-handoff-send = Enviar
desktop-handoff-receive = Recibir
desktop-handoff-starting = Preparando…
desktop-handoff-phone-detail = Escaneá el QR con la cámara del teléfono y abrilo en Surco.
desktop-handoff-computer-detail = En el otro dispositivo, en Configuración › Pasar a otro dispositivo › Recibir, escribí:
desktop-handoff-copy = Copiar código
desktop-handoff-with-phone = Con un teléfono
desktop-handoff-scan-detail = Escaneá el código con la cámara.
desktop-handoff-with-computer = En una computadora, escribí
desktop-handoff-copy-short = Copiar
desktop-handoff-waiting = Esperando al otro dispositivo…
desktop-handoff-what = Qué se lleva
desktop-handoff-profile = Perfil
desktop-handoff-library = Biblioteca
desktop-handoff-library-detail = Artistas que seguís y álbumes guardados
desktop-handoff-settings-detail = Reproducción, calidad, pantalla e idioma
desktop-handoff-history = Lo que escuchaste
desktop-handoff-history-detail = Lo que el inicio usa para recomendarte
desktop-handoff-profile-detail = Tu nombre y tu foto
desktop-handoff-playlists-detail = Tus playlists y carpetas
desktop-handoff-liked-detail = Las canciones que te gustan
desktop-handoff-equalizer-detail = Tus ajustes del ecualizador
desktop-handoff-receive-detail = Escribí el código que muestra el otro dispositivo en Enviar.
desktop-handoff-receive-code = XXXX-XXXX-XXXX
desktop-handoff-look = Buscar
desktop-handoff-or-type = o escribí el código
desktop-handoff-fetching = Trayendo la cuenta…
desktop-handoff-bringing = Trayendo tus datos…
desktop-handoff-bringing-detail = Dejá los dos dispositivos abiertos y en la misma red.
desktop-handoff-came = Qué traer
desktop-handoff-replace-detail = Lo que traigas reemplaza lo que hay acá en esas partes; lo demás queda como está.
desktop-handoff-take = Traer
desktop-handoff-about = Tus datos a tu teléfono o a otra computadora, con un código o un QR.
desktop-import-step-open = Abrí la playlist o el álbum en { $app }.
desktop-import-step-copy-spotify = Tocá ⋯ › Compartir › Copiar enlace.
desktop-import-step-copy-apple = Tocá ⋯ › Compartir › Copiar.
desktop-import-step-copy-youtube = Tocá ⋯ › Compartir › Copiar vínculo.
desktop-import-step-paste = Pegalo acá abajo.
desktop-profile-following-title = Artistas que seguís
desktop-profile-first-playlist = Creá tu primera playlist
desktop-profile-first-playlist-detail = Es fácil, te vamos a ayudar. O traé las que ya tenés en otra app.
desktop-handoff-push-title = ¿Tu teléfono muestra un código?
desktop-handoff-push-detail = Escribilo acá y esta computadora le envía tus datos.
desktop-handoff-push = Enviar
desktop-handoff-pushing = Enviando…
desktop-handoff-pushed = Listo: tus datos ya están en el otro dispositivo.
desktop-handoff-step-network = Conectá el otro dispositivo a la misma red Wi-Fi.
desktop-loudness = Nivel de volumen
desktop-loudness-detail = Ajusta el volumen según tu entorno. El nivel Fuerte puede disminuir la calidad del audio.
desktop-loudness-quiet = Silencioso
desktop-loudness-normal = Normal
desktop-loudness-loud = Fuerte
desktop-track-notifications = Mostrar notificaciones de escritorio al cambiar de canción
desktop-startup-window = Comportamiento de inicio y de ventanas
desktop-autostart = Abrir Surco automáticamente después de iniciar sesión en la computadora
desktop-autostart-off = No
desktop-autostart-minimized = Minimizado
desktop-autostart-normal = Sí
desktop-close-minimizes = El botón Cerrar debería minimizar la ventana de Surco
desktop-news-subtitle = Los últimos lanzamientos de artistas que seguís.
desktop-news-empty-title = Aún no tenemos novedades para vos
desktop-news-filter-music = Música
desktop-activity = Actividad de Escuchar juntos
desktop-sort-recents = Recientes
desktop-library-collapse = Comprimir Tu biblioteca
desktop-library-expand = Expandir Tu biblioteca
desktop-clear-filters = Eliminar filtros
desktop-import-card-cta = Importar biblioteca

## Library: create menu, playlist and folder actions, dialogs
desktop-lib-playlist-name = Mi playlist n.º { $number }
desktop-lib-mixed-name = Mi playlist mixta n.º { $number }
desktop-lib-folder-new = Carpeta nueva
desktop-lib-create-playlist = Playlist
desktop-lib-create-playlist-detail = Creá una playlist con canciones o episodios
desktop-lib-create-mixed = Playlist mixta
desktop-lib-create-mixed-detail = Mezclá canciones con transiciones suaves
desktop-lib-beta = Beta
desktop-lib-create-blend = Blend
desktop-lib-create-blend-detail = Combiná los gustos de tus amigos en una playlist
desktop-lib-create-folder = Carpeta
desktop-lib-create-folder-detail = Organizá tus playlists
desktop-lib-add-queue = Agregar a la fila
desktop-lib-add-profile = Agregar al perfil
desktop-lib-remove-profile = Quitar del perfil
desktop-lib-edit-details = Editar detalles
desktop-lib-delete = Eliminar
desktop-lib-download = Descargar
desktop-lib-remove-download = Quitar descarga
desktop-lib-create-playlist-action = Crear playlist
desktop-lib-create-folder-action = Crear carpeta
desktop-lib-make-private = Hacer privada
desktop-lib-make-public = Hacer pública
desktop-lib-invite = Invitar colaboradores
desktop-lib-exclude-taste = Excluir de tu perfil de gustos
desktop-lib-include-taste = Incluir en tu perfil de gustos
desktop-lib-move-folder = Mover a carpeta
desktop-lib-find-folder = Buscar una carpeta
desktop-lib-add-other = Agregar a otra playlist
desktop-lib-pin = Fijar playlist
desktop-lib-unpin = Dejar de fijar playlist
desktop-lib-share = Compartir
desktop-lib-copy-link = Copiar link de la playlist
desktop-lib-delete-title = ¿Quieres eliminar de Tu biblioteca?
desktop-lib-delete-body = Se eliminará { $name } de Tu biblioteca.
desktop-lib-cancel = Cancelar
desktop-lib-name = Nombre
desktop-lib-name-placeholder = Agregá un nombre
desktop-lib-description = Descripción
desktop-lib-description-placeholder = Agregá una descripción opcional
desktop-lib-save = Guardar
desktop-lib-name-required = El nombre de la playlist es obligatorio.
desktop-lib-description-breaks = No se admiten saltos de línea en la descripción.
desktop-lib-change-photo = Cambiar foto
desktop-lib-remove-photo = Quitar foto
desktop-lib-folder = Carpeta
desktop-lib-folder-subtitle = Carpeta • { $count ->
    [one] 1 playlist
   *[other] { $count } playlists
}
desktop-lib-remove-folder = Quitar de la carpeta
desktop-lib-find-playlist = Buscar una playlist
desktop-lib-rename = Cambiar nombre
## Playlist page
desktop-playlist-public = Playlist pública
desktop-playlist-private = Playlist privada
desktop-playlist-songs = { $count ->
    [one] 1 canción
   *[other] { $count } canciones
}
desktop-select-count = { $count ->
    [one] 1 canción seleccionada
   *[other] { $count } canciones seleccionadas
}
desktop-playlist-time = { $hours } h { $minutes } min
desktop-playlist-minutes = { $minutes } min
desktop-playlist-meta = { $songs }, { $time }
desktop-playlist-details = Nombre y detalles
desktop-sort-custom = Orden personalizado
desktop-date-added = Fecha de incorporación
desktop-added-days-ago = { $days ->
    [one] hace 1 día
   *[other] hace { $days } días
}
desktop-added-date = { $day } { $month } { $year }
desktop-find-title = Busquemos algo para tu playlist
desktop-find-placeholder = Buscá canciones o episodios
desktop-month-1 = enero
desktop-month-2 = febrero
desktop-month-3 = marzo
desktop-month-4 = abril
desktop-month-5 = mayo
desktop-month-6 = junio
desktop-month-7 = julio
desktop-month-8 = agosto
desktop-month-9 = septiembre
desktop-month-10 = octubre
desktop-month-11 = noviembre
desktop-month-12 = diciembre
desktop-related-videos = Videos musicales relacionados
desktop-your-updates = Tus avisos
desktop-caught-up = Ya estás al día
desktop-caught-up-detail = Acá vas a ver cuándo sale una versión nueva de Surco y qué trae.
