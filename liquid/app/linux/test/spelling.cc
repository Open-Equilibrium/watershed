#include "../runner/spelling.h"

#include <algorithm>
#include <cassert>
#include <set>

int main() {
  const std::string word = "recieve";
  {
    Spelling spelling;
    const auto& languages = spelling.languages();
    assert(!languages.empty() && languages.front() == "de_DE");
    assert(std::find(languages.begin(), languages.end(), "en_US") != languages.end());
    std::set<std::string> families;
    for (auto& tag : languages) families.insert(tag.substr(0, tag.find('_')));
    assert(families.size() >= 10 && families.count("nl"));
    assert(spelling.check("adres", "nl_NL").empty());
    auto german = spelling.check("Ich brauche deine neue Adres für den Brief.", "");
    auto english = spelling.check("I need your new adres for the letter.", "");
    assert(german.size() == 1 && german[0].start == 23 && german[0].language == "de_DE");
    assert(english.size() == 1 && english[0].start == 16 && english[0].language == "en_US");
    auto single = spelling.check("adres", "");
    assert(single.size() == 1 && single[0].language == "de_DE");
    auto tie = spelling.check("Straßenbahn tomorrow adres", "");
    assert(tie.size() == 1 && tie[0].start == 21 && tie[0].language == "de_DE");
    spelling.learn("Liquidprobe", "de_DE");
    auto dutch = std::find_if(languages.begin(), languages.end(),
                              [](const std::string& tag) { return tag.substr(0, tag.find('_')) == "nl"; });
    spelling.learn("Liquidprobe", *dutch);
    auto four = "Liquidprobe Liquidprobe Liquidprobe adres";
    assert(spelling.check(four, "").empty());
    auto fifth = spelling.check(std::string(four) + " Liquidprobe", "");
    assert(fifth.size() == 1 && fifth[0].language == "de_DE");
    spelling.refresh();
    spelling.clear();
    auto hits = spelling.check("🙂 Straßenbahn don't can’t Haustürschlüssel B2B recieve!", "");
    assert(hits.size() == 1 && hits[0].start == 48 && hits[0].end == 55);
    assert(spelling.check("Straßenbahn", "en_US").size() == 1);
    assert(spelling.check("recieve", "xx_YY").empty());
    auto typo = spelling.check("We will recieve your letter tomorrow.", "");
    assert(typo.size() == 1 && typo[0].language == "en_US");
    auto guesses = spelling.guesses(word, typo[0].language);
    assert(std::find(guesses.begin(), guesses.end(), "receive") != guesses.end());
    assert(std::find(guesses.begin(), guesses.end(), "revidiere") == guesses.end());
    spelling.learn(word, typo[0].language);
  }
  Spelling again;
  assert(again.check(word, "en_US").empty());
  assert(again.check(word, "").empty());
  assert(again.check(word, "de_DE").size() == 1);
}
