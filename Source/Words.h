#pragma once

#include <string>

namespace music {

// Takes the language of the system, such as "es-AR": the app speaks Spanish, and English to all the others.
void setLanguage(const std::string &tag);
// The one to ask the catalogs for.
const char *catalogLanguage();

// What the app says in English, in its language. What has no translation stays as it is.
const char *tr(const char *english);
// The same for what the engine says, which may begin with a number, as in "12 songs", or name either service.
std::string tr(const std::string &english);
// A text that names Deezer, with the name of another service in its place.
std::string trFor(const std::string &service, const char *english);
// How the radio of an artist or a song is called.
std::string radioOf(const std::string &name);

} // namespace music
