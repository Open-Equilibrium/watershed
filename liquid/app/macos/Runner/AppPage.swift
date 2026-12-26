import Cocoa
import CryptoKit
import FlutterMacOS
import WebKit

let runsTrial = ProcessInfo.processInfo.environment["LIQUID_TRIAL"] != nil

private let sealedWorld = WKContentWorld.world(name: "liquid")
private let inPage = ProcessInfo.processInfo.environment["LIQUID_TRIAL_WORLD"] == "page"
private let messages = "liquid"
private let walls = ProcessInfo.processInfo.environment["LIQUID_TRIAL_WALLS"] ?? ""
private let nothing =
  "[" + ["https?", "wss?", "ftp", "file"].map { "{\"trigger\":{\"url-filter\":\"^\($0):\"},\"action\":{\"type\":\"block\"}}" }
  .joined(separator: ",") + "]"
private let policy =
  ProcessInfo.processInfo.environment["LIQUID_TRIAL_OPEN"] != nil
  ? ""
  : "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'none'; img-src blob: data:; font-src blob: data:; base-uri 'none'; form-action 'none'\">"

final class AppPage: WKWebView, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate {
  static let store = WKWebsiteDataStore.nonPersistent()
  private static weak var first: AppPage?
  private let tell: ([String: Any]) -> Void
  private var areas: [CGRect] = []
  private var editing = false
  private var loaded = false
  private(set) var refused: [String] = []
  var flutter: () -> FlutterViewController?
  weak var parking: NSView?
  private var wide = NSSize(width: 760, height: 400)

  init(
    script: String, flutter: @escaping () -> FlutterViewController?,
    tell: @escaping ([String: Any]) -> Void
  ) {
    self.tell = tell
    self.flutter = flutter
    let settings = WKWebViewConfiguration()
    settings.websiteDataStore = Self.store
    settings.defaultWebpagePreferences.allowsContentJavaScript = inPage
    settings.preferences.javaScriptCanOpenWindowsAutomatically = false
    if #available(macOS 12.3, *) { settings.preferences.isElementFullscreenEnabled = false }
    settings.mediaTypesRequiringUserActionForPlayback = .all
    settings.allowsAirPlayForMediaPlayback = false
    if walls.contains("lockdown"), #available(macOS 13.0, *) {
      settings.defaultWebpagePreferences.isLockdownModeEnabled = true
    }
    let peers = Selector(("_setPeerConnectionEnabled:"))
    if walls.contains("peers"), let method = settings.preferences.method(for: peers),
      settings.preferences.responds(to: peers)
    {
      typealias Set = @convention(c) (AnyObject, Selector, Bool) -> Void
      unsafeBitCast(method, to: Set.self)(settings.preferences, peers, false)
    }
    let near = Selector(("_setRelatedWebView:"))
    if walls.contains("shared"), let first = Self.first, settings.responds(to: near) {
      settings.perform(near, with: first)
    }
    super.init(frame: .zero, configuration: settings)
    if Self.first == nil { Self.first = self }
    let world = inPage ? WKContentWorld.page : sealedWorld
    settings.userContentController.add(self, contentWorld: world, name: messages)
    let start =
      "\(script)\nconst surface = appSurface(value => webkit.messageHandlers.liquid.postMessage(value));globalThis.surface = surface;"
    settings.userContentController.addUserScript(
      WKUserScript(source: start, injectionTime: .atDocumentEnd, forMainFrameOnly: true, in: world))
    navigationDelegate = self
    uiDelegate = self
    underPageBackgroundColor = .clear
    setValue(false, forKey: "drawsBackground")
    allowsMagnification = false
    allowsLinkPreview = false
    if runsTrial { keepAwake() }
    ruled()
  }

  private func ruled() {
    guard walls.contains("rules"),
      let store = WKContentRuleListStore(
        url: URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("trial-rules"))
    else { return place() }
    store.compileContentRuleList(forIdentifier: "nothing", encodedContentRuleList: nothing) {
      [weak self] rules, error in
      if let rules { self?.configuration.userContentController.add(rules) }
      if let error { self?.tell(["type": "fault", "text": "\(error)"]) }
      self?.place()
    }
  }

  private func place() {
    loadHTMLString(
      """
      <!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>App</title>
      \(policy)
      </head><body></body></html>
      """, baseURL: nil)
  }

  required init?(coder: NSCoder) { nil }

  private func keepAwake() {
    let name = Selector(("_setWindowOcclusionDetectionEnabled:"))
    typealias Set = @convention(c) (AnyObject, Selector, Bool) -> Void
    if let method = method(for: name) { unsafeBitCast(method, to: Set.self)(self, name, false) }
  }

  func sized(_ next: NSSize) {
    wide = next
    if superview == nil || superview === parking { park() }
  }

  func park() {
    guard let parking else { return }
    if superview !== parking { parking.addSubview(self, positioned: .below, relativeTo: nil) }
    autoresizingMask = []
    frame = NSRect(origin: .zero, size: wide)
    setAccessibilityHidden(true)
  }

  func show(in place: NSView) {
    place.addSubview(self)
    frame = place.bounds
    autoresizingMask = [.width, .height]
    setAccessibilityHidden(false)
  }

  func picture(_ done: @escaping ([String: Any]?) -> Void) {
    let asked = WKSnapshotConfiguration()
    asked.rect = bounds
    asked.afterScreenUpdates = false
    takeSnapshot(with: asked) { image, _ in
      guard let image = image?.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
        return done(nil)
      }
      let line = image.width * 4
      var bytes = Data(count: line * image.height)
      let drawn = bytes.withUnsafeMutableBytes { place -> Bool in
        let kind = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        guard
          let pen = CGContext(
            data: place.baseAddress, width: image.width, height: image.height, bitsPerComponent: 8,
            bytesPerRow: line, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: kind)
        else { return false }
        pen.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return true
      }
      done(
        drawn
          ? [
            "width": image.width, "height": image.height,
            "bytes": FlutterStandardTypedData(bytes: bytes),
          ] : nil)
    }
  }

  func run(_ code: String, _ values: [String: Any] = [:], done: ((Any?) -> Void)? = nil) {
    callAsyncJavaScript(
      code, arguments: values, in: nil, in: inPage ? .page : sealedWorld
    ) { result in
      switch result {
      case .success(let value): done?(value)
      case .failure(let error):
        let message = (error as NSError).userInfo["WKJavaScriptExceptionMessage"] ?? "\(error)"
        self.tell(["type": "fault", "text": "\(message)"])
        done?(nil)
      }
    }
  }

  func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
    guard message.frameInfo.isMainFrame, let said = message.body as? [String: Any],
      let type = said["type"] as? String
    else { return }
    switch type {
    case "areas":
      areas = (said["places"] as? [[Double]] ?? []).map {
        CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3])
      }
    case "focused": editing = said["field"] as? Bool ?? false
    default: tell(said)
    }
  }

  func webView(
    _: WKWebView, decidePolicyFor action: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    let first = !loaded && action.request.url?.absoluteString == "about:blank"
    if !first { refused.append(action.request.url?.absoluteString ?? "") }
    decisionHandler(first ? .allow : .cancel)
  }

  func webView(_: WKWebView, didFinish _: WKNavigation!) {
    loaded = true
    tell(["type": "loaded"])
  }

  func webViewWebContentProcessDidTerminate(_: WKWebView) {
    tell(["type": "ended"])
  }

  func webView(
    _: WKWebView, createWebViewWith _: WKWebViewConfiguration, for action: WKNavigationAction,
    windowFeatures _: WKWindowFeatures
  ) -> WKWebView? {
    refused.append("window \(action.request.url?.absoluteString ?? "")")
    return nil
  }

  func webView(
    _: WKWebView, requestMediaCapturePermissionFor _: WKSecurityOrigin,
    initiatedByFrame _: WKFrameInfo, type _: WKMediaCaptureType,
    decisionHandler: @escaping (WKPermissionDecision) -> Void
  ) { decisionHandler(.deny) }

  override func scrollWheel(with event: NSEvent) {
    let at = convert(event.locationInWindow, from: nil)
    if areas.contains(where: { $0.contains(at) }) { return super.scrollWheel(with: event) }
    flutter()?.scrollWheel(with: event)
  }

  override func magnify(with event: NSEvent) { flutter()?.magnify(with: event) }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    guard window?.firstResponder === self || hasKeys else { return false }
    let keys = event.modifierFlags.intersection([.command, .control, .option])
    guard keys.contains(.command) else { return super.performKeyEquivalent(with: event) }
    let letter = event.charactersIgnoringModifiers?.lowercased() ?? ""
    let copies = letter == "c" && keys == .command
    let edits = editing && keys == .command && ["a", "x", "v", "z"].contains(letter)
    if copies || edits { return super.performKeyEquivalent(with: event) }
    flutter()?.keyDown(with: event)
    return true
  }

  private var hasKeys: Bool {
    (window?.firstResponder as? NSView)?.isDescendant(of: self) ?? false
  }

  override func becomeFirstResponder() -> Bool {
    defer { tell(["type": "taken"]) }
    return super.becomeFirstResponder()
  }

  override func resignFirstResponder() -> Bool {
    let writes = super.resignFirstResponder()
    if writes { takeKeysBack(5) }
    return writes
  }

  private func takeKeysBack(_ tries: Int) {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { [weak self] in
      guard let self, tries > 0, let holder = self.parking?.window, holder.firstResponder === holder
      else { return }
      if self.superview === self.parking || self.superview is AppPlace, self.window === holder {
        holder.makeFirstResponder(self)
      } else {
        self.takeKeysBack(tries - 1)
      }
    }
  }

  override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
    let kept = [
      "WKMenuItemIdentifierCopy", "WKMenuItemIdentifierCut", "WKMenuItemIdentifierPaste",
      "WKMenuItemIdentifierLookUp",
    ]
    AppPages.menu = menu.items.map { $0.identifier?.rawValue ?? $0.title }
    menu.items.removeAll { !kept.contains($0.identifier?.rawValue ?? "") }
    if runsTrial { menu.removeAllItems() }
  }
}

final class AppPlace: NSView {
  private let page: AppPage

  init(_ page: AppPage) {
    self.page = page
    super.init(frame: .zero)
  }

  required init?(coder: NSCoder) { nil }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    if window != nil { page.show(in: self) }
  }

  override func viewWillMove(toWindow next: NSWindow?) {
    super.viewWillMove(toWindow: next)
    if next == nil, page.superview === self { page.park() }
  }
}

final class AppPages: NSObject, FlutterPlatformViewFactory {
  static var shared: AppPages?
  static var menu: [String] = []
  let channel: FlutterMethodChannel
  private(set) var open: [Int: AppPage] = [:]
  private weak var controller: FlutterViewController?

  static func register(with controller: FlutterViewController) {
    let registrar = controller.registrar(forPlugin: "LiquidAppPage")
    let pages = AppPages(controller, registrar.messenger)
    registrar.register(pages, withId: "trial/app-page")
    shared = pages
  }

  private init(_ controller: FlutterViewController, _ messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "trial/app-page", binaryMessenger: messenger)
    self.controller = controller
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in
      self?.call(call.method, call.arguments as? [String: Any] ?? [:], result)
    }
  }

  func create(withViewIdentifier _: Int64, arguments args: Any?) -> NSView {
    (args as? Int).flatMap { open[$0] }.map(AppPlace.init) ?? NSView()
  }

  func createArgsCodec() -> (FlutterMessageCodec & NSObjectProtocol)? {
    FlutterStandardMessageCodec.sharedInstance()
  }

  private func call(_ method: String, _ args: [String: Any], _ result: @escaping FlutterResult) {
    let id = args["id"] as? Int ?? 0
    if method == "open" {
      let page = AppPage(
        script: args["script"] as! String, flutter: { [weak self] in self?.controller }
      ) { [weak self] said in
        self?.channel.invokeMethod("said", arguments: ["id": id, "said": said])
      }
      page.parking = controller?.view.window?.contentView
      page.park()
      open[id] = page
      return result(nil)
    }
    guard let page = open[id] else { return result(FlutterMethodNotImplemented) }
    switch method {
    case "run":
      page.run(args["code"] as! String, args["values"] as? [String: Any] ?? [:]) { result($0) }
    case "tell":
      page.run("surface.hear(text)", ["text": args["text"] as! String])
      result(nil)
    case "size":
      page.sized(NSSize(width: args["width"] as! Double, height: args["height"] as! Double))
      result(nil)
    case "picture": page.picture { result($0) }
    case "focus":
      let on = args["on"] as? Bool == true
      let next: NSView = on ? page : controller?.view ?? page
      page.window?.makeFirstResponder(next)
      result(nil)
    case "refused": result(page.refused)
    case "close":
      open[id] = nil
      page.parking = nil
      page.removeFromSuperview()
      endPage(page) { [weak self] in self.map { Array($0.open.values) } ?? [] }
      result(nil)
    default: result(FlutterMethodNotImplemented)
    }
  }
}

typealias Capture = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
private let capture = unsafeBitCast(
  dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage"),
  to: Optional<Capture>.self)

final class TrialLab {
  static var shared: TrialLab?
  private weak var window: NSWindow?
  private let controller: FlutterViewController
  private let queue = DispatchQueue(label: "trial.capture", qos: .userInteractive)
  private var watch: (stop: Bool, moments: [Double])?
  private let lock = NSLock()
  private weak var pressed: NSView?

  static func register(with controller: FlutterViewController, in window: NSWindow) {
    let lab = TrialLab(controller, window)
    let channel = FlutterMethodChannel(
      name: "trial/lab", binaryMessenger: controller.engine.binaryMessenger)
    channel.setMethodCallHandler { lab.call($0.method, $0.arguments as? [String: Any] ?? [:], $1) }
    shared = lab
  }

  private init(_ controller: FlutterViewController, _ window: NSWindow) {
    self.controller = controller
    self.window = window
  }

  private func picture(_ number: UInt32, _ region: CGRect?) -> CGImage? {
    guard let image = capture?(.null, 8, number, 1 | 16)?.takeRetainedValue() else { return nil }
    return region.flatMap { image.cropping(to: $0) } ?? image
  }

  private func hash(_ image: CGImage) -> SHA256Digest? {
    let wide = image.width * 4
    guard
      let place = CGContext(
        data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: wide,
        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    place.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    return place.data.map { SHA256.hash(data: UnsafeRawBufferPointer(start: $0, count: wide * image.height)) }
  }

  private func region(_ args: [String: Any]) -> CGRect? {
    (args["region"] as? [Double]).map { CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) }
  }

  private func under(_ place: NSPoint) -> NSView {
    func find(_ view: NSView) -> NSView? {
      if "\(type(of: view))".contains("Mutator"), let above = view.superview {
        return view.hitTest(above.convert(place, from: nil))
      }
      for child in view.subviews.reversed() where !child.isHidden {
        if let found = find(child) { return found }
      }
      return nil
    }
    return window.flatMap { $0.contentView.flatMap(find) } ?? drawing
  }

  private var drawing: NSView {
    controller.view.subviews.first { "\(type(of: $0))" == "FlutterView" } ?? controller.view
  }

  private func views(_ view: NSView, _ depth: Int, _ lines: inout [String]) {
    lines.append(String(repeating: " ", count: depth) + "\(type(of: view)) \(view.frame)")
    if depth < 12, !(view is AppPage) { for child in view.subviews { views(child, depth + 1, &lines) } }
  }

  private func post(_ args: [String: Any]) {
    guard let window else { return }
    let kind = args["kind"] as! String
    let place = NSPoint(
      x: args["x"] as? Double ?? 0, y: Double(window.frame.height) - (args["y"] as? Double ?? 0))
    var flags = NSEvent.ModifierFlags()
    for (name, flag, side) in [
      ("shift", NSEvent.ModifierFlags.shift, UInt(0x2)), ("cmd", .command, 0x8),
      ("alt", .option, 0x20), ("ctrl", .control, 0x1),
    ] where (args["with"] as? [String] ?? []).contains(name) {
      flags.formUnion([flag, NSEvent.ModifierFlags(rawValue: side)])
    }
    let now = ProcessInfo.processInfo.systemUptime
    let mouse: [String: NSEvent.EventType] = [
      "down": .leftMouseDown, "up": .leftMouseUp, "move": .mouseMoved, "drag": .leftMouseDragged,
      "rightdown": .rightMouseDown, "rightup": .rightMouseUp,
    ]
    if let type = mouse[kind] {
      let real = args["real"] as? Bool == true
      let event = NSEvent.mouseEvent(
        with: type, location: place, modifierFlags: flags, timestamp: now,
        windowNumber: window.windowNumber, context: nil, eventNumber: 0,
        clickCount: args["clicks"] as? Int ?? 1, pressure: kind == "up" ? 0 : 1)
      guard let event else { return }
      if real { return window.sendEvent(event) }
      let target = kind == "drag" || kind == "up" ? pressed ?? under(place) : under(place)
      switch kind {
      case "down":
        pressed = target
        if target.acceptsFirstResponder { window.makeFirstResponder(target) }
        target === drawing ? controller.mouseDown(with: event) : target.mouseDown(with: event)
      case "up":
        target === drawing ? controller.mouseUp(with: event) : target.mouseUp(with: event)
        pressed = nil
      case "move":
        controller.mouseMoved(with: event)
        if target !== drawing { target.mouseMoved(with: event) }
      case "drag": target.mouseDragged(with: event)
      case "rightdown": target.rightMouseDown(with: event)
      default: target.rightMouseUp(with: event)
      }
    } else if kind == "keydown" || kind == "keyup" {
      let text = args["text"] as? String ?? ""
      let event = NSEvent.keyEvent(
        with: kind == "keydown" ? .keyDown : .keyUp, location: .zero, modifierFlags: flags,
        timestamp: now, windowNumber: window.windowNumber, context: nil, characters: text,
        charactersIgnoringModifiers: args["plain"] as? String ?? text,
        isARepeat: args["repeat"] as? Bool ?? false, keyCode: UInt16(args["code"] as? Int ?? 0))
      guard let event else { return }
      if kind == "keydown", flags.contains(.command) {
        if window.performKeyEquivalent(with: event) { return }
        let items = NSApp.mainMenu?.items.flatMap { $0.submenu?.items ?? [] } ?? []
        let plain = flags.intersection([.command, .option, .control, .shift])
        if let item = items.first(where: {
          $0.keyEquivalent == event.charactersIgnoringModifiers
            && $0.keyEquivalentModifierMask.intersection([.command, .option, .control, .shift]) == plain
        }), let act = item.action, window.firstResponder?.tryToPerform(act, with: item) == true { return }
      }
      NSApp.sendEvent(event)
    } else if kind == "wheel" || kind == "pinch" {
      let point = window.convertPoint(toScreen: place)
      let screen = NSScreen.screens[0].frame.height
      guard
        let wheel = CGEvent(
          scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
          wheel1: Int32(args["dy"] as? Double ?? 0), wheel2: 0, wheel3: 0)
      else { return }
      wheel.location = CGPoint(x: point.x, y: screen - point.y)
      wheel.flags = kind == "pinch" ? .maskControl : []
      let relative = Selector(("_eventRelativeToWindow:"))
      guard let given = NSEvent(cgEvent: wheel), given.responds(to: relative),
        let event = given.perform(relative, with: window)?.takeUnretainedValue() as? NSEvent
      else { return }
      let target = under(place)
      target.scrollWheel(with: event)
    } else if kind == "mark" || kind == "insert" {
      guard let input = window.firstResponder as? NSTextInputClient else { return }
      let text = args["text"] as! String
      let whole = NSRange(location: NSNotFound, length: 0)
      kind == "mark"
        ? input.setMarkedText(
          text, selectedRange: NSRange(location: text.utf16.count, length: 0),
          replacementRange: whole)
        : input.insertText(text, replacementRange: whole)
    }
  }

  private func processes() -> [[String: Any]] {
    var list: [(String, pid_t)] = [("program", getpid())]
    for (id, page) in AppPages.shared?.open ?? [:] {
      for (name, key) in [
        ("page \(id)", "_webProcessIdentifier"), ("gpu", "_gpuProcessIdentifier"),
      ] where page.responds(to: NSSelectorFromString(key)) {
        if let process = page.value(forKey: key) as? pid_t, process > 0 { list.append((name, process)) }
      }
    }
    if AppPages.shared?.open.isEmpty == false,
      AppPage.store.responds(to: NSSelectorFromString("_networkProcessIdentifier")),
      let process = AppPage.store.value(forKey: "_networkProcessIdentifier") as? pid_t, process > 0
    {
      list.append(("network", process))
    }
    return list.map { ["name": $0.0, "pid": Int($0.1)] }
  }

  private func spoken(_ element: Any, _ depth: Int, _ lines: inout [String]) {
    guard depth < 60, lines.count < 2000, let node = element as? NSAccessibilityProtocol else { return }
    let role = node.accessibilityRole()?.rawValue ?? "?"
    let value = node.accessibilityValue().map { "\($0)".prefix(80) } ?? ""
    let words = [node.accessibilityLabel() ?? "", node.accessibilityTitle() ?? "", String(value)]
    lines.append(
      String(repeating: " ", count: depth) + role + " " + words.filter { !$0.isEmpty }.joined(separator: " | "))
    for child in node.accessibilityChildren() ?? [] { spoken(child, depth + 1, &lines) }
  }

  private func outside(_ element: AXUIElement, _ depth: Int, _ lines: inout [String]) {
    guard depth < 80, lines.count < 4000 else { return }
    func read(_ name: String) -> Any? {
      var value: CFTypeRef?
      return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
    }
    let words = ["AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXValue", "AXFocused"].compactMap {
      name in read(name).map { "\(name.dropFirst(2))=\("\($0)".prefix(60))" }
    }
    lines.append(String(repeating: " ", count: depth) + words.joined(separator: " "))
    for child in read("AXChildren") as? [AXUIElement] ?? [] { outside(child, depth + 1, &lines) }
  }

  private func call(_ method: String, _ args: [String: Any], _ result: @escaping FlutterResult) {
    guard let window else { return result(nil) }
    let number = UInt32(window.windowNumber)
    let area = region(args)
    let answer = { (value: Any?) in DispatchQueue.main.async { result(value) } }
    switch method {
    case "post":
      post(args)
      let place = NSPoint(
        x: args["x"] as? Double ?? 0, y: Double(window.frame.height) - (args["y"] as? Double ?? 0))
      result("\(type(of: under(place)))")
    case "size":
      if let size = args["size"] as? [Double] {
        window.setFrame(NSRect(x: 60, y: 60, width: size[0], height: size[1]), display: true)
      }
      result([
        "scale": window.backingScaleFactor, "number": window.windowNumber,
        "content": window.contentView.map { [$0.frame.width, $0.frame.height] } ?? [],
        "frame": [window.frame.width, window.frame.height],
      ])
    case "shot":
      queue.async { [self] in
        guard let image = picture(number, area) else { return answer(false) }
        let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        answer((try? data?.write(to: URL(fileURLWithPath: args["path"] as! String))) != nil)
      }
    case "probe":
      queue.async { [self] in
        guard let first = picture(number, area), let before = hash(first) else { return answer(nil) }
        var sent = 0.0
        DispatchQueue.main.sync {
          sent = CACurrentMediaTime()
          for step in args["events"] as! [[String: Any]] { self.post(step) }
        }
        let limit = sent + (args["limit"] as? Double ?? 2)
        while CACurrentMediaTime() < limit {
          let taken = CACurrentMediaTime()
          guard let next = picture(number, area), let now = hash(next) else { break }
          if now != before { return answer((taken - sent) * 1000) }
        }
        answer(nil)
      }
    case "watch":
      lock.withLock { watch = (false, []) }
      let begun = CACurrentMediaTime()
      queue.async { [self] in
        var last: SHA256Digest?
        while lock.withLock({ watch?.stop == false }) {
          let taken = CACurrentMediaTime()
          guard let image = picture(number, area) else { continue }
          let now = hash(image)
          if now != last { lock.withLock { watch?.moments.append((taken - begun) * 1000) } }
          last = now
        }
      }
      result(nil)
    case "watched":
      lock.withLock { watch?.stop = true }
      queue.async { [self] in answer(lock.withLock { watch?.moments }) }
    case "processes": result(processes())
    case "native":
      var lines: [String] = []
      spoken(window, 0, &lines)
      result(lines)
    case "ax":
      Thread.detachNewThread { [self] in
        var lines: [String] = []
        outside(AXUIElementCreateApplication(getpid()), 0, &lines)
        answer(lines)
      }
    case "responder":
      let first = window.firstResponder.map { "\(type(of: $0))" } ?? ""
      let paste = NSPasteboard.general.changeCount
      result(["first": first, "paste": paste, "menu": AppPages.menu])
    case "views":
      var lines: [String] = []
      window.contentView.map { views($0, 0, &lines) }
      result(lines)
    case "hit":
      let place = NSPoint(
        x: args["x"] as! Double, y: Double(window.frame.height) - (args["y"] as! Double))
      result(window.contentView?.hitTest(place).map { "\(type(of: $0))" })
    default: result(FlutterMethodNotImplemented)
    }
  }
}
