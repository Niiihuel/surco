#include "Words.h"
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
    {"Podcasts", "Podcasts"},
    {"Playlists", "Playlists"},
    {"All Playlists", "Todas las playlists"},
    {"Search", "Buscar"},
    {"Loading…", "Cargando…"},

    // Kinds.
    {"Song", "Canción"},
    {"Episode", "Episodio"},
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
    {"Add songs to ", "Agrega canciones a "},
    {"Song Added", "canción agregada"},
    {"Songs Added", "canciones agregadas"},
    {"Suggested Songs", "Canciones sugeridas"},
    {"Remove from Playlist", "Quitar de la playlist"},
    {"Removed from Playlist", "Se quitó de la playlist"},
    {"Invite Others", "Invitar a otras personas"},
    {"Delete from Library", "Eliminar de la biblioteca"},
    {"Deleted from Library", "Se eliminó de la biblioteca"},
    {"Do you want to delete this playlist from your library?", "¿Quieres eliminar esta playlist de tu biblioteca?"},
    {"Discard Changes", "Descartar cambios"},
    {"Do you want to discard your changes?", "¿Quieres descartar los cambios?"},
    {"Could Not Add to the Playlist", "No se pudo agregar a la playlist"},
    {"Could Not Open the Playlist", "No se pudo abrir la playlist"},
    {"Could Not Save the Playlist", "No se pudo guardar la playlist"},
    {"Could Not Delete the Playlist", "No se pudo eliminar la playlist"},
    {"Could Not Make the Invitation", "No se pudo crear la invitación"},

    // Pages and searches.
    {"Artists, Songs, and More", "Artistas, canciones y más"},
    {"Artists, Songs, Podcasts, and More", "Artistas, canciones, podcasts y más"},
    {"Find", "Buscar"},
    {"Find in Page", "Buscar en la página"},
    {"Find in Artist", "Buscar en el artista"},
    {"Find in Songs", "Buscar en las canciones"},
    {"Find in Playlist", "Buscar en la playlist"},
    {"Find in Playlists", "Buscar en las playlists"},
    {"Recently Searched", "Búsquedas recientes"},
    {"Top Results", "Mejores resultados"},
    {"Nothing Here Yet", "Todavía no hay nada aquí"},
    {"Cannot Load This Page", "No se puede cargar esta página"},
    {"Top Songs", "Canciones populares"},
    {"Appears On", "Aparece en"},
    {"Similar Artists", "Artistas similares"},
    {"Episodes", "Episodios"},
    {"Videos", "Videos"},
    {"Browse Categories", "Explorar categorías"},
    {"From What Plays", "A partir de lo que suena"},
    {"song", "canción"},
    {"songs", "canciones"},
    {"episode", "episodio"},
    {"episodes", "episodios"},
    {"hour", "hora"},
    {"hours", "horas"},
    {"minute", "minuto"},
    {"minutes", "minutos"},
    {"monthly listeners", "oyentes mensuales"},

    // The account.
    {"Account", "Cuenta"},
    {"Your Account", "Tu cuenta"},
    {"Sign In", "Iniciar sesión"},
    {"Sign In…", "Iniciar sesión…"},
    {"Sign Out", "Cerrar sesión"},
    {"Sign In to Spotify", "Inicia sesión en Spotify"},
    {"Signing In…", "Iniciando sesión…"},
    {"Finish in the window that just opened. This one will tell you when you are in.",
     "Termina en la ventana que se acaba de abrir. Esta te avisará cuando hayas entrado."},
    {"Checking your account. It only takes a moment.", "Comprobando tu cuenta. Solo tarda un momento."},
    {"You Are Not Signed In", "No se inició sesión"},
    {"Welcome", "Te damos la bienvenida"},
    {"Welcome, ", "Te damos la bienvenida, "},
    {"You are signed in. Your library is on its way.", "Ya iniciaste sesión. Tu biblioteca está en camino."},
    {"Sign in to see your songs, albums and playlists.", "Inicia sesión para ver tus canciones, álbumes y playlists."},

    // The settings.
    {"Settings", "Ajustes"},
    {"Settings…", "Ajustes…"},
    {"Music", "Música"},
    {"Source", "Fuente"},
    {"Without an account: your library is only on this device.",
     "Sin cuenta: tu biblioteca está solo en este dispositivo."},
    {"Your library, your playlists and full songs need a Spotify account.",
     "Tu biblioteca, tus playlists y las canciones completas necesitan una cuenta de Spotify."},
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

    // The updates.
    {"Updates", "Actualizaciones"},
    {"Check Automatically", "Buscar automáticamente"},
    {"Check for Updates…", "Buscar actualizaciones…"},
    {"Checking for updates…", "Buscando actualizaciones…"},
    {"Surco is up to date.", "Surco está actualizado."},
    {"You have ", "Tienes la "},
    {"Downloading. The music goes on, and you can close this.",
     "Descargando. La música sigue, y puedes cerrar esto."},
    {"Ready. The music stops while Surco opens again.", "Lista. La música se detiene mientras Surco se vuelve a abrir."},
    {"What’s New", "Novedades"},
    {"Read More", "Leer más"},
    {"Software Update", "Actualización de software"},
    {"Update", "Actualizar"},
    {"Update to ", "Actualizar a "},
    {"Update Available", "Actualización disponible"},
    {"Update Now", "Actualizar ahora"},
    {"Later", "Más tarde"},
    {"Restart Now", "Reiniciar ahora"},
    {"Restart to Update", "Reinicia para actualizar"},
    {"Could Not Update", "No se pudo actualizar"},
    {"Quit Surco", "Salir de Surco"},
    {"Surco cannot start", "Surco no puede iniciar"},

    // Why the engine did not do something.
    {"Sign in to see your library", "Inicia sesión para ver tu biblioteca"},
    {"Sign in to play", "Inicia sesión para reproducir"},
    {"sign in to play", "Inicia sesión para reproducir"},
    {"Spotify ended this login. Sign in again.", "Spotify cerró esta sesión. Vuelve a iniciarla."},
    {"Install Chromium or Chrome to play here, or choose another device",
     "Instala Chromium o Chrome para reproducir aquí, o elige otro dispositivo"},
    {"There is nothing to play here", "No hay nada para reproducir aquí"},
    {"There is nothing to add", "No hay nada para agregar"},
    {"A playlist of Spotify only has songs of Spotify", "Una playlist de Spotify solo tiene canciones de Spotify"},
    {"There is no update", "No hay ninguna actualización"},
    {"Surco cannot tell where it is installed", "Surco no puede saber dónde está instalado"},
    {"the update is too large", "La actualización es demasiado grande"},
    {"the update did not arrive whole", "La actualización no llegó completa"},
    {"YouTube does not give its music to this device now. Try again later, or choose Spotify in Settings.",
     "YouTube no le da su música a este dispositivo ahora. Vuelve a intentarlo más tarde, o elige Spotify en Ajustes."},
};
} // namespace

void setLanguage(const std::string &tag) {
    const bool spoken = tag == "es" || tag.starts_with("es-") || tag.starts_with("es_");
    catalog = !spoken ? "en" : tag == "es" || tag.substr(3).starts_with("ES") ? "es" : "es-419";
}

const char *catalogLanguage() {
    return catalog;
}

const char *tr(const char *english) {
    const auto found = inSpanish() ? spanish.find(english) : spanish.end();
    return found == spanish.end() ? english : found->second;
}

std::string tr(const std::string &english) {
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
