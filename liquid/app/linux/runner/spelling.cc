#include "spelling.h"

#include <glib.h>

#include <algorithm>
#include <set>

using std::string;

static bool local(const char* name) {
  return g_str_equal(name, "hunspell") || g_str_equal(name, "aspell") || g_str_equal(name, "nuspell");
}

static string family(const string& tag) {
  return tag.substr(0, tag.find_first_of("_-.@"));
}

void Spelling::refresh() {
  if (!broker) return;
  std::vector<string> available;
  enchant_broker_list_dicts(broker, [](const char* tag, const char* provider, const char*,
                                      const char*, void* data) {
    if (local(provider)) static_cast<std::vector<string>*>(data)->push_back(tag);
  }, &available);
  std::sort(available.begin(), available.end());
  auto next = available.begin();
  std::set<string> seen;
  for (auto locale = g_get_language_names(); *locale; ++locale) {
    string tag(*locale);
    tag.resize(std::min(tag.size(), tag.find_first_of(".@")));
    if (!seen.insert(family(tag)).second) continue;
    auto found = std::find(next, available.end(), tag);
    if (found == available.end())
      found = std::find_if(next, available.end(), [&](const string& id) { return family(id) == family(tag); });
    if (found != available.end()) std::rotate(next++, found, found + 1);
  }
  if (names == available) return;
  clear();
  preferred = next - available.begin();
  names = std::move(available);
  automatic.clear();
  seen.clear();
  for (const auto& tag : names)
    if (seen.insert(family(tag)).second) automatic.push_back(tag);
}

void Spelling::clear() {
  for (auto& entry : loaded)
    if (entry.second) enchant_broker_free_dict(broker, entry.second);
  loaded.clear();
}

Spelling::~Spelling() {
  clear();
  if (broker) enchant_broker_free(broker);
}

EnchantDict* Spelling::dictionary(const string& language) {
  if (std::find(names.begin(), names.end(), language) == names.end()) return nullptr;
  auto [it, fresh] = loaded.emplace(language, nullptr);
  if (!fresh) return it->second;
  auto dict = enchant_broker_request_dict(broker, language.c_str());
  if (!dict) return nullptr;
  bool allowed = false;
  enchant_dict_describe(dict, [](const char*, const char* provider, const char*, const char*, void* data) {
    *static_cast<bool*>(data) = local(provider);
  }, &allowed);
  if (allowed) it->second = dict;
  else enchant_broker_free_dict(broker, dict);
  return it->second;
}

static string normalized(const string& word) {
  g_autofree char* text = g_utf8_normalize(word.c_str(), word.size(), G_NORMALIZE_NFC);
  string result = text;
  for (size_t at = 0; (at = result.find("’", at)) != string::npos; ++at)
    result.replace(at, 3, "'");
  return result;
}

std::vector<Spelling::Hit> Spelling::check(const string& text, const string& language) {
  struct Word {
    int start, end;
    string text;
    bool unknown(EnchantDict* dict) const {
      return enchant_dict_check(dict, text.c_str(), text.size()) > 0;
    }
  };
  std::vector<Word> words;
  const char* start = nullptr;
  int offset = 0, from = 0;
  bool number = false;
  for (auto p = text.c_str(); ; p = g_utf8_next_char(p)) {
    auto c = g_utf8_get_char(p);
    if (g_unichar_isalnum(c) || (start && (g_unichar_ismark(c) ||
        ((c == '\'' || c == 0x2019) && g_unichar_isalpha(g_utf8_get_char(g_utf8_next_char(p))))))) {
      if (!start) {
        start = p;
        from = offset;
        number = false;
      }
      number |= g_unichar_isdigit(c);
    } else if (start) {
      if (!number && offset - from <= 128)
        words.push_back({from, offset, normalized(string(start, p))});
      start = nullptr;
    }
    if (!c) break;
    offset += c > 0xffff ? 2 : 1;
  }
  if (words.empty()) return {};
  string winner;
  std::vector<const Word*> best;
  auto score = [&](const string& tag) {
    auto dict = dictionary(tag);
    if (!dict) return;
    std::vector<const Word*> misses;
    for (const auto& word : words) {
      if (!word.unknown(dict)) continue;
      misses.push_back(&word);
      if (!winner.empty() && misses.size() >= best.size()) return;
    }
    winner = tag;
    best = std::move(misses);
  };
  if (language.empty()) {
    for (const auto& tag : automatic) {
      score(tag);
      if (!winner.empty() && (best.size() * 5 <= words.size() || words.size() == 1)) break;
    }
    for (size_t i = 0; i < preferred && !best.empty(); ++i) {
      if (automatic[i] == winner) continue;
      if (auto dict = dictionary(automatic[i])) {
        best.erase(std::remove_if(best.begin(), best.end(), [&](const Word* word) {
          return !word->unknown(dict);
        }), best.end());
      }
    }
  } else {
    score(language);
  }
  std::vector<Hit> hits;
  for (auto word : best) hits.push_back({word->start, word->end, winner});
  return hits;
}

std::vector<string> Spelling::guesses(string word, const string& language) {
  auto dict = dictionary(language);
  if (!dict) return {};
  word = normalized(word);
  size_t count = 0;
  auto suggestions = enchant_dict_suggest(dict, word.c_str(), word.size(), &count);
  std::vector<string> result;
  for (size_t i = 0; i < count && i < 5; ++i) result.emplace_back(suggestions[i]);
  if (suggestions) enchant_dict_free_string_list(dict, suggestions);
  return result;
}

void Spelling::learn(string word, const string& language) {
  if (auto dict = dictionary(language)) {
    word = normalized(word);
    enchant_dict_add(dict, word.c_str(), word.size());
  }
}
