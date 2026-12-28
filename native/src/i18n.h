#pragma once

#include <string>

namespace mr
{
// Language codes used by the add-on: "en" (default), "pt-BR" and "es".
std::string NormalizeLanguage(const std::string& raw);
void SetLanguage(const std::string& code);
const char* CurrentLanguageCode();

// Returns the translated string for key in the current language.
// Missing keys fall back to English, then to the key itself.
const char* Tr(const char* key);

// Same as Tr, with printf-style formatting.
std::string Trf(const char* key, ...);
}
