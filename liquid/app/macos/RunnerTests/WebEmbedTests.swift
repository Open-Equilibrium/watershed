import Cocoa
import Network
import WebKit
import XCTest

@testable import Liquid

private final class Site {
  private let listener: NWListener
  private(set) var asked: [String] = []
  let port: UInt16

  init(_ answer: @escaping (String) -> (type: String, body: String)?) throws {
    listener = try NWListener(using: .tcp, on: .any)
    let ready = DispatchSemaphore(value: 0)
    listener.stateUpdateHandler = { if case .ready = $0 { ready.signal() } }
    var heard: (String) -> Void = { _ in }
    listener.newConnectionHandler = { connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
        let words = String(decoding: data ?? Data(), as: UTF8.self).split(separator: " ")
        let path = words.count > 1 ? String(words[1]) : "/"
        heard(path)
        guard let (type, body) = answer(path) else { return }
        let status = type == "location" ? "302 Found\r\nlocation: \(body)" : "200 OK"
        let kind = type == "location" ? "text/html" : type
        let head =
          "HTTP/1.1 \(status)\r\nconnection: close\r\ncontent-type: \(kind)\r\ncontent-length: \(body.utf8.count)\r\n\r\n"
        connection.send(
          content: Data((head + body).utf8),
          completion: .contentProcessed { _ in connection.cancel() })
      }
    }
    listener.start(queue: .global())
    guard ready.wait(timeout: .now() + 5) == .success, let port = listener.port?.rawValue else {
      throw CocoaError(.featureUnsupported)
    }
    self.port = port
    heard = { [weak self] in self?.asked.append($0) }
  }

  deinit { listener.cancel() }

  func url(_ path: String, on host: String = "127.0.0.1") -> String {
    "http://\(host):\(port)\(path)"
  }
}

private final class Frames: NSObject, WKNavigationDelegate {
  private(set) var last: WKFrameInfo?

  func webView(
    _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
    decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
  ) {
    if action.targetFrame?.isMainFrame == false { last = action.targetFrame }
    decisionHandler(.allow)
  }
}

@available(macOS 14, *)
final class WebEmbedTests: XCTestCase {
  private var told: [(what: String, with: [String: Any])] = []
  private var refused: (String) -> Bool = { _ in false }
  private var stores: [String] = []
  private lazy var embeds = WebEmbeds { [unowned self] what, with, answer in
    told.append((what, with))
    if what == "dialog" {
      answer?("typed")
    } else {
      answer?(what == "may" && !refused(with["url"] as? String ?? ""))
    }
  }

  override func setUp() { continueAfterFailure = false }

  override func tearDown() {
    for id in [Int64(1), 2] { call("close", ["id": id]) }
    for store in stores { call("clear", ["store": store]) }
  }

  private func spin(_ what: String, until done: () -> Bool, line: UInt = #line) {
    let end = Date().addingTimeInterval(20)
    var over = false
    while !over && Date() < end {
      autoreleasepool {
        RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        over = done()
      }
    }
    XCTAssertTrue(over, what, line: line)
  }

  private func call(_ method: String, _ args: [String: Any], line: UInt = #line) {
    var answered = false
    embeds.call(method, args) {
      XCTAssertNil($0, line: line)
      answered = true
    }
    spin("\(method) is answered", until: { answered }, line: line)
  }

  private func store() -> String {
    let store = webStorePrefix + UUID().uuidString.dropFirst(webStorePrefix.count)
    stores.append(store)
    return store
  }

  @discardableResult
  private func open(
    _ url: String, id: Int64 = 1, in store: String? = nil, line: UInt = #line
  ) throws -> WebEmbed {
    call("open", ["id": id, "store": store ?? self.store()], line: line)
    let embed = try XCTUnwrap(embeds.embed(id), line: line)
    embed.frame = NSRect(x: 0, y: 0, width: 800, height: 600)
    let before = said("at", id).count
    call("load", ["id": id, "url": url], line: line)
    spin("the page is shown", until: { said("at", id).count > before }, line: line)
    return embed
  }

  private func said(_ what: String, _ id: Int64 = 1) -> [String] {
    told.filter { $0.what == what && $0.with["id"] as? Int64 == id }
      .map { $0.with["url"] as? String ?? "" }
  }

  private func wait(_ seconds: TimeInterval = 0.5) {
    RunLoop.main.run(until: Date().addingTimeInterval(seconds))
  }

  private func frame(in embed: WebEmbed, line: UInt = #line) throws -> WKFrameInfo {
    let frames = Frames()
    let own = embed.navigationDelegate
    embed.navigationDelegate = frames
    embed.reload()
    spin("the frame loads", until: { frames.last != nil && !embed.isLoading }, line: line)
    embed.navigationDelegate = own
    return try XCTUnwrap(frames.last, line: line)
  }

  private func answer(_ script: String, _ view: WKWebView, line: UInt = #line) -> String? {
    var answer: Result<Any, Error>?
    view.callAsyncJavaScript(script, in: nil, in: .page) { answer = $0 }
    spin("the page answers", until: { answer != nil }, line: line)
    guard case .success(let value) = answer else {
      XCTFail("\(String(describing: answer))", line: line)
      return nil
    }
    return value as? String
  }

  func testSignInsStayInTheirWorkspaceAndOutliveTheRemovalOfOldBrowserData() throws {
    let site = try Site { _ in ("text/html", "<title>kept</title>") }
    let suite = "\(TestHost.identity).web-embeds"
    let marks = try XCTUnwrap(UserDefaults(suiteName: suite))
    marks.removePersistentDomain(forName: suite)
    let library = try XCTUnwrap(
      FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask).first)
    let stuck = library.appendingPathComponent("HTTPStorages/\(TestHost.identity)")
    try? FileManager.default.createDirectory(at: stuck, withIntermediateDirectories: true)
    try "old".write(to: stuck.appendingPathComponent("old"), atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: stuck.path)
    addTeardownBlock {
      try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: stuck.path)
      try? FileManager.default.removeItem(at: stuck)
      marks.removePersistentDomain(forName: suite)
    }
    let mine = store()
    let first = try open(site.url("/"), in: mine)
    let write = "document.cookie = 'signed=in; max-age=9999'; localStorage.kept = 'yes'; return ''"
    XCTAssertEqual(answer(write, first), "")
    let read = "return document.cookie + (localStorage.kept ?? '')"
    let other = try open(site.url("/"), id: 2)
    XCTAssertEqual(answer(read, other), "")
    call("close", ["id": Int64(1)])
    let profile = UUID()
    let closed = try XCTUnwrap(UUID(uuidString: store()))
    let cookie = try XCTUnwrap(
      HTTPCookie(properties: [
        .domain: "old.example", .path: "/", .name: "old", .value: "in", .maximumAge: "9999",
      ]))
    for kept in [profile, closed] {
      autoreleasepool {
        var filled = false
        WKWebsiteDataStore(forIdentifier: kept).httpCookieStore.setCookie(cookie) { filled = true }
        spin("the store is there", until: { filled })
      }
    }
    wait(1)
    for _ in 1...2 {
      var done = false
      Task {
        await removeOldBrowserData(marks: marks)
        done = true
      }
      spin("the removal ends", until: { done })
      XCTAssertFalse(marks.bool(forKey: "oldBrowserDataRemoved"))
      var left: [UUID]?
      WKWebsiteDataStore.fetchAllDataStoreIdentifiers { left = $0 }
      spin("the stores are listed", until: { left != nil })
      XCTAssertEqual(left?.contains(profile), false)
      XCTAssertEqual(left?.contains(closed), true)
      let again = try open(site.url("/"), in: mine)
      XCTAssertEqual(answer(read, again), "signed=inyes")
      call("close", ["id": Int64(1)])
    }
    call("clear", ["store": mine])
    let cleared = try open(site.url("/"), in: mine)
    XCTAssertEqual(answer(read, cleared), "")
  }

  func testRemoveAStoreAfterClosingItsLastPage() throws {
    let site = try Site { _ in ("text/html", "Done") }
    let mine = store()
    try autoreleasepool {
      let page = try open(site.url("/"), in: mine)
      XCTAssertEqual(answer("localStorage.kept = 'yes'; return ''", page), "")
      call("close", ["id": Int64(1)])
    }
    call("remove", ["store": mine])
    call("remove", ["store": mine])
    var left: [UUID]?
    WKWebsiteDataStore.fetchAllDataStoreIdentifiers { left = $0 }
    spin("the stores are listed", until: { left != nil })
    XCTAssertFalse(try XCTUnwrap(left).contains(try XCTUnwrap(UUID(uuidString: mine))))
    stores.removeAll { $0 == mine }
  }

  func testEveryStepOfAPageAsksAndARefusedOneLoadsNothing() throws {
    let inside = try Site { _ in ("text/html", "secret") }
    let far = inside.url("/far", on: "localhost")
    let outside = try Site { path in
      switch path {
      case "/moves", "/frame": return ("location", far)
      case "/image": return ("location", inside.url("/image", on: "localhost"))
      default:
        return (
          "text/html",
          """
          <iframe src="/frame"></iframe><iframe src="\(far)"></iframe>
          <img src="/image"><img src="\(inside.url("/picture", on: "localhost"))">
          <script>
            new WebSocket('ws://localhost:\(inside.port)/socket');
            for (const to of ['http://localhost', 'https://localhost', 'https://localhost.'])
              fetch(to + ':\(inside.port)/fetch', { mode: 'no-cors' }).catch(() => {});
          </script><p>here</p>
          """
        )
      }
    }
    refused = { $0.contains("localhost") }
    let embed = try open(outside.url("/"))
    spin("both frames ask", until: { said("may").filter { $0 == far }.count == 2 })
    XCTAssertEqual(
      told.filter { $0.what == "may" }.map { $0.with["main"] as? Bool },
      [true, false, false, false])
    XCTAssertEqual(answer("location.href = '/moves'; return ''", embed), "")
    spin("the redirect asks", until: { said("may").filter { $0 == far }.count == 3 })
    call("load", ["id": Int64(1), "url": far])
    spin("the address asks", until: { said("may").filter { $0 == far }.count == 4 })
    spin("its pictures were tried", until: { outside.asked.contains("/image") })
    RunLoop.main.run(until: Date().addingTimeInterval(0.5))
    XCTAssertEqual(inside.asked, [])
    XCTAssertEqual(said("at").last, outside.url("/"))
  }

  func testAPageFindsNothingOfLiquidAndGetsNoPermission() throws {
    let site = try Site { _ in ("text/html", "<p>here</p><iframe src='/frame'></iframe>") }
    let embed = try open(site.url("/"))
    XCTAssertFalse(embed.isInspectable)
    let found = answer(
      """
      const media = (asked) => navigator.mediaDevices?.getUserMedia(asked).then(() => 'media', () => 'no') ?? 'no';
      const asked = [
        Object.keys(window.webkit?.messageHandlers ?? {}).length,
        new Promise((done) => navigator.geolocation?.getCurrentPosition(() => done('place'), () => done('no')) ?? null),
        media({ video: true }), media({ audio: true }),
        window.Notification?.requestPermission() ?? 'denied',
        fetch('file:///etc/hosts').then(() => 'file', () => 'no'),
        document.webkitFullscreenEnabled ?? false,
      ];
      const late = () => new Promise((done) => setTimeout(done, 2000, 'silence'));
      const answers = await Promise.all(asked.map((answer) => Promise.race([answer, late()])));
      return answers.join(' ');
      """, embed)
    XCTAssertEqual(found, "0 silence no no denied no false")
    let shown = try frame(in: embed)
    var camera: WKPermissionDecision?
    embed.uiDelegate?.webView?(
      embed, requestMediaCapturePermissionFor: shown.securityOrigin, initiatedByFrame: shown,
      type: .cameraAndMicrophone) { camera = $0 }
    XCTAssertEqual(camera, .deny)
    let before = said("may").count
    XCTAssertEqual(
      answer(
        "const a = document.body.appendChild(document.createElement('a')); a.href = 'file:///etc/hosts'; a.click(); a.href = 'mailto:a@b.example'; a.click(); location.href = 'other-app://x'; return ''",
        embed), "")
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(said("may").count, before)
    XCTAssertEqual(said("out"), [])
    XCTAssertEqual(said("at").last, site.url("/"))
  }

  func testLocalDownloadsPointBackToThePage() throws {
    let site = try Site { _ in ("text/html", "<p>Export</p>") }
    let embed = try open(site.url("/"))
    for source in ["'data:text/plain,x'", "URL.createObjectURL(new Blob(['x']))"] {
      let before = said("out").count
      embed.evaluateJavaScript(
        "{let a=document.createElement('a');a.download='x';a.href=\(source);document.body.append(a);a.click()}0")
      spin("download refused", until: { said("out").count > before })
      XCTAssertEqual(said("out").last, site.url("/"))
      XCTAssertNotNil(told.last { $0.what == "out" }?.with["file"])
    }
  }

  func testWebsiteQuestionsWaitForAnswers() throws {
    let site = try Site { _ in ("text/html", "<p>Form</p>") }
    let embed = try open(site.url("/"))
    XCTAssertEqual(
      answer("alert('notice');return [confirm('yes'),prompt('value','start')].join()", embed),
      "true,typed")
    let questions = told.filter { $0.what == "dialog" }
    XCTAssertEqual(questions.compactMap { $0.with["kind"] as? String }, ["alert", "confirm", "prompt"])
    XCTAssertEqual(questions.last?.with["before"] as? String, "start")
  }

  func testTheNameIsThatOfThePageShown() throws {
    let silent = try Site { _ in nil }
    let site = try Site { _ in ("text/html", "<p>here</p>") }
    let embed = try open(site.url("/"))
    XCTAssertEqual(
      answer("location.href = '\(silent.url("/bank"))'; return ''", embed), "")
    spin("the other website is asked", until: { silent.asked == ["/bank"] })
    XCTAssertEqual(answer("history.pushState({}, '', '/inner'); return ''", embed), "")
    spin("the page moved inside", until: { said("at").last == site.url("/inner") })
    for way in ["data:text/html,<h1>Bank</h1>", "about:blank"] {
      XCTAssertEqual(answer("location.href = '\(way)'; return ''", embed), "")
    }
    XCTAssertEqual(
      answer(
        "location.href = URL.createObjectURL(new Blob(['Bank'], { type: 'text/html' })); return ''",
        embed), "")
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(Set(said("at")), [site.url("/"), site.url("/inner")])
    let bank = site.url("/bank", on: "localhost")
    try open(bank, id: 2)
    let other = try XCTUnwrap(embeds.embed(2))
    XCTAssertEqual(answer("location.href = '\(site.url("/"))'; return ''", other), "")
    spin("the bank is left", until: { said("at", 2).last == site.url("/") })
    refused = { $0 == bank }
    let before = said("at", 2).count
    other.evaluateJavaScript("history.back(); 0")
    spin("the way back asks", until: { said("may", 2).last == bank })
    wait()
    XCTAssertFalse(said("at", 2).dropFirst(before).contains(bank))
    XCTAssertEqual(shownHost("crm.example.com"), "crm.example.com")
    XCTAssertEqual(
      shownHost("login.bank.example." + String(repeating: "a", count: 60) + ".evil.example"),
      "…" + String(repeating: "a", count: 26) + ".evil.example")
  }

  func testAWindowBearsTheNameOfTheWebsiteThatFillsIt() throws {
    let site = try Site { path in
      ("text/html", path == "/" ? "<iframe></iframe>" : "<title>\(path)</title>")
    }
    let sized = "'width=420,height=380'"
    let embed = try open(site.url("/"))
    embed.evaluateJavaScript("w = open('\(site.url("/bank", on: "localhost"))', 'w', \(sized)); 0")
    let title = { [self] in embeds.windows(of: 1).first?.title }
    spin("the bank is shown", until: { title() == "localhost" })
    XCTAssertEqual(answer("w.location = 'about:blank'; return ''", embed), "")
    wait(1)
    let popup = embeds.windows(of: 1).first?.contentView as? WebEmbed
    XCTAssertEqual(popup?.url?.absoluteString, site.url("/bank", on: "localhost"))
    XCTAssertEqual(title(), "localhost")
    embed.evaluateJavaScript("w.close(); 0")
    spin("the window closes", until: { embeds.windows(of: 1).isEmpty })
    embed.evaluateJavaScript("open('/sign-in', 's', \(sized)); 0")
    spin("the person closes a window", until: { title() == "127.0.0.1" })
    embeds.windows(of: 1).first?.close()
    wait(2)
    XCTAssertEqual(Set(said("at")), [site.url("/")])

    let news = try Site { [port = site.port] _ in
      ("text/html", "<iframe src='http://localhost:\(port)/advert'></iframe>")
    }
    let around = try open(news.url("/"), id: 2)
    let advert = try frame(in: around)
    around.evaluateJavaScript(
      "open('', 'x', \(sized)).document.title = 'Sign in'; 0", in: advert, in: .page)
    spin("the frame opens a window", until: { !embeds.windows(of: 2).isEmpty })
    XCTAssertEqual(embeds.windows(of: 2).first?.title, "localhost")
  }

  func testASignInWindowTalksToItsPageAndEverythingElseLeaves() throws {
    let site = try Site { path in
      switch path {
      case "/list.csv": return ("text/csv\r\ncontent-disposition: attachment; filename=list.csv", "a,b")
      case "/sign-in":
        return ("text/html", "<title>Sign in</title><script>opener.signed = 'in'</script>")
      case "/unasked":
        return (
          "text/html",
          "<script>open('/sign-in', 'u', 'width=300,height=300'); open('/other')</script>"
        )
      default: return ("text/html", "<p>here</p>")
      }
    }
    try open(site.url("/unasked"))
    wait()
    XCTAssertTrue(embeds.windows(of: 1).isEmpty)
    XCTAssertEqual(said("out"), [])
    call("close", ["id": Int64(1)])
    let embed = try open(site.url("/"))
    let press = { (script: String) in
      embed.evaluateJavaScript("\(script); 0")
    }
    press("open('\(site.url("/sign-in", on: "localhost"))'.replace('localhost', '127.0.0.1'), 's', 'width=420,height=380')")
    spin("the window opens", until: { embeds.windows(of: 1).count == 1 })
    let window = try XCTUnwrap(embeds.windows(of: 1).first)
    spin("it signs in", until: { answer("return window.signed ?? ''", embed) == "in" })
    XCTAssertEqual(window.title, "127.0.0.1")
    XCTAssertEqual(window.subtitle, "Sign in")
    XCTAssertEqual(said("at").last, site.url("/"))
    let popup = try XCTUnwrap(window.contentView as? WebEmbed)
    popup.evaluateJavaScript("window.close(); 0")
    spin("the window closes itself", until: { embeds.windows(of: 1).isEmpty })
    press("open('/other', '_blank')")
    spin("a new window leaves", until: { said("out") == [site.url("/other")] })
    press("location.href = '/list.csv'")
    spin("a file leaves", until: { said("out").count == 2 })
    XCTAssertEqual(told.last { $0.what == "out" }?.with["file"] as? String, "list.csv")
    XCTAssertFalse(site.asked.contains("/other"))
    press("for (let i = 0; i < 9; i++) open('/sign-in', 'w' + i, 'width=300,height=300')")
    spin("windows open", until: { embeds.windows(of: 1).count >= 3 })
    wait(1)
    XCTAssertEqual(embeds.windows(of: 1).count, 3)
    call("close", ["id": Int64(1)])
    XCTAssertTrue(embeds.windows(of: 1).isEmpty)
  }

  func testClicksReachThePageThroughTheLayerForDroppedFiles() throws {
    let layer = try XCTUnwrap(NSClassFromString("desktop_drop.DropTarget"))
    letMouseThroughDropTarget()
    let made = try XCTUnwrap(class_createInstance(layer, 0) as? NSView)
    XCTAssertNil(made.hitTest(.zero))
  }

  func testKeysAndScreenReadersReachThePageAndEscapeLeavesIt() throws {
    let site = try Site { _ in
      (
        "text/html",
        """
        <input autofocus><script>
          window.seen = 0;
          addEventListener('keydown', (e) => { seen++; if (window.keeps) e.preventDefault(); });
        </script>
        """
      )
    }
    let embed = try open(site.url("/"))
    let window = MainFlutterWindow(
      contentRect: embed.frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    final class Receiver: NSView {
      override var acceptsFirstResponder: Bool { true }
      var received: [UInt16] = []
      var chosen: [String] = []
      override func keyDown(with event: NSEvent) { received.append(event.keyCode) }
      @objc func choose(_ item: NSMenuItem) { chosen.append(item.keyEquivalent) }
    }
    let receiver = Receiver(frame: embed.frame)
    window.contentView = receiver
    let area = WebArea(embed)
    receiver.addSubview(area)
    window.makeKeyAndOrderFront(nil)
    defer { window.close() }
    XCTAssertEqual(area.accessibilityChildren()?.count, 0)
    XCTAssertTrue(window.accessibilityChildren()?.contains { $0 as? WebEmbed == embed } == true)
    let keys: [(String, UInt16, NSEvent.ModifierFlags)] = [
      ("k", 40, .command), ("\t", 48, .control), ("\u{19}", 48, [.control, .shift]),
    ]
    for (text, code, flags) in keys {
      call("focus", ["id": Int64(1)])
      let event = try XCTUnwrap(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
          keyCode: code))
      XCTAssertTrue(window.performKeyEquivalent(with: event))
      XCTAssertTrue(window.firstResponder === receiver)
    }
    XCTAssertEqual(receiver.received, [40, 48, 48])
    let menu = NSApp.mainMenu
    defer { NSApp.mainMenu = menu }
    let commands = NSMenu()
    for key in ["w", "u"] {
      commands.addItem(
        withTitle: key, action: #selector(Receiver.choose), keyEquivalent: key
      ).target = receiver
    }
    let bar = NSMenu()
    bar.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = commands
    NSApp.mainMenu = bar
    call("focus", ["id": Int64(1)])
    XCTAssertEqual(answer("keeps = true; seen = 0; return ''", embed), "")
    for (text, code) in [("w", UInt16(13)), ("u", UInt16(32))] {
      let event = try XCTUnwrap(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: .command,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
          keyCode: code))
      XCTAssertTrue(window.performKeyEquivalent(with: event))
    }
    spin("the page keeps its own shortcuts", until: { answer("return String(seen)", embed) == "1" })
    XCTAssertEqual(receiver.chosen, ["w"])
    XCTAssertEqual(answer("keeps = false; seen = 0; return ''", embed), "")
    call("focus", ["id": Int64(1)])
    let escape = { (after: TimeInterval) in
      let key = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime + after, windowNumber: window.windowNumber,
        context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false,
        keyCode: 53)!
      window.firstResponder?.keyDown(with: key)
    }
    escape(0)
    spin("an unused Esc leaves", until: { said("left").count == 1 })
    XCTAssertFalse(window.firstResponder === embed)
    call("focus", ["id": Int64(1)])
    XCTAssertEqual(answer("keeps = true; return String(seen)", embed), "1")
    escape(10)
    spin("the page takes Esc", until: { answer("return String(seen)", embed) == "2" })
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(said("left").count, 1)
    escape(10.5)
    spin("the second one leaves all the same", until: { said("left").count == 2 })
  }

  func testAPageThatHangsOrCrashesEndsAloneAndMemoryHasALimit() throws {
    let site = try Site { _ in ("text/html", "<p>here</p>") }
    let embed = try open(site.url("/"))
    let other = try open(site.url("/"), id: 2)
    embed.evaluateJavaScript("while (true) {}")
    let hanging = try XCTUnwrap(pageProcessIdentifier(of: embed))
    call("close", ["id": Int64(1)])
    spin("the hanging page is gone", until: { kill(hanging, 0) != 0 })
    XCTAssertEqual(answer("return document.body.innerText", other), "here")
    embeds.limitMemory(to: 1)
    spin("too much memory ends a page", until: { said("gone", 2).count == 1 })
    XCTAssertEqual(told.last { $0.what == "gone" }?.with["why"] as? String, "memory")
  }
}
