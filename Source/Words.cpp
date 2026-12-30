#include "Words.h"
#include "Morphglass/Text/Localization/Localization.h"
#include <algorithm>
#include <string_view>
#include <unordered_map>

namespace music {
namespace {
const char *catalog = "en";

bool inSpanish() {
    return catalog[1] == 's';
}

const std::unordered_map<std::string_view, const char *> spanish{
    // Places.
    {"Home", "Inicio"},
    {"New", "Novedades"},
    {"Library", "Biblioteca"},
    {"Your Library", "Tu biblioteca"},
    {"Recently Added", "Agregados recientemente"},
    {"Recently Played", "Escuchados recientemente"},
    {"Artists", "Artistas"},
    {"Albums", "Álbumes"},
    {"Songs", "Canciones"},
    {"Playlists", "Playlists"},
    {"All Playlists", "Todas las playlists"},
    {"Local Music", "Música local"},
    {"Search", "Buscar"},
    {"Loading…", "Cargando…"},

    // Kinds.
    {"Song", "Canción"},
    {"Album", "Álbum"},
    {"Artist", "Artista"},

    // The player.
    {"Play", "Reproducir"},
    {"Pause", "Pausar"},
    {"Play or Pause", "Reproducir o pausar"},
    {"Previous", "Anterior"},
    {"Next", "Siguiente"},
    {"Shuffle", "Aleatorio"},
    {"Repeat", "Repetir"},
    {"Similar Songs After the Last One", "Canciones similares después de la última"},
    {"Lyrics", "Letra"},
    {"Playing Next", "A continuación"},
    {"Not Playing", "Sin reproducción"},
    {"Playing", "En reproducción"},
    {"This Device", "Este dispositivo"},
    {"Translation", "Traducción"},
    {"Show Translation", "Mostrar traducción"},
    {"These Lyrics Are in Your Language", "Esta letra ya está en tu idioma"},
    {"Translation Not Available Now", "La traducción no está disponible ahora"},
    {"There are no lyrics for this song.", "No hay letra para esta canción."},
    {"Written by: ", "Escrita por: "},
    {"The Queue Is Empty", "La fila está vacía"},
    {"Cannot Play", "No se puede reproducir"},

    // What is done with a song, an album or a playlist.
    {"More", "Más"},
    {"Add", "Agregar"},
    {"Added", "Agregada"},
    {"Close", "Cerrar"},
    {"Cancel", "Cancelar"},
    {"Done", "Listo"},
    {"Edit", "Editar"},
    {"Save", "Guardar"},
    {"Create", "Crear"},
    {"Clear", "Borrar"},
    {"Refresh", "Actualizar"},
    {"Try Again", "Reintentar"},
    {"Not Now", "Ahora no"},
    {"Are You Still There?", "¿Sigues ahí?"},
    {"The music will pause in two minutes.", "La música se pausará en dos minutos."},
    {"Keep Listening", "Seguir escuchando"},
    {"Share", "Compartir"},
    {"Copy Link", "Copiar enlace"},
    {"Link Copied", "Enlace copiado"},
    {"Favorite", "Agregar a favoritos"},
    {"Undo Favorite", "Quitar de favoritos"},
    {"Favorite Songs", "Canciones favoritas"},
    {"Added to", "Se agregó a"},
    {"Removed from Favorites", "Se quitó de favoritos"},
    {"Could Not Add to Favorites", "No se pudo agregar a favoritos"},
    {"Could Not Remove from Favorites", "No se pudo quitar de favoritos"},
    {"Play Next", "Reproducir a continuación"},
    {"Add to Queue", "Agregar a la fila"},
    {"Added to Queue", "Se agregó a la fila"},
    {"Remove from Queue", "Quitar de la fila"},
    {"Could Not Add the Song", "No se pudo agregar la canción"},
    {"Could Not Remove the Song", "No se pudo quitar la canción"},
    {"Add to Library", "Agregar a la biblioteca"},
    {"Added to Library", "Se agregó a la biblioteca"},
    {"Removed from Library", "Se quitó de la biblioteca"},
    {"Could Not Add to Library", "No se pudo agregar a la biblioteca"},
    {"Could Not Remove from Library", "No se pudo quitar de la biblioteca"},
    {"Create Station", "Crear radio"},
    {"Go to Album", "Ir al álbum"},
    {"Go to Artist", "Ir al artista"},

    // Playlists.
    {"Add to Playlist", "Agregar a una playlist"},
    {"Add to Playlist…", "Agregar a una playlist…"},
    {"New Playlist", "Nueva playlist"},
    {"New Playlist…", "Nueva playlist…"},
    {"Edit Playlist", "Editar playlist"},
    {"Playlist Title", "Título de la playlist"},
    {"Description", "Descripción"},
    {"Show on My Profile and in Search", "Mostrar en mi perfil y en la búsqueda"},
    {"Add Music", "Agregar música"},
    {"Song Added", "canción agregada"},
    {"Songs Added", "canciones agregadas"},
    {"Download", "Descargar"},
    {"Downloads", "Descargas"},
    {"Downloading", "Descargando"},
    {"Downloaded", "Descargadas"},
    {"Available Offline", "Disponible sin conexión"},
    {"No matching local file was found.", "No se encontró un archivo local que coincida."},
    {"Requires Internet", "Requiere conexión"},
    {"Local File", "Archivo local"},
    {"Audio Quality", "Calidad de audio"},
    {"Quality", "Calidad"},
    {"Best Available", "La mejor disponible"},
    {"Up to AAC 256 kbps with Premium. It counts from the next song, and for new downloads.",
     "Hasta AAC 256 kbps con Premium. Vale desde la próxima canción y para las nuevas descargas."},
    {"Up to FLAC, if your account and the song have it, or else the next one below. It counts from the next song, and for new "
     "downloads.",
     "Hasta FLAC, si tu cuenta y la canción lo tienen, o si no la siguiente más baja. Vale desde la próxima canción y para las "
     "nuevas descargas."},
    {"Song Downloaded", "canción descargada"},
    {"Songs Downloaded", "canciones descargadas"},
    {"Remove Download", "Eliminar descarga"},
    {"Cancel Download", "Cancelar descarga"},
    {"Remove All Downloads", "Eliminar todas las descargas"},
    {"Could Not Download", "No se pudo descargar"},
    {"Could not download this song from YouTube Music. Check your internet connection and try again.",
     "No se pudo descargar esta canción desde YouTube Music. Revisá tu conexión a internet y probá de nuevo."},
    {"Could Not Remove the Download", "No se pudo eliminar la descarga"},
    {"No Downloads", "No hay descargas"},
    {"Sign in to Deezer to download music.", "Inicia sesión en Deezer para descargar música."},
    {"Downloads from Deezer are unavailable for this account or device.",
     "Las descargas de Deezer no están disponibles para esta cuenta o dispositivo."},
    {"Download songs, albums and playlists to listen without a connection.",
     "Descarga canciones, álbumes y playlists para escucharlas sin conexión."},
    {"Deezer does not allow downloads for this account.", "Deezer no permite descargas con esta cuenta."},
    {"Deezer has no download for this song.", "Esta canción no está disponible para descargar en Deezer."},
    {"Invalid download address", "La dirección de la descarga no es válida"},
    {"Incomplete download", "La descarga está incompleta"},
    {"Import Music", "Importar música"},
    {"Import Music…", "Importar música…"},
    {"Import Files…", "Importar archivos…"},
    {"Add Folder…", "Agregar carpeta…"},
    {"Rescan Library", "Volver a escanear"},
    {"Song Imported", "canción importada"},
    {"Songs Imported", "canciones importadas"},
    {"Local Library Updated", "Biblioteca local actualizada"},
    {"Save Local Playlist", "Guardar playlist local"},
    {"Only songs from your imported files", "Solo canciones de tus archivos importados"},
    {"Copy to This Device", "Copiar en este dispositivo"},
    {"Saving to Local Music", "Guardando en Música local"},
    {"Saved to Local Music", "Guardado en Música local"},
    {"Could Not Save Local Music", "No se pudo guardar en Música local"},
    {"Could Not Remove Local Music", "No se pudo quitar de Música local"},
    {"Local playlist not found", "No se encontró la playlist local"},
    {"Invalid local playlist entry", "Hay una entrada no válida en la playlist local"},
    {"Local playlist is too large", "La playlist local es demasiado grande"},
    {"Invalid local audio file", "El archivo de audio local no es válido"},
    {"Invalid local music folder", "La carpeta de música local no es válida"},
    {"Local audio file changed during copy", "El archivo de audio cambió durante la copia"},
    {"Import the playlist with its audio files or add their folder first.",
     "Importa la playlist junto con los archivos de audio o agrega primero la carpeta que los contiene."},
    {"Removed from Local Library", "Se quitó de la biblioteca local"},
    {"Remove from Local Library", "Quitar de la biblioteca local"},
    {"Could Not Import Music", "No se pudo importar la música"},
    {"Import audio files or a folder with your music and M3U playlists to listen offline.",
     "Importa archivos de audio o una carpeta con tu música y playlists M3U para escuchar sin conexión."},
    {"Play your own MP3, FLAC, M4A, Opus and WAV files offline.",
     "Reproduce tus propios archivos MP3, FLAC, M4A, Opus y WAV sin conexión."},
    {"No supported audio files found there", "No se encontraron archivos de audio compatibles ahí"},
    {"Local audio file not found", "No se encontró el archivo de audio local"},
    {"Local album not found", "No se encontró el álbum local"},
    {"Local artist not found", "No se encontró el artista local"},
    {"Suggested Songs", "Canciones sugeridas"},
    {"Remove from Playlist", "Quitar de la playlist"},
    {"Removed from Playlist", "Se quitó de la playlist"},
    {"Delete from Library", "Eliminar de la biblioteca"},
    {"Deleted from Library", "Se eliminó de la biblioteca"},
    {"Do you want to delete this playlist from your library?", "¿Quieres eliminar esta playlist de tu biblioteca?"},
    {"Discard Changes", "Descartar cambios"},
    {"Do you want to discard your changes?", "¿Quieres descartar los cambios?"},
    {"Could Not Add to the Playlist", "No se pudo agregar a la playlist"},
    {"Could Not Open the Playlist", "No se pudo abrir la playlist"},
    {"Could Not Save the Playlist", "No se pudo guardar la playlist"},
    {"Could Not Delete the Playlist", "No se pudo eliminar la playlist"},

    // Pages and searches.
    {"Artists, Songs, and More", "Artistas, canciones y más"},
    {"Artists, Songs, Lyrics, and More", "Artistas, canciones, letras y más"},
    {"in Deezer", "en Deezer"},
    {"in Your Library", "en tu biblioteca"},
    {"Explicit", "Explícito"},
    {"Search by Voice", "Buscar por voz"},
    {"Find", "Buscar"},
    {"Find in Page", "Buscar en la página"},
    {"Find in Artist", "Buscar en el artista"},
    {"Find in Songs", "Buscar en las canciones"},
    {"Find in Playlist", "Buscar en la playlist"},
    {"Find in Playlists", "Buscar en las playlists"},
    {"Recently Searched", "Búsquedas recientes"},
    {"Top Results", "Top resultados"},
    {"Nothing Here Yet", "Todavía no hay nada aquí"},
    {"Cannot Load This Page", "No se puede cargar esta página"},
    {"Top Songs", "Canciones populares"},
    {"Appears On", "Aparece en"},
    {"Similar Artists", "Artistas similares"},
    {"Browse Categories", "Explorar categorías"},
    {"Quick Access", "Acceso rápido"},
    {"From What Plays", "A partir de lo que suena"},
    {"song", "canción"},
    {"songs", "canciones"},
    {"hour", "hora"},
    {"hours", "horas"},
    {"minute", "minuto"},
    {"minutes", "minutos"},
    {"monthly listeners", "oyentes mensuales"},

    // The account.
    {"Account", "Cuenta"},
    {"Position", "Posición"},
    {"Sections", "Secciones"},
    {"Your Account", "Tu cuenta"},
    {"Sign In", "Iniciar sesión"},
    {"Sign In…", "Iniciar sesión…"},
    {"Sign Out", "Cerrar sesión"},
    {"Sign In to Deezer", "Inicia sesión en Deezer"},
    {"Signing In…", "Iniciando sesión…"},
    {"Finish in the window that just opened. This one will tell you when you are in.",
     "Termina en la ventana que se acaba de abrir. Esta te avisará cuando hayas entrado."},
    {"Checking your account. It only takes a moment.", "Comprobando tu cuenta. Solo tarda un momento."},
    {"You Are Not Signed In", "No se inició sesión"},
    {"Welcome", "Te damos la bienvenida"},
    {"Welcome, ", "Te damos la bienvenida, "},
    {"You are signed in. Your library is on its way.", "Ya iniciaste sesión. Tu biblioteca está en camino."},
    {"Sign in to see your songs, albums and playlists.", "Inicia sesión para ver tus canciones, álbumes y playlists."},

    // The first screens.
    {"Who Do You Listen To?", "¿A quién escuchas?"},
    {"Choose up to 10. Deezer adds them to your library and recommends music by them.",
     "Elige hasta 10. Deezer los agrega a tu biblioteca y te recomienda parecidos."},
    {" of ", " de "},
    {"Choose up to 10", "Elige hasta 10"},
    {"Find an Artist", "Buscar un artista"},
    {"No Artists Found", "No se encontraron artistas"},
    {"All", "Todos"},
    {"Continue", "Continuar"},
    {"Choose Artists…", "Elegir artistas…"},
    {"Change Photo…", "Cambiar foto…"},
    {"Move and Scale", "Mover y escalar"},
    {"Could Not Change the Photo", "No se pudo cambiar la foto"},
    {"Choose a JPEG or PNG picture", "La foto tiene que ser JPEG o PNG"},

    // The settings.
    {"Service", "Servicio"},
    {"Signed In", "Sesión iniciada"},
    {"Services that are not signed in open their sign-in page when chosen.",
     "Al elegir un servicio sin sesión iniciada se abre su pantalla para iniciar sesión."},
    {"Who’s Listening?", "¿Quién va a escuchar?"},
    {"Settings", "Ajustes"},
    {"Settings…", "Ajustes…"},
    {"Music", "Música"},
    {"Plays up to AAC 256 kbps with Premium. Downloads use AAC with the browser's Widevine module when Spotify refuses the direct key.",
     "Reproduce hasta AAC 256 kbit/s con Premium. Las descargas usan AAC con el módulo Widevine del navegador cuando Spotify rechaza la clave directa."},
    {"FLAC up to 24-bit/192 kHz where your subscription and the album have it, stepping down when they do not. It counts from the next song.",
     "FLAC hasta 24 bits/192 kHz donde tu suscripción y el álbum lo tengan, y baja al siguiente cuando no. Se aplica desde la próxima canción."},
    {"Your library, your playlists and full songs need a Deezer account.",
     "Tu biblioteca, tus playlists y las canciones completas necesitan una cuenta de Deezer."},
    {"General", "General"},
    {"Appearance", "Apariencia"},
    {"System", "Sistema"},
    {"Light", "Claro"},
    {"Dark", "Oscuro"},
    {"Playback", "Reproducción"},
    {"Autoplay", "Reproducción automática"},
    {"About", "Información"},
    {"Version", "Versión"},
    {"Source Code", "Código fuente"},
    {"Licenses", "Licencias"},

    // What is new.
    {"Videos", "Videos"},
    {"Show Videos", "Mostrar videos"},
    {"Behind the songs and the artists that have one. Without them, only pictures.",
     "Detrás de las canciones y los artistas que tengan uno. Sin ellos, solo las imágenes."},
    {"New Music", "Música nueva"},
    {"Tell Me About New Albums", "Avisar de álbumes nuevos"},
    {"When one of the artists of your library has one.", "Cuando un artista de tu biblioteca saque uno."},
    {"New Albums", "Álbumes nuevos"},
    {" New Albums", " álbumes nuevos"},
    {"New Album from ", "Nuevo álbum de "},
    {"The new album from ", "El nuevo álbum de "},
    {" is here.", " ya está aquí."},
    {"From ", "De "},
    {" and ", " y "},
    {"View Album", "Ver el álbum"},
    {"View Them", "Verlos"},

    // The updates.
    {"Updates", "Actualizaciones"},
    {"Check Automatically", "Buscar automáticamente"},
    {"Check for Updates…", "Buscar actualizaciones…"},
    {"Checking for updates…", "Buscando actualizaciones…"},
    {"Surco is up to date.", "Surco está actualizado."},
    {"You have the latest version, ", "Tienes la última versión, la "},
    {"A new version is here. You have ", "Ya está la versión nueva. Tienes la "},
    {"Downloading. The music goes on, and you can close this.",
     "Descargando. La música sigue, y puedes cerrar esto."},
    {"Ready. The music stops while Surco opens again.", "Lista. La música se detiene mientras Surco se vuelve a abrir."},
    {"Ready. Surco closes to install it. Then open it again.", "Lista. Surco se cierra para instalarla. Después, ábrelo de nuevo."},
    {"What’s New", "Novedades"},
    {"Read More", "Leer más"},
    {"Software Update", "Actualización de software"},
    {"Update", "Actualizar"},
    {"Update to ", "Actualizar a "},
    {"Update Available", "Actualización disponible"},
    {"Update Now", "Actualizar ahora"},
    {"Later", "Más tarde"},
    {"Restart Now", "Reiniciar ahora"},
    {"Install Now", "Instalar ahora"},
    {"Restart to Update", "Reinicia para actualizar"},
    {"Ready to Install", "Lista para instalar"},
    {"The installation was canceled.", "Se canceló la instalación."},
    {"Could Not Update", "No se pudo actualizar"},
    {"Quit Surco", "Salir de Surco"},
    {"Surco cannot start", "Surco no puede iniciar"},

    // Why the engine did not do something.
    {"Sign in to see your library", "Inicia sesión para ver tu biblioteca"},
    {"Deezer ended this login. Sign in again.", "Deezer cerró esta sesión. Vuelve a iniciarla."},
    {"Deezer did not take this login", "Deezer no aceptó esta sesión"},
    {"Deezer refused the login", "Deezer no aceptó esta sesión"},
    {"Deezer did not play it", "Deezer no la reprodujo"},
    {"Deezer did not resume playback", "Deezer no reanudó la reproducción"},
    {"the song took too long to load", "La canción tardó demasiado en cargar"},
    {"the browser did not start", "El navegador que reproduce no arrancó"},
    {"the browser that plays the audio closed", "Se cerró el navegador que reproduce"},
    {"Deezer cannot keep this", "Deezer no puede guardar esto"},
    {"Deezer has nothing like this", "Deezer no tiene nada así"},
    {"Deezer did not send the library", "Deezer no envió la biblioteca"},
    {"Sign in to Spotify to play its songs", "Inicia sesión en Spotify para reproducir sus canciones"},
    {"Spotify needs permission to download. Approve it in the window that opens.",
     "Spotify necesita permiso para descargar. Aceptalo en la ventana que se abre."},
    {"The window closed before Spotify allowed downloads.", "La ventana se cerró antes de que Spotify permitiera las descargas."},
    {"Spotify's download login could not listen on this computer.", "El inicio de descargas de Spotify no pudo escuchar en esta computadora."},
    {"Spotify gave no download token", "Spotify no dio el permiso de descarga"},
    {"Install Chromium or Chrome to download Spotify songs", "Instala Chromium o Chrome para descargar canciones de Spotify"},
    {"Spotify does not let this account play it", "Spotify no permite reproducirla con esta cuenta"},
    {"Spotify has no audio of this song here", "Spotify no tiene el audio de esta canción aquí"},
    {"Spotify refused the key that opens this song for download. Set your Widevine device (.wvd) in Settings, under Downloads, and try again.",
     "Spotify no dio la clave para abrir esta canción y descargarla. Pon tu dispositivo Widevine (.wvd) en Ajustes, en Descargas, e inténtalo otra vez."},
    {"Sign in to Apple Music again", "Vuelve a iniciar sesión en Apple Music"},
    {"Sign in to Apple Music to play this", "Inicia sesión en Apple Music para reproducir esto"},
    {"Apple Music only opened the preview", "Apple Music solo abrió la vista previa"},
    {"Apple Music did not give a catalog token", "Apple Music no dio el permiso del catálogo"},
    {"Apple Music did not say where its player is", "Apple Music no dijo dónde está su reproductor"},
    {"no media-user-token in that text", "no hay media-user-token en ese texto"},
    {"Downloads", "Descargas"},
    {"Wrapper Host", "Host del wrapper"},
    {"Widevine Device (.wvd)", "Dispositivo Widevine (.wvd)"},
    {"Import Widevine Device (.wvd)…", "Importar dispositivo Widevine (.wvd)…"},
    {"Import .wvd…", "Importar .wvd…"},
    {"Widevine Device Imported", "Dispositivo Widevine importado"},
    {"Could Not Import Widevine Device", "No se pudo importar el dispositivo Widevine"},
    {"Chosen once from your files. Needed for Apple Music offline downloads where the system has no Widevine module of its own.",
     "Se elige una vez desde tus archivos. Hace falta para las descargas de Apple Music sin conexión donde el sistema no tiene su propio módulo Widevine."},
    {"Apple Music downloads on this device need a Widevine device file (.wvd) once. Import yours and the download starts again.",
     "Para descargar en este dispositivo necesitás una sola vez un archivo de dispositivo Widevine (.wvd). Importá el tuyo y la descarga empieza de nuevo."},
    {"not a Widevine device file (bad magic)", "no es un archivo de dispositivo Widevine (.wvd)"},
    {"Widevine device file is truncated", "el archivo de dispositivo Widevine está incompleto"},
    {"Widevine device file holds an empty key or client identification",
     "el archivo de dispositivo Widevine no tiene una clave válida"},
    {"Used when Spotify or Apple Music refuses a download's key: the file is opened with this .wvd of yours. Nothing is bundled.",
     "Se usa cuando Spotify o Apple Music rechaza la clave de una descarga: el archivo se abre con este .wvd tuyo. No se incluye ninguno."},
    {"Use HTTPS", "Usar HTTPS"},
    {"AppleMusicDecrypt wrapper-lite for offline ALAC/AAC. Default 127.0.0.1:12340.",
     "Wrapper-lite de AppleMusicDecrypt para ALAC/AAC offline. Por defecto 127.0.0.1:12340."},
    {"Apple Music needs wrapper-lite at ", "Apple Music necesita wrapper-lite en "},
    {" (see AppleMusicDecrypt). Start it and try again.", " (véase AppleMusicDecrypt). Inícialo e inténtalo de nuevo."},
    {"wrapper-lite is running but has no Apple Music login. Run wrapper-lite --login and start it again.",
     "wrapper-lite está en marcha pero no tiene sesión de Apple Music. Ejecutá wrapper-lite --login y volvé a iniciarlo."},
    {"Apple Music has no download URL for this song", "Apple Music no tiene URL de descarga para esta canción"},
    {"Apple Music has no stream for this quality", "Apple Music no tiene stream para esta calidad"},
    {"Apple Music playlist has no segments", "La playlist de Apple Music no tiene segmentos"},
    {"Signing in to Apple Music only works on a computer for now.",
     "Por ahora solo se puede iniciar sesión en Apple Music desde una computadora."},
    {"Apple Music has no lyrics here yet", "Apple Music aún no tiene letras aquí"},
    {"This browser has no Widevine. Open Chromium once and let it install it, or use Chrome.",
     "Este navegador no tiene Widevine. Abre Chromium una vez y deja que lo instale, o usa Chrome."},
    {"Too many requests. Try again in a while.", "Demasiados pedidos. Prueba de nuevo en un rato."},
    {"Deezer has no radio there", "Deezer no tiene una radio de eso"},
    {"Install Chromium or Chrome to play here", "Instala Chromium o Chrome para reproducir aquí"},
    {"install Chromium or Chrome to sign in", "Instala Chromium o Chrome para iniciar sesión"},
    {"the window closed before anybody signed in", "La ventana se cerró antes de que alguien iniciara sesión"},
    {"There is nothing to play here", "No hay nada para reproducir aquí"},
    {"There is nothing to add", "No hay nada para agregar"},
    {"There is no update", "No hay ninguna actualización"},
    {"Surco cannot tell where it is installed", "Surco no puede saber dónde está instalado"},
    {"the update is too large", "La actualización es demasiado grande"},
    {"the update did not arrive whole", "La actualización no llegó completa"},
};
} // namespace

void setLanguage(const std::string &tag) {
    const bool spoken = tag == "es" || tag.starts_with("es-") || tag.starts_with("es_");
    catalog = !spoken ? "en" : tag == "es" || tag.substr(3).starts_with("ES") ? "es" : "es-419";
    // What the library writes by itself: "Cancel", "Paste"…
    morphglass::Localization::setLanguage(catalog);
}

const char *catalogLanguage() {
    return catalog;
}

const char *tr(const char *english) {
    const auto found = inSpanish() ? spanish.find(english) : spanish.end();
    return found == spanish.end() ? english : found->second;
}

// What both services say is written once, with the name of the first.
constexpr std::string_view written = "Deezer";

std::string trFor(const std::string &service, const char *english) {
    std::string text = tr(english);
    if (const auto at = text.find(written); at != std::string::npos) {
        text.replace(at, written.size(), service);
        // "a Deezer account", but "an Apple Music account".
        if (service.starts_with("A") && at >= 2 && text.compare(at - 2, 2, "a ") == 0 && (at == 2 || text[at - 3] == ' ')) {
            text.insert(at - 1, "n");
        }
    }
    return text;
}

std::string tr(const std::string &english) {
    const std::string service = "Spotify";
    if (const auto at = english.find(service); at != std::string::npos && !spanish.contains(english)) {
        return trFor(service, std::string(english).replace(at, service.size(), written).c_str());
    }
    const auto space = english.find(' ');
    if (!inSpanish() || space == std::string::npos || english.find_first_not_of("0123456789,") != space) {
        return tr(english.c_str());
    }
    auto number = english.substr(0, space);
    std::ranges::replace(number, ',', '.');
    return number + " " + tr(english.c_str() + space + 1);
}

std::string radioOf(const std::string &name) {
    return inSpanish() ? "Radio de " + name : name + " Radio";
}

} // namespace music
