#pragma once

#include <enchant.h>

#include <map>
#include <string>
#include <vector>

class Spelling {
 public:
  struct Hit {
    int start, end;
    std::string language;
  };

  Spelling() { refresh(); }
  ~Spelling();
  Spelling(const Spelling&) = delete;
  void refresh();
  void clear();
  const auto& languages() const { return names; }
  std::vector<Hit> check(const std::string& text, const std::string& language);
  std::vector<std::string> guesses(std::string word, const std::string& language);
  void learn(std::string word, const std::string& language);

 private:
  EnchantDict* dictionary(const std::string& language);
  EnchantBroker* broker = enchant_broker_init();
  std::map<std::string, EnchantDict*> loaded;
  std::vector<std::string> names, automatic;
  size_t preferred = 0;
};
