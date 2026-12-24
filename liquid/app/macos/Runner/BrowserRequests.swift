import Cocoa
import WebKit

let browserDownloadLimit: Int64 = 1 << 30
private let pressCounts: TimeInterval = 5
private let menuPressCounts: TimeInterval = 60
private let hostInPrompt = 60

private let mostAsked = 32
private let plainFile = "It comes from an unencrypted address."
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
  guard let host = plainHost(url) else { return false }
  if host == "localhost" || host.hasSuffix(".localhost") { return true }
  guard let address = numericHost(host) else { return false }
  let empty = address.dropLast().allSatisfy { $0 == 0 }
  if address.count == 4 { return address[0] == 127 || (empty && address[3] == 0) }
  return empty && address[15] <= 1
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

typealias MayFetch = (URL, @escaping (Bool) -> Void) -> Void

final class BrowserDownload: NSObject, WKDownloadDelegate {
  private let report: (BrowserRequest) -> Void
  private let ended: (BrowserDownload) -> Void
  private let mayFetch: MayFetch
  private let limit: Int64
  private var file: URL?
  private var name = "download"
  private var size: NSKeyValueObservation?
  private var over = false
  private weak var download: WKDownload?

  init(
    limit: Int64 = browserDownloadLimit,
    mayFetch: @escaping MayFetch = { $1(true) },
    report: @escaping (BrowserRequest) -> Void,
    ended: @escaping (BrowserDownload) -> Void
  ) {
    self.limit = limit
    self.mayFetch = mayFetch
    self.report = report
    self.ended = ended
  }

  func follow(_ download: WKDownload) {
    download.delegate = self
    self.download = download
    size = download.progress.observe(\.completedUnitCount) { [weak self] now, _ in
      guard let self, now.completedUnitCount > self.limit else { return }
      DispatchQueue.main.async { self.refuse(self.tooLarge) }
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

  func download(
    _ download: WKDownload, willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    decisionHandler: @escaping @MainActor (WKDownload.RedirectPolicy) -> Void
  ) {
    guard let url = request.url else { return decisionHandler(.cancel) }
    if name == "download", !url.lastPathComponent.isEmpty { name = url.lastPathComponent }
    mayFetch(url) { [self] may in
      decisionHandler(may ? .allow : .cancel)
      if !may { refuse(plainFile) }
    }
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

  private func refuse(_ message: String) {
    guard !over else { return }
    drop()
    tell(message)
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

  func follow(
    _ download: WKDownload, mayFetch: @escaping MayFetch,
    report: @escaping (BrowserRequest) -> Void
  ) {
    let following = BrowserDownload(mayFetch: mayFetch, report: report) { [weak self] in
      self?.running.remove($0)
    }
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

private func ownNavigation(of response: WKNavigationResponse) -> AnyObject? {
  guard response.responds(to: Selector(("_navigation"))) else { return nil }
  return response.value(forKey: "_navigation") as AnyObject?
}

final class BrowserGuard: NSObject, WKUIDelegate, WKNavigationDelegate {
  let press = PersonPress()
  let dialogs: PageDialogs
  let encryption: PageEncryption
  private var pressed: (navigation: AnyObject?, leaves: Bool) = (nil, false)
  private weak var view: BrowserView?
  private let report: (BrowserRequest, _ main: Bool) -> Void
  private var monitor: Any?
  private var asked: [(url: URL?, main: Bool, frame: PageFrame?, resumable: Bool)] = []
  private var explained = false
  private var first: URL?
  private(set) var held: [HeldNavigation]?
  private var refused: Set<Bool> = []

  init(_ sites: BrowserSites, report: @escaping (BrowserRequest, _ main: Bool) -> Void) {
    self.report = report
    dialogs = PageDialogs()
    encryption = PageEncryption(sites, asking: dialogs, press: press)
  }

  func watch(_ view: BrowserView) {
    self.view = view
    encryption.view = view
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
    encryption.mayFetch(url) { [weak self] may in
      guard may else { return }
      self?.view?.startDownload(using: URLRequest(url: url)) { self?.follow($0, main: false) }
    }
  }

  private func follow(_ download: WKDownload, main: Bool) {
    browserDownloads.follow(download, mayFetch: encryption.mayFetch) { [report] in
      report($0, main)
    }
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
    encryption.shown(committed)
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
  ) { if !encryption.failed(error, by: failed) { view?.failed(error, of: failed) } }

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
    preferences: WKWebpagePreferences,
    decisionHandler: @escaping @MainActor (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
  ) {
    let decide = { (policy: WKNavigationActionPolicy) in decisionHandler(policy, preferences) }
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
      guard may, let url = request.url else { return decide(.cancel) }
      return encryption.mayFetch(url) { decide($0 ? .download : .cancel) }
    }
    guard mayShow(request.url, inFrame: navigationAction.targetFrame.map { !$0.isMainFrame } ?? false)
    else { return decide(.cancel) }
    asked = asked.suffix(mostAsked - 1) + [(request.url, main, source, canRepeat(request))]
    let asks = HeldNavigation(
      main: main, url: request.url, navigation: navigation,
      answer: { [weak self] policy in
        guard main, policy == .allow, let self else { return decide(policy) }
        self.encryption.decide(
          request, by: navigation, from: source,
          returns: navigationAction.navigationType == .backForward,
          pressed: self.leaves(by: navigation)
        ) { way in
          if #available(macOS 15.2, *) {
            preferences.preferredHTTPSNavigationPolicy =
              way == .upgrade ? .errorOnFailure : .keepAsRequested
          }
          decide(way == .cancel ? .cancel : .allow)
        }
      })
    if main, pressed.navigation !== navigation {
      pressed = (navigation, press.counts(for: source))
    }
    if held != nil {
      held?.append(asks)
    } else {
      asks.answer(navigationAction.targetFrame == nil || reaches(asks) ? .allow : .cancel)
    }
  }

  func webView(
    _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
    decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
  ) {
    guard navigationResponse.isForMainFrame, let url = navigationResponse.response.url else {
      return receive(navigationResponse, decisionHandler)
    }
    let navigation = ownNavigation(of: navigationResponse) ?? view?.records.navigation
    encryption.mayShow(url, by: navigation) { [weak self] may in
      guard may, let self else { return decisionHandler(.cancel) }
      self.receive(navigationResponse, decisionHandler)
    }
  }

  private func receive(
    _ navigationResponse: WKNavigationResponse,
    _ answer: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
  ) {
    let response = navigationResponse.response
    guard !navigationResponse.canShowMIMEType || isAttachment(response) else { return answer(.allow) }
    let main = navigationResponse.isForMainFrame
    let ask =
      asked.last { $0.url == response.url && $0.main == main }
      ?? asked.last { main && $0.main }
    let may = mayDownload(
      response.url, name: response.suggestedFilename, by: ask?.frame,
      resumable: ask?.resumable ?? false, main: main)
    answer(may ? .download : .cancel)
  }

  func webView(
    _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
  ) { follow(download, main: navigationAction.targetFrame?.isMainFrame ?? false) }

  func webView(
    _ webView: WKWebView, navigationResponse: WKNavigationResponse,
    didBecome download: WKDownload
  ) { follow(download, main: navigationResponse.isForMainFrame) }
}
