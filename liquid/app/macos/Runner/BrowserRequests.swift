import Cocoa
import WebKit

let browserDownloadLimit: Int64 = 1 << 30
private let pressCounts: TimeInterval = 5
private let menuPressCounts: TimeInterval = 60

private let mostAsked = 32
private let cannotResume =
  "only the page itself can ask for it. Use the page's own button to download it."
private let guardWorld = WKContentWorld.world(name: "liquid")
private let pressScript = """
  for (const kind of ['pointerdown', 'keydown']) {
    addEventListener(kind, (event) => {
      if (event.isTrusted) webkit.messageHandlers.press.postMessage(null)
    }, { capture: true, passive: true })
  }
  """

struct PageFrame: Equatable {
  let main: Bool
  let origin: String
}

extension PageFrame {
  init(_ frame: WKFrameInfo) {
    let origin = frame.securityOrigin
    self.init(
      main: frame.isMainFrame, origin: "\(origin.protocol)://\(origin.host):\(origin.port)")
  }

  init?(source action: WKNavigationAction) {
    guard let frame = action.value(forKey: "sourceFrame") as? WKFrameInfo else { return nil }
    self.init(frame)
  }
}

final class PersonPress {
  private var until: TimeInterval = 0
  private var frame: PageFrame?

  func note(_ event: NSEvent, now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
    switch event.type {
    case .leftMouseDown, .otherMouseDown: start(now + pressCounts)
    case .rightMouseDown: start(now + menuPressCounts)
    case .keyDown where event.keyCode != 53 && !event.modifierFlags.contains(.command):
      start(now + pressCounts)
    default: break
    }
  }

  func landed(in frame: PageFrame) { self.frame = frame }

  func take(
    by asking: PageFrame?, now: TimeInterval = ProcessInfo.processInfo.systemUptime
  ) -> Bool {
    guard now < until, let asking, asking == frame else { return false }
    end()
    return true
  }

  func end() { start(0) }

  private func start(_ until: TimeInterval) {
    self.until = until
    frame = nil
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
  request.url.map(isWeb) == true
    && (request.httpMethod ?? "GET").uppercased() == "GET"
}

private func isWeb(_ url: URL) -> Bool {
  ["http", "https"].contains(url.scheme?.lowercased() ?? "")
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

  func downloadDidFinish(_ download: WKDownload) { finished() }

  func finished() {
    guard let file, !over else { return }
    let size = try? FileManager.default.attributesOfItem(atPath: file.path)[.size] as? NSNumber
    guard let size, size.int64Value <= limit else { return fail(tooLarge) }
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

final class BrowserDownloads {
  private var running: Set<BrowserDownload> = []
  private var quitting: NSObjectProtocol?

  init() {
    quitting = NotificationCenter.default.addObserver(
      forName: NSApplication.willTerminateNotification, object: nil, queue: nil
    ) { [weak self] _ in self?.drop() }
  }

  deinit { quitting.map(NotificationCenter.default.removeObserver) }

  func follow(_ download: WKDownload, report: @escaping (BrowserRequest) -> Void) {
    let following = BrowserDownload(report: report) { [weak self] in self?.running.remove($0) }
    running.insert(following)
    following.follow(download)
  }

  func drop() {
    running.forEach { $0.drop() }
    running = []
  }
}

let browserDownloads = BrowserDownloads()

private final class PressListener: NSObject, WKScriptMessageHandler {
  private weak var press: PersonPress?

  init(_ press: PersonPress) { self.press = press }

  func userContentController(
    _ controller: WKUserContentController, didReceive message: WKScriptMessage
  ) { press?.landed(in: PageFrame(message.frameInfo)) }
}

final class BrowserGuard: NSObject, WKUIDelegate, WKNavigationDelegate {
  let press = PersonPress()
  private weak var webView: WKWebView?
  private weak var ui: (NSObjectProtocol & WKUIDelegate)?
  private weak var navigation: (NSObjectProtocol & WKNavigationDelegate)?
  private let report: (BrowserRequest) -> Void
  private var monitor: Any?
  private var asked: [(url: URL?, main: Bool, frame: PageFrame?, resumable: Bool)] = []
  private var explained = false

  init(_ webView: WKWebView, report: @escaping (BrowserRequest) -> Void) {
    self.webView = webView
    self.report = report
    ui = webView.uiDelegate
    navigation = webView.navigationDelegate
    super.init()
    webView.configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
    webView.uiDelegate = self
    webView.navigationDelegate = self
    let content = webView.configuration.userContentController
    content.add(PressListener(press), contentWorld: guardWorld, name: "press")
    content.addUserScript(
      WKUserScript(
        source: pressScript, injectionTime: .atDocumentStart, forMainFrameOnly: false,
        in: guardWorld))
    monitor = NSEvent.addLocalMonitorForEvents(
      matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown, .keyDown]
    ) { [weak self] event in
      if let self, self.reaches(event) { self.press.note(event) }
      return event
    }
  }

  deinit {
    if let monitor { NSEvent.removeMonitor(monitor) }
  }

  func reaches(_ event: NSEvent) -> Bool {
    guard let webView, let window = webView.window, event.window === window else { return false }
    if event.type == .keyDown {
      return (window.firstResponder as? NSView)?.isDescendant(of: webView) ?? false
    }
    guard let content = window.contentView else { return false }
    let at = content.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow
    return content.hitTest(at)?.isDescendant(of: webView) ?? false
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

  private func follow(_ download: WKDownload) { browserDownloads.follow(download, report: report) }

  func mayDownload(_ url: URL?, name: String?, by frame: PageFrame?, resumable: Bool) -> Bool {
    if press.take(by: frame) { return true }
    guard let url else { return false }
    let name = name ?? url.lastPathComponent
    if resumable {
      report(.offer(url, name: name))
    } else if !explained {
      explained = true
      report(.failed(name: name, message: cannotResume))
    }
    return false
  }

  func webView(_ webView: WKWebView, didCommit committed: WKNavigation!) {
    press.end()
    explained = false
    navigation?.webView?(webView, didCommit: committed)
  }

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    guard press.take(by: PageFrame(source: navigationAction)),
      let url = navigationAction.request.url
    else { return nil }
    if opensAsTab(navigationAction.request) {
      report(.popup(url))
    } else if isWeb(url) {
      webView.load(navigationAction.request)
    }
    return nil
  }

  func webView(
    _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor ([URL]?) -> Void
  ) {
    guard press.take(by: PageFrame(frame)) else { return completionHandler(nil) }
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
    let request = navigationAction.request
    let source = PageFrame(source: navigationAction)
    if navigationAction.shouldPerformDownload {
      let may = mayDownload(request.url, name: nil, by: source, resumable: opensAsTab(request))
      return decisionHandler(may ? .download : .cancel)
    }
    let main = navigationAction.targetFrame?.isMainFrame ?? false
    asked = asked.suffix(mostAsked - 1) + [(request.url, main, source, opensAsTab(request))]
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
      let main = navigationResponse.isForMainFrame
      let ask =
        asked.last { $0.url == response.url && $0.main == main }
        ?? asked.last { main && $0.main }
      let may = mayDownload(
        response.url, name: response.suggestedFilename, by: ask?.frame,
        resumable: ask?.resumable ?? false)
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

private let audibleKey = "_isPlayingAudio"
private let muteAudio: UInt = 1
private var listenerKey = 0

func mutePage(_ webView: WKWebView, _ on: Bool) -> Bool {
  let mute = Selector(("_setPageMuted:"))
  guard webView.responds(to: mute), let method = webView.method(for: mute) else { return false }
  typealias Mute = @convention(c) (AnyObject, Selector, UInt) -> Void
  unsafeBitCast(method, to: Mute.self)(webView, mute, on ? muteAudio : 0)
  return true
}

func listenToPage(_ webView: WKWebView, report: @escaping (Bool) -> Void) {
  guard webView.responds(to: Selector((audibleKey))),
    objc_getAssociatedObject(webView, &listenerKey) == nil
  else { return }
  objc_setAssociatedObject(
    webView, &listenerKey, PageListener(webView, report: report),
    .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

private final class PageListener: NSObject {
  private let report: (Bool) -> Void
  private unowned(unsafe) let webView: WKWebView

  init(_ webView: WKWebView, report: @escaping (Bool) -> Void) {
    self.webView = webView
    self.report = report
    super.init()
    webView.addObserver(self, forKeyPath: audibleKey, options: [.new], context: nil)
  }

  override func observeValue(
    forKeyPath keyPath: String?, of object: Any?, change: [NSKeyValueChangeKey: Any]?,
    context: UnsafeMutableRawPointer?
  ) {
    report(change?[.newKey] as? Bool ?? false)
  }

  deinit { webView.removeObserver(self, forKeyPath: audibleKey) }
}
