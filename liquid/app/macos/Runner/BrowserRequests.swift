import Cocoa
import WebKit

let browserDownloadLimit: Int64 = 1 << 30
private let pressCounts: TimeInterval = 5
private let menuPressCounts: TimeInterval = 60
private let hostInPrompt = 60

private let mostAsked = 32
private let cannotResume =
  "only the page itself can ask for it. Use the page's own button to download it."
let pressScript = """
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
    guard counts(for: asking, now: now) else { return false }
    end()
    return true
  }

  func counts(
    for asking: PageFrame?, now: TimeInterval = ProcessInfo.processInfo.systemUptime
  ) -> Bool { now < until && asking != nil && asking == frame }

  func end() { start(0) }

  private func start(_ until: TimeInterval) {
    self.until = until
    frame = nil
  }
}

func isLoopback(_ url: URL) -> Bool {
  guard var host = url.host?.lowercased() else { return false }
  if host.hasSuffix(".") { host.removeLast() }
  if host == "localhost" || host.hasSuffix(".localhost") { return true }
  var short = in_addr()
  if inet_aton(host, &short) != 0 {
    let address = UInt32(bigEndian: short.s_addr)
    return address >> 24 == 127 || address == 0
  }
  var long = in6_addr()
  guard inet_pton(AF_INET6, host, &long) == 1 else { return false }
  let bytes = withUnsafeBytes(of: &long) { Array($0) }
  let empty = { (part: ArraySlice<UInt8>) in part.allSatisfy { $0 == 0 } }
  if empty(bytes[..<15]) && bytes[15] <= 1 { return true }
  return empty(bytes[..<10]) && bytes[10...11] == [0xff, 0xff]
    && (bytes[12] == 127 || empty(bytes[12...]))
}

struct LoopbackReach: Equatable {
  static let none = LoopbackReach(port: nil)
  let port: Int?

  var arguments: [String: Any] { port.map { ["port": $0] } ?? [:] }

  func allows(_ url: URL) -> Bool { !isLoopback(url) || portOf(url) == port }
}

extension LoopbackReach {
  init(to url: URL) { self.init(port: isLoopback(url) ? portOf(url) : nil) }

  init?(_ told: Any?) {
    guard let told = told as? [String: Any] else { return nil }
    self.init(port: told["port"] as? Int)
  }
}

func portOf(_ url: URL) -> Int {
  url.port ?? (url.scheme?.lowercased() == "https" ? 443 : 80)
}

enum BrowserRequest: Equatable {
  case loopback(URL)
  case offer(URL, name: String)
  case downloaded(URL, name: String)
  case failed(name: String, message: String)

  func arguments(id: Int64) -> [String: Any] {
    switch self {
    case .loopback(let url): return ["id": id, "kind": "loopback", "url": url.absoluteString]
    case .offer(let url, let name):
      return ["id": id, "kind": "offer", "url": url.absoluteString, "name": name]
    case .downloaded(let file, let name):
      return ["id": id, "kind": "downloaded", "file": file.path, "name": name]
    case .failed(let name, let message):
      return ["id": id, "kind": "failed", "name": name, "message": message]
    }
  }
}

func canRepeat(_ request: URLRequest) -> Bool {
  request.url.map(isWeb) == true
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

struct HeldNavigation {
  let main: Bool
  let url: URL?
  var navigation: AnyObject?
  var answer: (WKNavigationActionPolicy) -> Void = { _ in }
}

private func mainNavigation(of action: WKNavigationAction) -> AnyObject? {
  let navigation = Selector(("_mainFrameNavigation"))
  guard action.responds(to: navigation) else { return nil }
  return action.value(forKey: "_mainFrameNavigation") as AnyObject?
}

final class BrowserGuard: NSObject, WKUIDelegate, WKNavigationDelegate {
  let press = PersonPress()
  let dialogs = PageDialogs()
  private var pressed: (navigation: AnyObject?, leaves: Bool) = (nil, false)
  private weak var view: BrowserView?
  private let report: (BrowserRequest, _ main: Bool) -> Void
  private var monitor: Any?
  private var asked: [(url: URL?, main: Bool, frame: PageFrame?, resumable: Bool)] = []
  private var explained = false
  private var first: URL?
  private var held: [HeldNavigation]?
  private var refused: Set<Bool> = []

  init(report: @escaping (BrowserRequest, _ main: Bool) -> Void) { self.report = report }

  func watch(_ view: BrowserView) {
    self.view = view
    view.uiDelegate = self
    view.navigationDelegate = self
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
    guard let view, let window = view.window, event.window === window else { return false }
    if event.type == .keyDown {
      return (window.firstResponder as? NSView)?.isDescendant(of: view) ?? false
    }
    guard let content = window.contentView else { return false }
    let at = content.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow
    return content.hitTest(at)?.isDescendant(of: view) ?? false
  }

  func leaves(by navigation: AnyObject?) -> Bool {
    pressed.leaves && pressed.navigation === navigation
  }

  var holds: Bool { held != nil }

  func hold(_ first: URL?) {
    self.first = first
    held = []
  }

  func letGo(_ allowed: Bool = true) {
    let waiting = held ?? []
    held = nil
    let last = waiting.lastIndex { $0.main }
    for (index, each) in waiting.enumerated() {
      let goes = allowed && (!each.main || index == last)
      if goes && each.main { view?.asked(each.navigation, to: each.url) }
      each.answer(goes && reaches(each) ? .allow : .cancel)
    }
  }

  func heldNavigation(to url: URL) -> HeldNavigation? {
    guard let held, let first else { return nil }
    let last = held.last { $0.main } ?? HeldNavigation(main: true, url: first)
    return last.url == url ? last : nil
  }

  private func reaches(_ asked: HeldNavigation) -> Bool {
    guard let url = asked.url, let records = view?.records, records.limited else { return true }
    let reach = asked.main ? records.reach(of: asked.navigation) : records.reach
    if reach.allows(url) { return true }
    if refused.insert(asked.main).inserted {
      report(.loopback(url), asked.main)
    }
    return false
  }

  func start(_ url: URL) {
    view?.startDownload(using: URLRequest(url: url)) { [weak self] in
      self?.follow($0, main: false)
    }
  }

  private func follow(_ download: WKDownload, main: Bool) {
    browserDownloads.follow(download) { [report] in report($0, main) }
  }

  func mayDownload(
    _ url: URL?, name: String?, by frame: PageFrame?, resumable: Bool, main: Bool
  ) -> Bool {
    if press.take(by: frame) { return true }
    guard let url else { return false }
    let name = name ?? url.lastPathComponent
    if resumable {
      report(.offer(url, name: name), main)
    } else if !explained {
      explained = true
      report(.failed(name: name, message: cannotResume), main)
    }
    return false
  }

  func webView(_ webView: WKWebView, didCommit committed: WKNavigation!) {
    press.end()
    dialogs.end()
    explained = false
    refused = []
    view?.committed(committed)
  }

  func webViewDidClose(_ webView: WKWebView) { view?.tell(.closed) }

  func webView(_ webView: WKWebView, didStartProvisionalNavigation started: WKNavigation!) {
    view?.started(started)
  }

  func webView(_ webView: WKWebView, didFinish finished: WKNavigation!) {
    view?.finished(finished)
  }

  func webView(_ webView: WKWebView, didFail failed: WKNavigation!, withError error: Error) {
    view?.failed(error, of: failed)
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation failed: WKNavigation!,
    withError error: Error
  ) { view?.failed(error, of: failed) }

  @objc(_webView:navigation:didSameDocumentNavigation:)
  func webView(_ webView: WKWebView, moved navigation: WKNavigation?, how: Int) { view?.moved() }

  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { view?.crashed() }

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    guard press.take(by: PageFrame(source: navigationAction)),
      let url = navigationAction.request.url
    else { return nil }
    let blank = url.absoluteString.isEmpty || url.absoluteString == blankPage
    guard blank || isWeb(url) else { return nil }
    return view?.open(
      BrowserPopup(
        url: blank ? nil : url, asking: view?.address, window: popupWindowSize(windowFeatures),
        reach: view?.records.reach ?? .none),
      with: configuration)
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
    let host = shortHost(frame.securityOrigin.host) { $0.count <= hostInPrompt }
    panel.message = "Choose what \(host) gets."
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
    let main = navigationAction.targetFrame?.isMainFrame ?? false
    let navigation = mainNavigation(of: navigationAction)
    if main && held == nil {
      view?.asked(
        navigation, to: request.url, returns: navigationAction.navigationType == .backForward)
    }
    if navigationAction.shouldPerformDownload {
      let may = mayDownload(
        request.url, name: nil, by: source, resumable: canRepeat(request), main: main)
      return decisionHandler(may ? .download : .cancel)
    }
    guard mayShow(request.url, inFrame: navigationAction.targetFrame.map { !$0.isMainFrame } ?? false)
    else { return decisionHandler(.cancel) }
    asked = asked.suffix(mostAsked - 1) + [(request.url, main, source, canRepeat(request))]
    let asks = HeldNavigation(
      main: main, url: request.url, navigation: navigation, answer: decisionHandler)
    if main, pressed.navigation !== navigation {
      pressed = (navigation, press.counts(for: source))
    }
    if held != nil {
      held?.append(asks)
    } else {
      decisionHandler(navigationAction.targetFrame == nil || reaches(asks) ? .allow : .cancel)
    }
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
        resumable: ask?.resumable ?? false, main: main)
      return decisionHandler(may ? .download : .cancel)
    }
    decisionHandler(.allow)
  }

  func webView(
    _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
  ) { follow(download, main: navigationAction.targetFrame?.isMainFrame ?? false) }

  func webView(
    _ webView: WKWebView, navigationResponse: WKNavigationResponse,
    didBecome download: WKDownload
  ) { follow(download, main: navigationResponse.isForMainFrame) }
}
