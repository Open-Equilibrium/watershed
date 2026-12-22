import WebKit

private let signIns: Set<String> = [
  WKWebsiteDataTypeCookies, WKWebsiteDataTypeLocalStorage, WKWebsiteDataTypeSessionStorage,
  WKWebsiteDataTypeIndexedDBDatabases, WKWebsiteDataTypeServiceWorkerRegistrations,
  WKWebsiteDataTypeFetchCache,
]
private let caches: Set<String> = [
  WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeDiskCache,
  WKWebsiteDataTypeOfflineWebApplicationCache, WKWebsiteDataTypeFetchCache,
]

func browserData(_ what: String?) -> Set<String>? {
  switch what {
  case "cookies": signIns
  case "cache": caches
  case "sites": signIns.union(caches)
  case "all": WKWebsiteDataStore.allWebsiteDataTypes()
  default: nil
  }
}

final class BrowserProfiles {
  private let incognito = WKWebsiteDataStore.nonPersistent()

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
