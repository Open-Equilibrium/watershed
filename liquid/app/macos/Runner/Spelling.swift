import Cocoa
import FlutterMacOS

private let dictionaryQueue = DispatchQueue(label: "liquid.spelling")

func spellingLanguages(available: [String], spelling: [String], preferred: [String]) -> [String] {
  func base(_ id: String) -> Substring { id.prefix { $0 != "_" && $0 != "-" } }
  let automatic = Set(spelling.map(base)) == Set(available.map(base))
  var order = automatic ? [] : spelling
  for id in preferred {
    let choices = available.filter { base($0) == base(id) }
    if let match = Bundle.preferredLocalizations(from: choices, forPreferences: [id]).first,
       choices.contains(match), !order.contains(match) {
      order.append(match)
    }
  }
  return order
}

func spellingCall(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  let checker = NSSpellChecker.shared
  let defaults = UserDefaults.standard
  let key = "checkSpellingWhileTyping"
  switch call.method {
  case "settings":
    let languages = checker.availableLanguages.reduce(into: [String: String]()) { names, id in
      names[id] = Locale(identifier: id).localizedString(forIdentifier: id) ?? id
    }
    let ids = spellingLanguages(
      available: checker.availableLanguages,
      spelling: checker.automaticallyIdentifiesLanguages ? checker.userPreferredLanguages : [checker.language()],
      preferred: Locale.preferredLanguages)
    result(["enabled": defaults.object(forKey: key) as? Bool ?? true,
            "languages": languages, "preferred": ids])
  case "enable":
    defaults.set(call.arguments as? Bool, forKey: key)
    result(nil)
  case "open":
    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension")!)
    result(nil)
  case "learn":
    if let word = call.arguments as? String { checker.learnWord(word) }
    result(nil)
  case "check", "guesses":
    guard let args = call.arguments as? [String: Any], let text = args["text"] as? String else {
      return result([])
    }
    let language = args["language"] as? String
    let range = NSRange(location: 0, length: text.utf16.count)
    if call.method == "guesses" {
      return result(checker.guesses(forWordRange: range, in: text, language: language,
                                    inSpellDocumentWithTag: 0) ?? [])
    }
    if let language {
      guard checker.availableLanguages.contains(language) else { return result([]) }
      dictionaryQueue.async {
        var hits = [[Any]]()
        var at = 0
        while at < range.length {
          let hit = checker.checkSpelling(of: text, startingAt: at, language: language, wrap: false,
                                          inSpellDocumentWithTag: 0, wordCount: nil)
          if hit.location == NSNotFound || hit.length == 0 { break }
          at = NSMaxRange(hit)
          hits.append([hit.location, at, language])
        }
        DispatchQueue.main.async { [hits] in result(hits) }
      }
      return
    }
    let types: NSTextCheckingResult.CheckingType = [.spelling, .orthography]
    checker.requestChecking(of: text, range: range, types: types.rawValue, options: [:],
                            inSpellDocumentWithTag: 0) { _, results, orthography, _ in
      DispatchQueue.main.async {
        result(results.filter { $0.resultType == .spelling }.map { hit -> [Any] in
          let lang = checker.language(forWordRange: hit.range, in: text, orthography: orthography)
          return [hit.range.location, NSMaxRange(hit.range), lang as Any]
        })
      }
    }
  default:
    result(FlutterMethodNotImplemented)
  }
}
