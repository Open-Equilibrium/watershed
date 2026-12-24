import WebKit

private let caches: Set<String> = [
  WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeDiskCache,
  WKWebsiteDataTypeOfflineWebApplicationCache, WKWebsiteDataTypeFetchCache,
]

func browserData(_ what: String?) -> Set<String>? {
  switch what {
  case "cookies":
    WKWebsiteDataStore.allWebsiteDataTypes().subtracting(caches)
      .union([WKWebsiteDataTypeFetchCache])
  case "cache": caches
  case "all": WKWebsiteDataStore.allWebsiteDataTypes()
  default: nil
  }
}

final class BrowserProfiles {
  private let incognito = WKWebsiteDataStore.nonPersistent()
  private var kept: [String: BrowserSites] = [:]
  private let allowed: (_ profile: String, _ host: String) -> Void

  init(allowed: @escaping (_ profile: String, _ host: String) -> Void = { _, _ in }) {
    self.allowed = allowed
  }

  func sites(_ profile: String) -> BrowserSites {
    if let sites = kept[profile] { return sites }
    let sites = BrowserSites()
    sites.allowed = { [allowed] in allowed(profile, $0) }
    kept[profile] = sites
    return sites
  }

  static var supported: Bool {
    if #available(macOS 14, *) { return true }
    return false
  }

  func store(_ profile: String?) -> WKWebsiteDataStore? {
    switch profile {
    case "default": return .default()
    case "incognito": return incognito
    default:
      guard #available(macOS 14, *), let id = identifier(profile) else { return nil }
      return WKWebsiteDataStore(forIdentifier: id)
    }
  }

  func delete(_ profile: String?, done: @escaping (String?) -> Void) {
    guard #available(macOS 14, *), let id = identifier(profile) else {
      return done("There is no such profile.")
    }
    WKWebsiteDataStore.remove(forIdentifier: id) { done($0?.localizedDescription) }
  }

  private func identifier(_ profile: String?) -> UUID? {
    guard let id = profile.flatMap(UUID.init(uuidString:)),
      id != UUID(uuid: (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))
    else { return nil }
    return id
  }
}
