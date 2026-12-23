import Cocoa
import WebKit

let browserWorld = WKContentWorld.world(name: "liquid")
private let inspectorDocked = "__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached"
let blankPage = "about:blank"
private let stoppedPage = "The page stopped working."
private let playsSound = "_isPlayingAudio"
private let muteSound: UInt = 1
private let ledFrom = "_kCFHTTPCookiePolicyPropertySiteForCookies"

func isWeb(_ url: URL) -> Bool {
  ["http", "https"].contains(url.scheme?.lowercased() ?? "") && url.host?.isEmpty == false
}

func mayShow(_ url: URL?, inFrame: Bool = false) -> Bool {
  guard let url else { return false }
  let address = url.absoluteString.lowercased()
  return isWeb(url) || address == blankPage || (inFrame && address == "about:srcdoc")
}

struct BrowserFailure: Equatable {
  let url: String?
  let code: Int
  let reason: String
  let reach: LoopbackReach?
}

struct BrowserStatus: Equatable {
  var url: String?
  var wished: String?
  var title: String?
  var loading: Bool
  var back: Bool
  var forward: Bool
  var finished = false
  var failure: BrowserFailure?
  var reach: LoopbackReach?
  var wishedReach: LoopbackReach?

  var arguments: [String: Any] {
    var told: [String: Any] = [
      "loading": loading, "back": back, "forward": forward, "finished": finished,
    ]
    told["url"] = url
    told["wished"] = wished
    told["title"] = title
    told["reach"] = reach?.arguments
    told["wishedReach"] = wishedReach?.arguments
    if let failure {
      told["code"] = failure.code
      told["reason"] = failure.reason
      told["failed"] = failure.url
      told["failedReach"] = failure.reach?.arguments
    }
    return told
  }
}

enum BrowserEvent: Equatable {
  case status(BrowserStatus)
  case message(String, String)
  case request(BrowserRequest, main: Bool)
  case audible(Bool)
  case closed
}

private final class PageMessages: NSObject, WKScriptMessageHandler {
  func userContentController(
    _ controller: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    guard let view = message.webView as? BrowserView else { return }
    if message.name == "press" { return view.guardian.press.landed(in: PageFrame(message.frameInfo)) }
    guard message.frameInfo.isMainFrame, let text = message.body as? String else { return }
    view.tell(.message(message.name, text))
  }
}

private let safariVersion =
  Bundle(path: "/Applications/Safari.app")?.infoDictionary?["CFBundleShortVersionString"]
  as? String ?? "\(ProcessInfo.processInfo.operatingSystemVersion.majorVersion).0"

final class BrowserView: WKWebView {
  let guardian: BrowserGuard
  private let events: (BrowserEvent) -> Void
  private var watched: [NSKeyValueObservation] = []
  private(set) var records: BrowserRecords
  var opens: ((BrowserPopup, WKWebViewConfiguration) -> BrowserView?)?

  static func configuration(store: WKWebsiteDataStore) -> WKWebViewConfiguration {
    let made = WKWebViewConfiguration()
    made.websiteDataStore = store
    made.applicationNameForUserAgent = "Version/\(safariVersion) Safari/605.1.15"
    made.preferences.javaScriptCanOpenWindowsAutomatically = false
    let content = made.userContentController
    let messages = PageMessages()
    for name in ["press", "keys", "pick"] {
      content.add(messages, contentWorld: browserWorld, name: name)
    }
    content.addUserScript(
      WKUserScript(
        source: pressScript, injectionTime: .atDocumentStart, forMainFrameOnly: false,
        in: browserWorld))
    return made
  }

  var zoom: CGFloat = 1 { didSet { fit() } }
  var layoutWidth: CGFloat? { didSet { fit() } }

  init(
    frame: NSRect = .zero, configuration: WKWebViewConfiguration, shown: String? = nil,
    sites: BrowserSites = BrowserSites(), events: @escaping (BrowserEvent) -> Void
  ) {
    self.events = events
    records = BrowserRecords(address: shown)
    guardian = BrowserGuard(sites) { events(.request($0, main: $1)) }
    super.init(frame: frame, configuration: configuration)
    guardian.watch(self)
    let changed = { [weak self] in
      guard let self else { return }
      self.tell(.status(self.status))
    }
    watched = [
      observe(\.url) { [weak self] _, _ in
        guard let self else { return }
        var now = self.status
        now.loading = now.loading || self.isLoading
        self.tell(.status(now))
      }, observe(\.title) { _, _ in changed() },
      observe(\.isLoading) { [weak self] _, _ in self?.restSoon() },
      observe(\.canGoBack) { _, _ in changed() }, observe(\.canGoForward) { _, _ in changed() },
    ]
    if reportsSound { addObserver(self, forKeyPath: playsSound, options: .new, context: nil) }
  }

  deinit { if reportsSound { removeObserver(self, forKeyPath: playsSound) } }

  private var reportsSound: Bool { responds(to: Selector((playsSound))) }

  override func observeValue(
    forKeyPath path: String?, of object: Any?, change: [NSKeyValueChangeKey: Any]?,
    context: UnsafeMutableRawPointer?
  ) {
    guard path == playsSound else {
      return super.observeValue(forKeyPath: path, of: object, change: change, context: context)
    }
    tell(.audible(change?[.newKey] as? Bool == true))
  }

  func mute(_ on: Bool) -> Bool {
    let mute = Selector(("_setPageMuted:"))
    guard responds(to: mute), let method = method(for: mute) else { return false }
    typealias Mute = @convention(c) (AnyObject, Selector, UInt) -> Void
    unsafeBitCast(method, to: Mute.self)(self, mute, on ? muteSound : 0)
    return true
  }

  required init?(coder: NSCoder) { nil }

  override func setFrameSize(_ size: NSSize) {
    super.setFrameSize(size)
    fit()
  }

  var layoutSize: NSSize {
    let scale = layoutWidth.map { frame.width > 0 ? frame.width / $0 : 1 } ?? 1
    return NSSize(width: frame.width / scale, height: frame.height / scale)
  }

  private func fit() {
    guard frame.width > 0 else { return }
    let fitted = zoom * (layoutWidth.map { frame.width / $0 } ?? 1)
    if abs(fitted - pageZoom) > 0.0001 { pageZoom = fitted }
  }

  private var status: BrowserStatus {
    let address = address
    let wished = records.wished(over: address)
    return BrowserStatus(
      url: address, wished: wished?.address, title: title, loading: records.loading,
      back: canGoBack, forward: canGoForward, reach: records.limited ? records.reach : nil,
      wishedReach: records.limited ? wished.map(records.reach) : nil)
  }

  var address: String? { committedAddress ?? records.committed.address }

  private var committedAddress: String? {
    guard responds(to: Selector(("_committedURL"))) else { return nil }
    let url = (value(forKey: "_committedURL") as? URL)?.absoluteString ?? ""
    return url.isEmpty ? nil : url
  }

  func limit(_ reach: LoopbackReach) {
    records.limit(reach)
    tell(.status(status))
  }

  private func entry(at address: String?) -> WKBackForwardListItem? {
    backForwardList.currentItem.flatMap { $0.url.absoluteString == address ? $0 : nil }
  }

  func asked(_ navigation: AnyObject?, to url: URL?, returns: Bool = false) {
    let address = url?.absoluteString
    records.ask(navigation, to: address, entry: entry(at: address), returns: returns)
  }

  private func reach(to url: URL, by asker: BrowserRecord.Asker) -> LoopbackReach? {
    asker == .person || !records.limited ? LoopbackReach(to: url) : nil
  }

  @discardableResult
  func lead(to url: URL, by asker: BrowserRecord.Asker, from site: URL? = nil) -> WKNavigation? {
    let request = NSMutableURLRequest(url: url)
    if let site { URLProtocol.setProperty(site, forKey: ledFrom, in: request) }
    let started = load(request as URLRequest)
    if let started {
      records.call(started, by: asker, to: url.absoluteString, reach: reach(to: url, by: asker))
    }
    tell(.status(status))
    return started
  }

  func waits(_ navigation: AnyObject?, at url: URL) {
    records.wait(navigation, at: url.absoluteString)
    tell(.status(status))
  }

  func goesOn(_ navigation: AnyObject?) { records.goOn(navigation) }

  func settle(_ navigation: AnyObject?) { _ = records.end(navigation) }

  func declined(_ navigation: AnyObject?) {
    _ = records.end(navigation)
    tell(.status(status))
    if address == blankPage { tell(.closed) }
  }

  func show(_ url: URL, by asker: BrowserRecord.Asker, guessed: Bool = false) {
    guardian.dialogs.end()
    guardian.encryption.leaves(by: asker)
    if asker == .person {
      if let held = guardian.heldNavigation(to: url) {
        records.call(held.navigation, by: .person, to: url.absoluteString, reach: reach(to: url, by: asker))
        guardian.letGo()
        return tell(.status(status))
      }
      guardian.letGo(false)
    } else if guardian.holds {
      guardian.letGo()
      return tell(.status(status))
    }
    let plain = guessed ? guardian.encryption.guessesPlain(url) : nil
    let started = lead(to: plain ?? url, by: asker)
    guardian.encryption.opens(started)
    if guessed, plain == nil { guardian.encryption.guess(url, by: started) }
  }

  func renew(_ reload: () -> WKNavigation?) {
    guardian.dialogs.end()
    guardian.encryption.leaves(by: .person)
    guard let started = reload() else { return }
    records.call(started, by: .person, to: address)
    tell(.status(status))
  }

  func go(to item: WKBackForwardListItem?) {
    guard let item else { return }
    guardian.dialogs.end()
    guardian.encryption.leaves(by: .person)
    guard let started = go(to: item) else { return }
    records.call(
      started, by: .person, to: item.url.absoluteString,
      reach: records.reach(ofEntry: item))
    tell(.status(status))
  }

  func open(_ popup: BrowserPopup, with configuration: WKWebViewConfiguration) -> BrowserView? {
    opens?(popup, configuration)
  }

  func committed(_ navigation: WKNavigation?) {
    let address = committedAddress ?? url?.absoluteString
    let leaves = guardian.leaves(by: navigation)
    if records.commit(navigation, to: address, entry: entry(at: address), leaves: leaves) {
      guardian.dialogs.forgive()
      guardian.encryption.forgive()
    }
    tell(.status(status))
  }

  func moved() {
    let address = committedAddress ?? url?.absoluteString
    records.move(to: address, entry: entry(at: address))
    tell(.status(status))
    restSoon()
  }

  func tell(_ event: BrowserEvent) { events(event) }

  func started(_ navigation: WKNavigation?) {
    records.start(navigation, leaves: guardian.leaves(by: navigation))
    guardian.encryption.started(navigation)
    tell(.status(status))
  }

  func stop() {
    guardian.dialogs.end()
    guardian.encryption.leaves(by: .page)
    records.stop()
    stopLoading()
    tell(.status(status))
  }

  private func restSoon() {
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.isLoading, self.records.loading else { return }
      self.records.rest()
      self.tell(.status(self.status))
    }
  }

  func finished(_ navigation: WKNavigation?) {
    if records.end(navigation) != nil { ended() }
  }

  private func ended(_ failure: BrowserFailure? = nil) {
    var now = status
    now.finished = true
    now.failure = failure
    tell(.status(now))
  }

  func failed(_ error: Error, of navigation: WKNavigation?) {
    if let record = records.end(navigation) { failed(error, reach: records.reach(of: record)) }
  }

  private func failed(_ error: Error, reach: LoopbackReach) {
    let error = error as NSError
    ended(
      BrowserFailure(
        url: (error.userInfo[NSURLErrorFailingURLErrorKey] as? URL)?.absoluteString,
        code: error.code, reason: error.localizedDescription,
        reach: records.limited ? reach : nil))
  }

  func crashed() {
    guardian.dialogs.end()
    guardian.encryption.leaves(by: .page)
    records.stop()
    failed(
      NSError(
        domain: WKErrorDomain, code: WKError.webContentProcessTerminated.rawValue,
        userInfo: [NSLocalizedDescriptionKey: stoppedPage]), reach: records.reach)
  }

  func run(_ script: String, done: @escaping (Result<Any?, Error>) -> Void) {
    evaluateJavaScript(script, in: nil, in: browserWorld) { result in
      switch result {
      case .success(let value): done(.success(value is NSNull ? nil : value))
      case .failure(let error as WKError) where error.code == .javaScriptResultTypeIsUnsupported:
        done(.success(nil))
      case .failure(let error): done(.failure(error))
      }
    }
  }

  func picture(of crop: CGRect?, done: @escaping (Data?, String?) -> Void) {
    let configuration = WKSnapshotConfiguration()
    if let crop {
      let visible = crop.applying(CGAffineTransform(scaleX: pageZoom, y: pageZoom))
        .intersection(bounds)
      guard !visible.isNull, !visible.isEmpty else {
        return done(nil, "The marked area is not on screen.")
      }
      configuration.rect = visible
    }
    takeSnapshot(with: configuration) { image, error in
      guard let png = image.flatMap(pngOnWhite) else {
        return done(nil, error?.localizedDescription ?? "WebKit returned no picture.")
      }
      done(png, nil)
    }
  }

  func inspect() -> Bool {
    if #available(macOS 13.3, *) { isInspectable = true }
    let inspector = Selector(("_inspector"))
    let extras = Selector(("_setDeveloperExtrasEnabled:"))
    guard responds(to: inspector), configuration.preferences.responds(to: extras) else {
      return false
    }
    configuration.preferences.setValue(true, forKey: "developerExtrasEnabled")
    let show = Selector(("show"))
    guard let shown = value(forKey: "_inspector") as? NSObject, shown.responds(to: show) else {
      return false
    }
    UserDefaults.standard.set(false, forKey: inspectorDocked)
    shown.perform(show)
    return true
  }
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

private func pngOnWhite(_ image: NSImage) -> Data? {
  guard let picture = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
    let space = CGColorSpace(name: CGColorSpace.sRGB),
    let context = CGContext(
      data: nil, width: picture.width, height: picture.height, bitsPerComponent: 8,
      bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
  else { return nil }
  let frame = CGRect(x: 0, y: 0, width: picture.width, height: picture.height)
  context.setFillColor(.white)
  context.fill(frame)
  context.draw(picture, in: frame)
  guard let flat = context.makeImage() else { return nil }
  return NSBitmapImageRep(cgImage: flat).representation(using: .png, properties: [:])
}
