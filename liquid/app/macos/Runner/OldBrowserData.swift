import WebKit

private let removed = "oldBrowserDataRemoved"
private let inspector = "__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached"

@MainActor
func removeOldBrowserData(marks: UserDefaults = .standard) async {
  guard !marks.bool(forKey: removed), let app = Bundle.main.bundleIdentifier else { return }
  marks.removeObject(forKey: inspector)
  var complete = true
  let files = FileManager.default
  for library in files.urls(for: .libraryDirectory, in: .userDomainMask) {
    for folder in [
      "WebKit/\(app)/WebsiteData", "WebKit/\(app)/WebsiteDataStore", "Caches/\(app)/WebKit",
      "HTTPStorages/\(app)",
    ] {
      let kept = library.appendingPathComponent(folder)
      let stores = (try? files.contentsOfDirectory(atPath: kept.path)) ?? []
      let old = stores.contains(where: isWebStore) ? stores.filter { !isWebStore($0) } : [""]
      for file in old.map(kept.appendingPathComponent) {
        try? files.removeItem(at: file)
        if files.fileExists(atPath: file.path) { complete = false }
      }
    }
  }
  let first = WKWebsiteDataStore.default()
  if #available(macOS 14, *) {
    for profile in await WKWebsiteDataStore.allDataStoreIdentifiers
    where !isWebStore(profile.uuidString) {
      do { try await WKWebsiteDataStore.remove(forIdentifier: profile) } catch { complete = false }
    }
  }
  await first.removeData(
    ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast)
  marks.set(complete, forKey: removed)
}
