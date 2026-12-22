import Cocoa
import WebKit

let browserDownloadLimit: Int64 = 1 << 30
private let pressCounts: TimeInterval = 5
private let menuPressCounts: TimeInterval = 60

final class PersonPress {
  private var until: TimeInterval = 0

  func note(_ event: NSEvent, now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
    switch event.type {
    case .leftMouseDown, .otherMouseDown: until = now + pressCounts
    case .rightMouseDown: until = now + menuPressCounts
    case .keyDown where event.keyCode != 53 && !event.modifierFlags.contains(.command):
      until = now + pressCounts
    default: break
    }
  }

  func take(now: TimeInterval = ProcessInfo.processInfo.systemUptime) -> Bool {
    defer { until = 0 }
    return now < until
  }
}

enum BrowserRequest: Equatable {
  case popup(URL)
  case offer(URL, name: String)
  case downloaded(URL, name: String)
  case failed(name: String, message: String)

  func arguments(id: Int64) -> [String: Any] {
    switch self {
    case .popup(let url): return ["id": id, "kind": "popup", "url": url.absoluteString]
    case .offer(let url, let name):
      return ["id": id, "kind": "offer", "url": url.absoluteString, "name": name]
    case .downloaded(let file, let name):
      return ["id": id, "kind": "downloaded", "file": file.path, "name": name]
    case .failed(let name, let message):
      return ["id": id, "kind": "failed", "name": name, "message": message]
    }
  }
}

func opensAsTab(_ request: URLRequest) -> Bool {
  ["http", "https"].contains(request.url?.scheme?.lowercased() ?? "")
    && (request.httpMethod ?? "GET").uppercased() == "GET"
}

func isAttachment(_ response: URLResponse) -> Bool {
  let disposition =
    (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition") ?? ""
  return disposition.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("attachment")
}

final class BrowserDownload: NSObject, WKDownloadDelegate {
  private let report: (BrowserRequest) -> Void
  private let ended: (BrowserDownload) -> Void
  private let limit: Int64
  private var file: URL?
  private var name = "download"
  private var size: NSKeyValueObservation?
  private var over = false
  private weak var download: WKDownload?

  init(
    limit: Int64 = browserDownloadLimit, report: @escaping (BrowserRequest) -> Void,
    ended: @escaping (BrowserDownload) -> Void
  ) {
    self.limit = limit
    self.report = report
    self.ended = ended
  }

  func follow(_ download: WKDownload) {
    download.delegate = self
    self.download = download
    size = download.progress.observe(\.completedUnitCount) { [weak self] now, _ in
      guard let self, now.completedUnitCount > self.limit else { return }
      DispatchQueue.main.async { self.refuse() }
    }
  }

  func destination(for response: URLResponse, name suggested: String) -> URL? {
    name = suggested.isEmpty ? "download" : suggested
    guard response.expectedContentLength <= limit else {
      fail(tooLarge)
      return nil
    }
    file = FileManager.default.temporaryDirectory
      .appendingPathComponent("liquid-download-\(UUID().uuidString)")
    return file
  }

  func download(
    _ download: WKDownload, decideDestinationUsing response: URLResponse,
    suggestedFilename: String, completionHandler: @escaping @MainActor (URL?) -> Void
  ) {
    completionHandler(destination(for: response, name: suggestedFilename))
  }

  func downloadDidFinish(_ download: WKDownload) {
    guard let file, !over else { return }
    over = true
    report(.downloaded(file, name: name))
    ended(self)
  }

  func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
    fail(error.localizedDescription)
  }

  private var tooLarge: String {
    let most = ByteCountFormatter.string(fromByteCount: limit, countStyle: .binary)
    return "The file is larger than \(most)."
  }

  func drop() {
    guard !over else { return }
    over = true
    download?.cancel { _ in }
    if let file { try? FileManager.default.removeItem(at: file) }
  }

  private func refuse() {
    guard !over else { return }
    drop()
    tell(tooLarge)
  }

  private func fail(_ message: String) {
    guard !over else { return }
    over = true
    if let file { try? FileManager.default.removeItem(at: file) }
    tell(message)
  }

  private func tell(_ message: String) {
    report(.failed(name: name, message: message))
    ended(self)
  }
}

final class BrowserGuard: NSObject, WKUIDelegate, WKNavigationDelegate {
  let press = PersonPress()
  private weak var webView: WKWebView?
  private weak var ui: (NSObjectProtocol & WKUIDelegate)?
  private weak var navigation: (NSObjectProtocol & WKNavigationDelegate)?
  private let report: (BrowserRequest) -> Void
  private var monitor: Any?
  private var downloads: Set<BrowserDownload> = []

  init(_ webView: WKWebView, report: @escaping (BrowserRequest) -> Void) {
    self.webView = webView
    self.report = report
    ui = webView.uiDelegate
    navigation = webView.navigationDelegate
    super.init()
    webView.configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
    webView.uiDelegate = self
    webView.navigationDelegate = self
    monitor = NSEvent.addLocalMonitorForEvents(
      matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown, .keyDown]
    ) { [weak self] event in
      if let self, self.reaches(event) { self.press.note(event) }
      return event
    }
  }

  deinit {
    if let monitor { NSEvent.removeMonitor(monitor) }
    downloads.forEach { $0.drop() }
  }

  private func reaches(_ event: NSEvent) -> Bool {
    guard let webView, let window = webView.window, event.window === window else { return false }
    if event.type == .keyDown {
      return (window.firstResponder as? NSView)?.isDescendant(of: webView) ?? false
    }
    return webView.bounds.contains(webView.convert(event.locationInWindow, from: nil))
  }

  override func responds(to selector: Selector!) -> Bool {
    super.responds(to: selector) || forwardingTarget(for: selector) != nil
  }

  override func forwardingTarget(for selector: Selector!) -> Any? {
    if let navigation, navigation.responds(to: selector) { return navigation }
    if let ui, ui.responds(to: selector) { return ui }
    return nil
  }

  func start(_ url: URL) {
    webView?.startDownload(using: URLRequest(url: url)) { [weak self] in self?.follow($0) }
  }

  private func follow(_ download: WKDownload) {
    let following = BrowserDownload(report: report) { [weak self] in self?.downloads.remove($0) }
    downloads.insert(following)
    following.follow(download)
  }

  private func mayDownload(_ url: URL?, name: String?) -> Bool {
    if press.take() { return true }
    if let url { report(.offer(url, name: name ?? url.lastPathComponent)) }
    return false
  }

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    guard press.take(), let url = navigationAction.request.url else { return nil }
    if opensAsTab(navigationAction.request) {
      report(.popup(url))
    } else if ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
      webView.load(navigationAction.request)
    }
    return nil
  }

  func webView(
    _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor ([URL]?) -> Void
  ) {
    guard press.take() else { return completionHandler(nil) }
    let panel = NSOpenPanel()
    panel.canChooseFiles = true
    panel.canChooseDirectories = parameters.allowsDirectories
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection
    panel.message = "Choose what \(frame.securityOrigin.host) gets."
    let answer: (NSApplication.ModalResponse) -> Void = { response in
      completionHandler(response == .OK ? panel.urls : nil)
    }
    if let window = webView.window {
      panel.beginSheetModal(for: window, completionHandler: answer)
    } else {
      panel.begin(completionHandler: answer)
    }
  }

  func webView(
    _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
    decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
  ) {
    if navigationAction.shouldPerformDownload {
      let may = mayDownload(navigationAction.request.url, name: nil)
      return decisionHandler(may ? .download : .cancel)
    }
    guard let navigation,
      navigation.webView?(
        webView, decidePolicyFor: navigationAction, decisionHandler: decisionHandler) != nil
    else { return decisionHandler(.cancel) }
  }

  func webView(
    _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
    decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
  ) {
    let response = navigationResponse.response
    if !navigationResponse.canShowMIMEType || isAttachment(response) {
      let may = mayDownload(response.url, name: response.suggestedFilename)
      return decisionHandler(may ? .download : .cancel)
    }
    guard let navigation,
      navigation.webView?(
        webView, decidePolicyFor: navigationResponse, decisionHandler: decisionHandler) != nil
    else { return decisionHandler(.allow) }
  }

  func webView(
    _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
  ) { follow(download) }

  func webView(
    _ webView: WKWebView, navigationResponse: WKNavigationResponse,
    didBecome download: WKDownload
  ) { follow(download) }
}

private var guardKey = 0

func guardBrowser(_ webView: WKWebView, report: @escaping (BrowserRequest) -> Void) {
  guard browserGuard(of: webView) == nil else { return }
  let made = BrowserGuard(webView, report: report)
  objc_setAssociatedObject(webView, &guardKey, made, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

func browserGuard(of webView: WKWebView) -> BrowserGuard? {
  objc_getAssociatedObject(webView, &guardKey) as? BrowserGuard
}

func focusPage(_ webView: WKWebView, tries: Int = 50) {
  if let window = webView.window {
    window.makeFirstResponder(webView)
    return
  }
  guard tries > 0 else { return }
  DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { [weak webView] in
    if let webView { focusPage(webView, tries: tries - 1) }
  }
}
