import Cocoa
import FlutterMacOS
import WebKit

let webStorePrefix = "6C697175-6964-7765"
private let escape: UInt16 = 53
private let enter: UInt16 = 36
private let mostWindows = 3
private let mostHost = 40
private let leftToOthers = [NSURLErrorCancelled, 102]

func isWebStore(_ name: String) -> Bool { name.uppercased().hasPrefix(webStorePrefix) }

func shownHost(_ host: String) -> String {
  host.count > mostHost ? "…" + host.suffix(mostHost - 1) : host
}

func letMouseThroughDropTarget() {
  guard let layer = NSClassFromString("desktop_drop.DropTarget") else { return }
  let nobody: @convention(block) (NSView, NSPoint) -> NSView? = { _, _ in nil }
  class_addMethod(
    layer, #selector(NSView.hitTest), imp_implementationWithBlock(nobody), "@@:{CGPoint=dd}")
}

typealias WebTell = (_ what: String, _ with: [String: Any], _ answer: ((Any?) -> Void)?) -> Void

final class WebEmbeds: NSObject, FlutterPlatformViewFactory {
  private let send: WebTell
  private var embeds: [Int64: WebEmbed] = [:]
  private var popups: [NSWindow] = []
  private var rules: WKContentRuleList?
  private var mostMemory: UInt64 = 2 << 30
  private var watch: Timer?

  init(tell: @escaping WebTell) { send = tell }

  static func attach(to registrar: FlutterPluginRegistrar) {
    letMouseThroughDropTarget()
    let channel = FlutterMethodChannel(name: "liquid/web", binaryMessenger: registrar.messenger)
    let embeds = WebEmbeds { channel.invokeMethod($0, arguments: $1, result: $2) }
    channel.setMethodCallHandler { call, result in
      embeds.call(call.method, call.arguments as? [String: Any] ?? [:]) {
        let code = call.method == "open" ? "unavailable" : "web"
        result($0.map { FlutterError(code: code, message: $0, details: nil) })
      }
    }
    registrar.register(embeds, withId: "liquid/web")
  }

  func createArgsCodec() -> (FlutterMessageCodec & NSObjectProtocol)? {
    FlutterStandardMessageCodec.sharedInstance()
  }

  func create(withViewIdentifier viewId: Int64, arguments args: Any?) -> NSView {
    WebArea((args as? Int64).flatMap { embeds[$0] })
  }

  func embed(_ id: Int64) -> WebEmbed? { embeds[id] }

  func windows(of id: Int64) -> [NSWindow] {
    popups.filter { ($0.contentView as? WebEmbed)?.id == id }
  }

  func limitMemory(to bytes: UInt64) { mostMemory = bytes }

  func call(_ method: String, _ args: [String: Any], done: @escaping (String?) -> Void) {
    guard #available(macOS 14, *) else { return done("Web pages need macOS 14 or later.") }
    if method == "clear" || method == "open" || method == "remove" {
      guard let name = args["store"] as? String, isWebStore(name), let id = UUID(uuidString: name)
      else { return done("The Workspace has no store.") }
      if method == "remove" {
        Task { @MainActor in
          for attempt in 0...30 {
            do {
              try await WKWebsiteDataStore.remove(forIdentifier: id)
              return done(nil)
            } catch {
              if !(await WKWebsiteDataStore.allDataStoreIdentifiers).contains(id) { return done(nil) }
              if attempt == 30 { return done(error.localizedDescription) }
              try? await Task.sleep(nanoseconds: 200_000_000)
            }
          }
        }
        return
      }
      let store = WKWebsiteDataStore(forIdentifier: id)
      if method == "open" { return open(args["id"] as? Int64, in: store, done: done) }
      return store.removeData(
        ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast
      ) { done(nil) }
    }
    guard let id = args["id"] as? Int64, let embed = embeds[id] else { return done(nil) }
    switch method {
    case "load":
      if let url = (args["url"] as? String).flatMap(URL.init(string:)) {
        embed.load(URLRequest(url: url))
      }
    case "back": embed.goBack()
    case "reload": embed.reload()
    case "focus": embed.window?.makeFirstResponder(embed)
    case "close":
      windows(of: id).forEach { $0.close() }
      embeds[id] = nil
      end(embed)
    default: break
    }
    done(nil)
  }

  private func open(
    _ id: Int64?, in store: WKWebsiteDataStore, done: @escaping (String?) -> Void
  ) {
    guard let id else { return done("The page has no name.") }
    guard let rules else {
      guard let url = Bundle.main.url(forResource: "web", withExtension: "json"),
        let ownNetworkRules = try? String(contentsOf: url, encoding: .utf8)
      else { return done("WebKit has no rules.") }
      return WKContentRuleListStore.default().compileContentRuleList(
        forIdentifier: "web", encodedContentRuleList: ownNetworkRules
      ) { [self] made, error in
        rules = made
        made == nil
          ? done(error?.localizedDescription ?? "WebKit has no rules.")
          : open(id, in: store, done: done)
      }
    }
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = store
    configuration.applicationNameForUserAgent = "Version/26.0 Safari/605.1.15"
    configuration.mediaTypesRequiringUserActionForPlayback = .all
    configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
    configuration.userContentController.add(rules)
    embeds[id] = WebEmbed(id, configuration, of: self)
    if watch == nil {
      let timer = Timer(timeInterval: 0.1, repeats: true) { [weak self] _ in self?.endTooLarge() }
      RunLoop.main.add(timer, forMode: .common)
      watch = timer
    }
    done(nil)
  }

  private var all: [WebEmbed] { embeds.values + popups.compactMap { $0.contentView as? WebEmbed } }

  private func end(_ embed: WebEmbed) {
    embed.navigationDelegate = nil
    embed.uiDelegate = nil
    embed.watched = []
    embed.handBack()
    embed.removeFromSuperview()
    endPage(embed) { [weak self] in self?.all ?? [] }
    if embeds.isEmpty {
      watch?.invalidate()
      watch = nil
    }
  }

  private func endTooLarge() {
    for embed in all {
      guard let process = pageProcessIdentifier(of: embed) else { continue }
      var usage = rusage_info_v4()
      let read = withUnsafeMutablePointer(to: &usage) {
        $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
          proc_pid_rusage(process, RUSAGE_INFO_V4, $0)
        }
      }
      guard read == 0, usage.ri_phys_footprint > mostMemory else { continue }
      embed.why = "memory"
      kill(process, SIGKILL)
    }
  }

  fileprivate func tell(
    _ what: String, _ embed: WebEmbed, _ with: [String: Any] = [:], answer: ((Any?) -> Void)? = nil
  ) {
    send(what, with.merging(["id": embed.id]) { $1 }, answer)
  }

  fileprivate func may(
    _ url: URL, main: Bool, pressed: Bool, _ embed: WebEmbed, then: @escaping (Bool) -> Void
  ) {
    send("may", ["id": embed.id, "url": url.absoluteString, "main": main, "pressed": pressed]) {
      then($0 as? Bool == true)
    }
  }

  fileprivate func popup(
    _ configuration: WKWebViewConfiguration, _ features: WKWindowFeatures, from opener: WebEmbed,
    by host: String
  ) -> WebEmbed? {
    guard windows(of: opener.id).count < mostWindows else { return nil }
    let embed = WebEmbed(opener.id, configuration, of: self)
    let screen = (opener.window?.screen ?? NSScreen.main)?.visibleFrame ?? .infinite
    let size = NSSize(
      width: min(max(features.width?.doubleValue ?? 500, 420), screen.width),
      height: min(max(features.height?.doubleValue ?? 600, 300), screen.height - 40))
    let window = WebWindow(
      contentRect: NSRect(origin: .zero, size: size),
      styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
    window.contentMinSize = NSSize(width: 420, height: 200)
    window.isReleasedWhenClosed = false
    window.title = host.isEmpty ? "Unknown website" : shownHost(host)
    window.contentView = embed
    window.delegate = self
    popups.append(window)
    if let main = NSApp.mainWindow {
      let frame = main.frame
      window.setFrameOrigin(
        NSPoint(x: frame.midX - window.frame.width / 2, y: frame.midY - window.frame.height / 2))
      main.addChildWindow(window, ordered: .above)
    }
    window.makeKeyAndOrderFront(nil)
    window.makeFirstResponder(embed)
    return embed
  }
}

extension WebEmbeds: NSWindowDelegate {
  func windowWillClose(_ notification: Notification) {
    guard let window = notification.object as? NSWindow,
      let embed = window.contentView as? WebEmbed
    else { return }
    window.parent?.removeChildWindow(window)
    popups.removeAll { $0 === window }
    window.contentView = nil
    end(embed)
  }
}

private final class WebWindow: NSPanel {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    let command = event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command
    guard command, event.charactersIgnoringModifiers == "w" else {
      return super.performKeyEquivalent(with: event)
    }
    close()
    return true
  }
}

final class WebArea: NSView {
  private weak var embed: WebEmbed?

  init(_ embed: WebEmbed?) {
    self.embed = embed
    super.init(frame: embed?.frame ?? .zero)
    guard let embed else { return }
    embed.frame = bounds
    embed.autoresizingMask = [.width, .height]
    addSubview(embed)
  }

  required init?(coder: NSCoder) { nil }

  static func pages(in window: NSWindow) -> [NSView] {
    shown.allObjects.filter { $0.window == window }.compactMap(\.embed)
  }

  private static let shown = NSHashTable<WebArea>.weakObjects()

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    Self.shown.add(self)
    embed?.setAccessibilityParent(window)
  }

  override func accessibilityChildren() -> [Any]? { [] }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    guard let embed, let window,
      (window.firstResponder as? NSView)?.isDescendant(of: embed) == true
    else { return super.performKeyEquivalent(with: event) }
    let flags = event.modifierFlags.intersection([.command, .control, .option, .shift])
    let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
    let ours =
      flags == .command && ["q", "w", "t"].contains(key)
      || flags == [.command, .shift] && key == "t"
    if ours, NSApp.mainMenu?.performKeyEquivalent(with: event) == true { return true }
    let tabs = event.keyCode == 48 && flags.subtracting(.shift) == .control
    if tabs || (flags == .command && key == "k") {
      embed.handBack()
      window.firstResponder?.keyDown(with: event)
      return true
    }
    return super.performKeyEquivalent(with: event)
  }

  override func keyDown(with event: NSEvent) {
    guard event.keyCode == escape, let embed else { return super.keyDown(with: event) }
    embed.leave()
  }
}

final class WebEmbed: WKWebView {
  let id: Int64
  fileprivate var why = "crash"
  private weak var owner: WebEmbeds?
  private var escaped = -TimeInterval.infinity
  private var pressed = -TimeInterval.infinity
  private var interacted = false
  fileprivate var watched: [NSKeyValueObservation] = []

  fileprivate init(_ id: Int64, _ configuration: WKWebViewConfiguration, of owner: WebEmbeds) {
    self.id = id
    self.owner = owner
    super.init(frame: .zero, configuration: configuration)
    navigationDelegate = self
    uiDelegate = self
    watched = [
      observe(\.canGoBack) { view, _ in view.tellPlace() },
      observe(\.url) { view, _ in view.tellPlace() },
      observe(\.title) { view, _ in view.tellPlace() },
    ]
  }

  required init?(coder: NSCoder) { nil }

  private var host: String?
  fileprivate var name: String { shownHost(host ?? "") }

  private var popup: NSWindow? { window?.contentView == self ? window as? WebWindow : nil }

  private func tellPlace(_ committed: URL? = nil) {
    guard let url = committed ?? backForwardList.currentItem?.url, url.host == host else { return }
    if let popup {
      if url.host != nil { popup.title = name }
      popup.subtitle = title ?? ""
    } else {
      owner?.tell("at", self, [
        "url": url.absoluteString, "back": canGoBack, "committed": committed != nil,
      ])
    }
  }

  fileprivate func handBack() {
    guard (window?.firstResponder as? NSView)?.isDescendant(of: self) == true else { return }
    let around = sequence(first: superview, next: { $0?.superview })
    window?.makeFirstResponder(around.first { $0?.acceptsFirstResponder == true } ?? nil)
  }

  fileprivate func leave() {
    escaped = -.infinity
    handBack()
    owner?.tell("left", self)
  }

  override func mouseDown(with event: NSEvent) {
    interacted = true
    pressed = event.timestamp
    super.mouseDown(with: event)
  }

  override func keyDown(with event: NSEvent) {
    if !event.isARepeat { interacted = true }
    if event.keyCode == enter { pressed = event.timestamp }
    guard event.keyCode == escape, popup == nil else { return super.keyDown(with: event) }
    if event.timestamp - escaped < 1 { return leave() }
    escaped = event.timestamp
    super.keyDown(with: event)
  }

  override func becomeFirstResponder() -> Bool {
    if popup == nil { owner?.tell("entered", self) }
    return super.becomeFirstResponder()
  }

  override func scrollWheel(with event: NSEvent) {
    let inside = (window?.firstResponder as? NSView)?.isDescendant(of: self) == true
    inside ? super.scrollWheel(with: event) : superview?.scrollWheel(with: event)
  }
}

extension WebEmbed: WKNavigationDelegate, WKUIDelegate {
  func webView(
    _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
    decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
  ) {
    guard let url = action.request.url else { return decisionHandler(.cancel) }
    if action.shouldPerformDownload {
      refusedDownload(url, name: url.lastPathComponent)
      return decisionHandler(.cancel)
    }
    guard let frame = action.targetFrame else { return decisionHandler(.allow) }
    if url.scheme == "mailto", ProcessInfo.processInfo.systemUptime - pressed < 2 {
      pressed = -.infinity
      owner?.tell("out", self, ["url": url.absoluteString])
    }
    guard ["http", "https"].contains(url.scheme) else {
      let empty =
        !frame.isMainFrame
        || (popup != nil && name.isEmpty && url.absoluteString == "about:blank")
      return decisionHandler(
        empty && ["about", "blob", "data"].contains(url.scheme) ? .allow : .cancel)
    }
    owner?.may(
      url, main: frame.isMainFrame && popup == nil, pressed: action.navigationType == .linkActivated,
      self
    ) { [self] may in
      decisionHandler(may ? .allow : .cancel)
      if !may, frame.isMainFrame, name.isEmpty { popup?.close() }
    }
  }

  func webView(
    _ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
    decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
  ) {
    let answer = response.response
    let kept = (answer as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition")
    guard !response.canShowMIMEType || kept?.lowercased().hasPrefix("attachment") == true else {
      return decisionHandler(.allow)
    }
    refusedDownload(answer.url, name: answer.suggestedFilename ?? "")
    decisionHandler(.cancel)
  }

  private func refusedDownload(_ url: URL?, name: @autoclosure () -> String) {
    let local = url?.scheme == "blob" || url?.scheme == "data"
    let page = local ? backForwardList.currentItem?.url : url
    owner?.tell("out", self, [
      "url": page?.absoluteString ?? "", "file": local ? "Download" : name(),
    ])
  }

  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    host = webView.url?.host
    tellPlace(webView.url)
  }

  func webView(
    _ webView: WKWebView, didReceive challenge: URLAuthenticationChallenge,
    completionHandler: @escaping @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
  ) {
    let trust = challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust
    completionHandler(trust ? .performDefaultHandling : .rejectProtectionSpace, nil)
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: Error
  ) {
    let error = error as NSError
    if leftToOthers.contains(error.code) { return }
    if let popup { return popup.subtitle = error.localizedDescription }
    let offline = error.domain == NSURLErrorDomain && [
      NSURLErrorTimedOut, NSURLErrorCannotFindHost, NSURLErrorCannotConnectToHost,
      NSURLErrorNetworkConnectionLost, NSURLErrorDNSLookupFailed, NSURLErrorNotConnectedToInternet,
    ].contains(error.code)
    owner?.tell(offline ? "offline" : "gone", self, ["why": error.localizedDescription])
  }

  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
    if let popup { return popup.close() }
    owner?.tell("gone", self, ["why": why])
  }

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for action: WKNavigationAction, windowFeatures features: WKWindowFeatures
  ) -> WKWebView? {
    if features.width != nil || features.height != nil {
      return owner?.popup(
        configuration, features, from: self, by: action.sourceFrame.securityOrigin.host)
    }
    owner?.tell("out", self, ["url": action.request.url?.absoluteString ?? ""])
    return nil
  }

  func webViewDidClose(_ webView: WKWebView) { popup?.close() }

  func webView(
    _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
    initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
    decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void
  ) { decisionHandler(.deny) }

  private func question(
    _ kind: String, _ message: String, _ frame: WKFrameInfo, before: String? = nil,
    answer: @escaping (String?) -> Void
  ) {
    guard let owner, popup == nil, frame.isMainFrame, let host, !host.isEmpty else {
      return answer(nil)
    }
    let pressed = interacted
    interacted = false
    handBack()
    owner.tell("dialog", self, [
      "kind": kind, "message": String(decoding: message.utf16.prefix(4096), as: UTF16.self),
      "before": String(decoding: (before ?? "").utf16.prefix(4096), as: UTF16.self),
      "pressed": pressed,
    ]) { answer($0 as? String) }
  }

  func webView(
    _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void
  ) {
    question("alert", message, frame) { _ in completionHandler() }
  }

  func webView(
    _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void
  ) {
    question("confirm", message, frame) { completionHandler($0 != nil) }
  }

  func webView(
    _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
    defaultText: String?, initiatedByFrame frame: WKFrameInfo,
    completionHandler: @escaping @MainActor (String?) -> Void
  ) {
    question("prompt", prompt, frame, before: defaultText) { completionHandler($0) }
  }

  func webView(
    _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
    initiatedByFrame frame: WKFrameInfo,
    completionHandler: @escaping @MainActor ([URL]?) -> Void
  ) {
    let panel = NSOpenPanel()
    panel.message = "\(shownHost(frame.securityOrigin.host)) gets what you choose."
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection
    panel.canChooseDirectories = parameters.allowsDirectories
    panel.begin { completionHandler($0 == .OK ? panel.urls : nil) }
  }
}
