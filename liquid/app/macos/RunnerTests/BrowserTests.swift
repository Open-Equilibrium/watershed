import Cocoa
import Network
import WebKit
import XCTest

@testable import Liquid

final class LocalPages {
  private let listener: NWListener
  private(set) var asked: [String] = []
  let port: UInt16

  init(_ answer: @escaping (String) -> (type: String, body: String)) throws {
    listener = try NWListener(using: .tcp, on: .any)
    let ready = DispatchSemaphore(value: 0)
    listener.stateUpdateHandler = { if case .ready = $0 { ready.signal() } }
    var heard: (String) -> Void = { _ in }
    listener.newConnectionHandler = { connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
        let words = String(decoding: data ?? Data(), as: UTF8.self).split(separator: " ")
        let path = words.count > 1 ? String(words[1]) : "/"
        heard("\(words.first ?? "") \(path)")
        let (type, body) = answer(path)
        let moved = type == "location"
        let head =
          "HTTP/1.1 \(moved ? "302 Found\r\nlocation: \(body)" : "200 OK")\r\nconnection: close\r\ncontent-type: \(type)\r\n"
          + "cache-control: max-age=600\r\ncontent-length: \(body.utf8.count)\r\n\r\n"
        connection.send(
          content: Data((head + body).utf8), completion: .contentProcessed { _ in connection.cancel() })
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

  func url(_ path: String) -> URL {
    URL(string: "http://localhost:\(port)\(path)")!
  }
}

private let quietSong = """
  (() => {
    const beats = 16000, wave = new DataView(new ArrayBuffer(44 + beats * 2));
    const word = (at, text) => [...text].forEach((c, i) => wave.setUint8(at + i, c.charCodeAt(0)));
    word(0, 'RIFF'); wave.setUint32(4, 36 + beats * 2, true); word(8, 'WAVEfmt ');
    wave.setUint32(16, 16, true); wave.setUint16(20, 1, true); wave.setUint16(22, 1, true);
    wave.setUint32(24, 8000, true); wave.setUint32(28, 16000, true);
    wave.setUint16(32, 2, true); wave.setUint16(34, 16, true);
    word(36, 'data'); wave.setUint32(40, beats * 2, true);
    for (let i = 0; i < beats; i++) wave.setInt16(44 + i * 2, i % 20 < 10 ? 20 : -20, true);
    window.song = new Audio(URL.createObjectURL(new Blob([wave], { type: 'audio/wav' })));
    song.loop = true;
    song.volume = 0.05;
    song.play();
    return 1;
  })()
  """

final class BrowserTests: XCTestCase {
  private var views: [BrowserView] = []

  override func setUp() { continueAfterFailure = false }

  override func tearDown() { views = [] }

  func made(_ events: @escaping (BrowserEvent) -> Void = { _ in }) -> BrowserView {
    let view = BrowserView(
      frame: NSRect(x: 0, y: 0, width: 800, height: 600),
      configuration: BrowserView.configuration(store: .nonPersistent()), events: events)
    views.append(view)
    return view
  }

  func spin(_ what: String, until done: () -> Bool, line: UInt = #line) {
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

  func load(_ url: URL, in view: BrowserView, line: UInt = #line) {
    let loaded = view.load(URLRequest(url: url))
    XCTAssertNotNil(loaded, line: line)
    spin("the page loads", until: { !view.isLoading && view.url == url }, line: line)
  }

  @discardableResult
  func asks(
    _ script: String, _ view: WKWebView, in world: WKContentWorld = .page, line: UInt = #line
  ) -> Any? {
    var answer: Result<Any, Error>?
    view.evaluateJavaScript(script, in: nil, in: world) { answer = $0 }
    spin("the page answers", until: { answer != nil }, line: line)
    guard case .success(let value) = answer else {
      XCTFail("\(script): \(String(describing: answer))", line: line)
      return nil
    }
    return value
  }

  private func open(_ id: Int64, _ profile: String, in views: BrowserViews) -> BrowserView? {
    var fault: BrowserFault?
    views.call("open", ["id": id, "profile": profile]) {
      if case .failure(let failure) = $0 { fault = failure }
    }
    XCTAssertEqual(views.view(id) == nil, fault != nil)
    return views.view(id)
  }

  private func done(
    _ method: String, _ args: [String: Any], in views: BrowserViews, line: UInt = #line
  ) -> BrowserFault? {
    var answer: BrowserFault??
    views.call(method, args) {
      if case .failure(let fault) = $0 { answer = .some(fault) } else { answer = .some(nil) }
    }
    spin("\(method) ends", until: { answer != nil }, line: line)
    return answer ?? nil
  }

  func testEachProfileKeepsItsOwnSignInsAndLosesThemOnlyWhenCleared() throws {
    guard BrowserProfiles.supported else { throw XCTSkip("Profiles need macOS 14.") }
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let page = pages.url("/")
    let work = UUID().uuidString
    let home = UUID().uuidString
    let views = BrowserViews { _, _, _ in }
    let read = "document.cookie + '|' + (localStorage.getItem('who') || '')"
    func shown(_ id: Int64, _ profile: String) throws -> BrowserView {
      let view = try XCTUnwrap(open(id, profile, in: views))
      load(page, in: view)
      return view
    }
    try autoreleasepool {
      let first = try shown(1, work)
      asks("document.cookie = 'who=ada; max-age=600'; localStorage.setItem('who', 'ada')", first)
      XCTAssertEqual(asks(read, try shown(2, work)) as? String, "who=ada|ada")
      XCTAssertEqual(asks(read, try shown(3, home)) as? String, "|")
      XCTAssertEqual(asks(read, try shown(4, "incognito")) as? String, "|")

      XCTAssertNil(done("clearProfile", ["profile": home], in: views))
      XCTAssertEqual(asks(read, try shown(5, work)) as? String, "who=ada|ada")
      XCTAssertNotNil(done("deleteProfile", ["profile": work], in: views))
      XCTAssertNil(done("clearProfile", ["profile": work], in: views))
      XCTAssertEqual(asks(read, try shown(6, work)) as? String, "|")
      for id in Int64(1)...6 { views.call("close", ["id": id]) { _ in } }
    }
    for profile in [work, home] {
      spin("the closed profile goes") {
        self.done("deleteProfile", ["profile": profile], in: views) == nil
      }
      XCTAssertNil(done("deleteProfile", ["profile": profile], in: views), "again is no error")
    }
  }

  func testIncognitoTabsShareOneMemoryAndNothingOfItIsWritten() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let page = pages.url("/")
    let views = BrowserViews { _, _, _ in }
    let first = try XCTUnwrap(open(1, "incognito", in: views))
    XCTAssertFalse(first.configuration.websiteDataStore.isPersistent)
    load(page, in: first)
    asks("document.cookie = 'who=ada; max-age=600'", first)
    let second = try XCTUnwrap(open(2, "incognito", in: views))
    load(page, in: second)
    XCTAssertEqual(asks("document.cookie", second) as? String, "who=ada")
    let later = try XCTUnwrap(open(1, "incognito", in: BrowserViews { _, _, _ in }))
    load(page, in: later)
    XCTAssertEqual(asks("document.cookie", later) as? String, "")
  }

  func testAPageNeverOpensInAnotherProfileThanTheOneItNames() {
    let views = BrowserViews { _, _, _ in }
    for profile in ["", "Default", "work", "00000000-0000-0000-0000-000000000000"] {
      XCTAssertNil(open(1, profile, in: views), profile)
      XCTAssertNotNil(done("clearProfile", ["profile": profile], in: views))
      XCTAssertNotNil(done("deleteProfile", ["profile": profile], in: views))
    }
    XCTAssertNotNil(done("open", ["id": Int64(1)], in: views))
  }

  func testClearingLeavesNoKindOfStorageOut() throws {
    let every = WKWebsiteDataStore.allWebsiteDataTypes()
    XCTAssertEqual(browserData("all"), every)
    let cookies = try XCTUnwrap(browserData("cookies"))
    let cache = try XCTUnwrap(browserData("cache"))
    XCTAssertTrue(every.isSubset(of: cookies.union(cache)))
    if #available(macOS 13.0, *) {
      XCTAssertTrue(cookies.contains(WKWebsiteDataTypeFileSystem))
    }
    XCTAssertTrue(cookies.contains(WKWebsiteDataTypeWebSQLDatabases))
    XCTAssertFalse(cookies.contains(WKWebsiteDataTypeDiskCache))
    XCTAssertTrue(cookies.contains(WKWebsiteDataTypeCookies))
    XCTAssertFalse(cache.contains(WKWebsiteDataTypeCookies))
    XCTAssertNil(browserData("sites"))
  }

  func testThePageCannotReachLiquidsChannels() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    var heard: [BrowserEvent] = []
    let view = made { heard.append($0) }
    load(pages.url("/"), in: view)
    let reach = "['press', 'keys', 'pick'].filter((name) => window.webkit?.messageHandlers?.[name]).length"
    XCTAssertEqual(asks(reach, view) as? Int, 0)
    XCTAssertEqual(asks(reach, view, in: browserWorld) as? Int, 3)
    var ran = false
    view.run("webkit.messageHandlers.keys.postMessage('find')") { _ in ran = true }
    spin("the message arrives", until: { ran && heard.contains(.message("keys", "find")) })
  }

  func testAPageTellsWhereItIsAndWhyItFailed() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    var told: [BrowserStatus] = []
    let view = made { if case .status(let status) = $0 { told.append(status) } }
    load(pages.url("/a"), in: view)
    spin("the end is told", until: { told.contains { $0.finished } })
    XCTAssertTrue(try XCTUnwrap(told.first).loading)
    let ended = try XCTUnwrap(told.last { $0.finished })
    XCTAssertEqual(ended.url, pages.url("/a").absoluteString)
    XCTAssertNil(ended.failure)
    spin("the title is told", until: { told.last?.title == "Docs" })
    load(pages.url("/b"), in: view)
    XCTAssertTrue(try XCTUnwrap(told.last).back)
    told = []
    let gone = try LocalPages { _ in ("text/html", "") }.url("/gone")
    view.load(URLRequest(url: gone))
    spin("the failure is told", until: { told.contains { $0.failure != nil } })
    let failed = try XCTUnwrap(told.last { $0.failure != nil })
    XCTAssertEqual(failed.failure?.code, NSURLErrorCannotConnectToHost)
    XCTAssertEqual(failed.failure?.url, gone.absoluteString)
    XCTAssertFalse(failed.loading)
  }

  func testAPageThatPlaysSoundSaysSoAndIsMutedAlone() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Song</title>") }
    var heard: [Int64: [Bool]] = [:]
    let views = BrowserViews { method, args, _ in
      if method == "audible", let id = args["id"] as? Int64 {
        heard[id, default: []].append(args["on"] as? Bool == true)
      }
    }
    let shown = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: .borderless,
      backing: .buffered, defer: false)
    shown.isReleasedWhenClosed = false
    defer { shown.close() }
    let playing = try XCTUnwrap(open(1, "incognito", in: views))
    let other = try XCTUnwrap(open(2, "incognito", in: views))
    shown.contentView = playing
    shown.orderFrontRegardless()
    load(pages.url("/"), in: playing)
    asks(quietSong, playing)
    spin("the sound is told", until: { heard[1]?.last == true })
    let muted = { (view: BrowserView) in view.value(forKey: "_mediaMutedState") as? Int }
    XCTAssertNil(done("mute", ["id": Int64(1), "on": true], in: views))
    XCTAssertEqual(muted(playing), 1)
    XCTAssertEqual(muted(other), 0)
    XCTAssertEqual(asks("song.paused || song.muted", playing) as? Bool, false)
    XCTAssertNil(done("mute", ["id": Int64(1), "on": false], in: views))
    XCTAssertEqual(muted(playing), 0)
    asks("song.pause(); 1", playing)
    spin("the silence is told", until: { heard[1]?.last == false })
    XCTAssertNil(heard[2])
    XCTAssertNotNil(done("mute", ["id": Int64(9), "on": true], in: views))
  }

  func testAStatusNamesEachAddressWithItsOwnPort() throws {
    let silent = try NWListener(using: .tcp, on: .any)
    var held: [NWConnection] = []
    silent.newConnectionHandler = {
      held.append($0)
      $0.start(queue: .main)
    }
    silent.start(queue: .main)
    defer { silent.cancel() }
    spin("the silent server listens", until: { (silent.port?.rawValue ?? 0) != 0 })
    let picture = "http://localhost:\(silent.port!.rawValue)/"
    let pages = try LocalPages { _ in ("text/html", "<img src='\(picture)'>") }
    var told: [BrowserStatus] = []
    let view = made { if case .status(let status) = $0 { told.append(status) } }
    view.show(pages.url("/"), by: .person)
    spin("the page waits for its picture", until: { !held.isEmpty })
    view.limit(LoopbackReach(to: pages.url("/")))
    let gone = try LocalPages { _ in ("text/html", "") }.url("/gone")
    told = []
    view.show(gone, by: .person)
    spin("the failure is told", until: { told.contains { $0.failure != nil } })
    let failed = try XCTUnwrap(told.last { $0.failure != nil })
    XCTAssertEqual(failed.reach, LoopbackReach(to: pages.url("/")))
    XCTAssertEqual(failed.failure?.url, gone.absoluteString)
    XCTAssertEqual(failed.failure?.reach, LoopbackReach(to: gone))
    for status in told where status.wished == gone.absoluteString {
      XCTAssertEqual(status.wishedReach, LoopbackReach(to: gone))
    }
    XCTAssertTrue(told.contains { $0.wished == gone.absoluteString })
  }

  func testAStoppedLoadEndsWithoutAPage() throws {
    let listener = try NWListener(using: .tcp, on: .any)
    var held: [NWConnection] = []
    listener.newConnectionHandler = {
      held.append($0)
      $0.start(queue: .main)
    }
    listener.start(queue: .main)
    defer { listener.cancel() }
    spin("the server listens", until: { listener.port?.rawValue ?? 0 != 0 })
    var told: [BrowserStatus] = []
    let view = made { if case .status(let status) = $0 { told.append(status) } }
    let port = try XCTUnwrap(listener.port).rawValue
    view.load(URLRequest(url: try XCTUnwrap(URL(string: "http://localhost:\(port)/"))))
    spin("the load waits for the server", until: { told.last?.loading == true && !held.isEmpty })
    view.stop()
    XCTAssertEqual(told.last?.loading, false)
    XCTAssertNil(told.last?.failure)
  }

  func testAPageAndItsFramesShowWebPagesOnly() {
    for address in ["https://example.com/docs", "http://localhost:5173/", "about:blank"] {
      XCTAssertTrue(mayShow(URL(string: address)), address)
    }
    for address in [
      "file:///etc/hosts", "data:text/html,hi", "javascript:alert(1)", "mailto:a@example.com",
      "https:///x", "blob:https://example.com/1",
    ] {
      XCTAssertFalse(mayShow(URL(string: address)), address)
    }
    XCTAssertFalse(mayShow(nil))
    XCTAssertFalse(mayShow(URL(string: "about:srcdoc")))
    XCTAssertTrue(mayShow(URL(string: "about:srcdoc"), inFrame: true))
  }

  func testAPageKeepsItsZoomAndLaysOutAtTheWidthItIsScaledFrom() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let view = made()
    view.zoom = 2
    load(pages.url("/a"), in: view)
    XCTAssertEqual(asks("innerWidth", view) as? Int, 400)
    load(pages.url("/b"), in: view)
    XCTAssertEqual(asks("innerWidth", view) as? Int, 400)
    view.zoom = 1
    view.layoutWidth = 1600
    XCTAssertEqual(view.pageZoom, 0.5)
    spin("the page is laid out again", until: { asks("innerWidth", view) as? Int == 1600 })
    view.setFrameSize(NSSize(width: 400, height: 300))
    XCTAssertEqual(view.pageZoom, 0.25)
    XCTAssertEqual(view.layoutSize, NSSize(width: 1600, height: 1200))
    view.layoutWidth = nil
    XCTAssertEqual(view.pageZoom, 1)
  }

  func testAPictureOfAZoomedPageTakesTheMarkedArea() throws {
    let pages = try LocalPages { _ in
      ("text/html", "<body style='margin:0'><div style='width:50px;height:30px;background:red'>")
    }
    let view = made()
    view.zoom = 2
    load(pages.url("/"), in: view)
    var png: Data?
    view.picture(of: CGRect(x: 0, y: 0, width: 50, height: 30)) { data, _ in png = data }
    spin("the picture is taken", until: { png != nil })
    let image = try XCTUnwrap(NSBitmapImageRep(data: try XCTUnwrap(png)))
    XCTAssertEqual(Double(image.pixelsWide) / Double(image.pixelsHigh), 5 / 3, accuracy: 0.05)
    let edge = try XCTUnwrap(image.colorAt(x: image.pixelsWide - 3, y: image.pixelsHigh - 3))
    XCTAssertGreaterThan(edge.redComponent, 0.8)
    XCTAssertLessThan(edge.greenComponent, 0.3)
    var refused: String?
    view.picture(of: CGRect(x: 900, y: 0, width: 50, height: 30)) { refused = $1 }
    XCTAssertEqual(refused, "The marked area is not on screen.")
  }

  func testAHardReloadFetchesWhatTheCacheHolds() throws {
    let pages = try LocalPages {
      $0 == "/" ? ("text/html", "<script src='/a.js'></script>") : ("text/javascript", "1")
    }
    let view = made()
    load(pages.url("/"), in: view)
    XCTAssertEqual(pages.asked.filter { $0 == "GET /a.js" }.count, 1)
    view.reloadFromOrigin()
    spin("the script is fetched again", until: { pages.asked.filter { $0 == "GET /a.js" }.count == 2 })
  }

  func testTheInspectorOpensInItsOwnWindowAndLeavesThePageItsSize() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let view = made()
    let window = NSWindow(
      contentRect: view.frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView?.addSubview(view)
    window.orderFront(nil)
    defer { window.close() }
    load(pages.url("/"), in: view)
    let size = view.frame.size
    XCTAssertTrue(view.inspect())
    let inspectors = { NSApp.windows.filter { $0.className.contains("Inspector") } }
    spin("the inspector opens", until: { !inspectors().isEmpty })
    defer { inspectors().forEach { $0.close() } }
    XCTAssertEqual(view.frame.size, size)
  }

  func testThePageSeesSafarisName() throws {
    let view = made()
    let name = try XCTUnwrap(asks("navigator.userAgent", view) as? String)
    XCTAssertNotNil(name.range(of: #" Version/\d+(\.\d+)* Safari/605\.1\.15$"#, options: .regularExpression), name)
  }

  private func press(_ view: BrowserView, at point: NSPoint, line: UInt = #line) throws {
    let window = try XCTUnwrap(view.window, line: line)
    for kind in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
      let event = try XCTUnwrap(
        NSEvent.mouseEvent(
          with: kind, location: view.convert(point, to: nil), modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
      if kind == .leftMouseDown {
        view.guardian.press.note(event)
        view.mouseDown(with: event)
      } else {
        view.mouseUp(with: event)
      }
    }
  }

  private final class Popups {
    var views: BrowserViews!
    var asked: [[String: Any]] = []
    var told: [(method: String, args: [String: Any])] = []
    var answer: Any?
    var waits = false
    var replies: [() -> Void] = []
    let window: NSWindow
    let page: BrowserView

    init(answer: Any?) throws {
      self.answer = answer
      window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 800, height: 600), styleMask: [.titled],
        backing: .buffered, defer: false)
      window.isReleasedWhenClosed = false
      var hear: (String, [String: Any], ((Any?) -> Void)?) -> Void = { _, _, _ in }
      views = BrowserViews { hear($0, $1, $2) }
      views.call("open", ["id": Int64(1), "profile": "default"]) { _ in }
      page = try XCTUnwrap(views.view(1))
      page.frame = window.contentView!.bounds
      window.contentView?.addSubview(page)
      window.orderFront(nil)
      hear = { [unowned self] method, args, reply in
        told.append((method, args))
        if method == "popup" { asked.append(args) }
        let give = { [unowned self] in
          reply?(self.answer)
          return ()
        }
        waits && reply != nil ? replies.append(give) : give()
      }
    }

    convenience init(_ place: String, opener: URL) throws {
      try self.init(answer: ["place": place, "remote": true])
      page.show(opener, by: .person)
    }

    deinit { window.close() }

    var refusals: Int { told.filter { $0.args["kind"] as? String == "loopback" }.count }

    var popup: BrowserView? { (asked.last?["view"] as? Int64).flatMap { views.view($0) } }
  }

  private func button(_ script: String) -> String {
    "<title>Shop</title><body style='margin:0'>"
      + "<button style='width:300px;height:200px' onclick=\"\(script)\">Sign in</button>"
      + "<script>onmessage = (event) => { document.title = 'Signed in: ' + event.data }</script>"
  }

  private let onButton = NSPoint(x: 100, y: 100)

  func testASignInWindowAnswersThePageThatOpenedItAndCloses() throws {
    let pages = try LocalPages { path in
      path == "/"
        ? ("text/html", self.button("window.popup = window.open('/signin', 's', 'width=400,height=300')"))
        : (
          "text/html",
          "<title>Account</title><body style='margin:0'><button style='width:300px;height:200px' "
            + "onclick=\"opener.postMessage('ada', location.origin); window.close()\">Allow</button>"
        )
    }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the window is asked for", until: { shop.asked.count == 1 })
    XCTAssertEqual(shop.asked[0]["url"] as? String, pages.url("/signin").absoluteString)
    XCTAssertEqual(shop.asked[0]["asking"] as? String, pages.url("/").absoluteString)
    XCTAssertEqual(shop.asked[0]["window"] as? Bool, true)
    let popup = try XCTUnwrap(shop.popup)
    XCTAssertTrue(
      popup.configuration.websiteDataStore === shop.page.configuration.websiteDataStore)
    spin("the window shows the page", until: { popup.window?.subtitle == "Account" })
    let window = try XCTUnwrap(popup.window)
    XCTAssertEqual(window.title, "http://localhost:\(pages.port)")
    XCTAssertEqual(window.contentView?.frame.size, NSSize(width: 400, height: 300))
    XCTAssertFalse(window === shop.window)
    try press(popup, at: onButton)
    spin("the page is told", until: { shop.page.title == "Signed in: ada" })
    spin("the window closes", until: { !window.isVisible })
    XCTAssertTrue(
      shop.told.contains { $0.method == "windowClosed" && $0.args["id"] as? Int64 == 1 })
    XCTAssertNil(shop.popup)
  }

  func testAPageWithoutAPressGetsNoWindow() throws {
    let pages = try LocalPages { _ in ("text/html", self.button("")) }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    for script in ["open('/a', 'a', 'width=400') === null", "open('', 'b') === null"] {
      XCTAssertEqual(asks(script, shop.page) as? Bool, true, script)
    }
    XCTAssertTrue(shop.asked.isEmpty)
  }

  func testAnEmptyWindowIsFilledByThePageThatOpenedIt() throws {
    let pages = try LocalPages {
      $0 == "/"
        ? (
          "text/html",
          self.button(
            "window.popup = window.open('', 's', 'width=400,height=300'); popup.document.write('Wait'); "
              + "setTimeout(() => { popup.location = '/later' }, 200)")
        ) : ("text/html", "<title>Later</title>")
    }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the window is asked for", until: { shop.asked.count == 1 })
    XCTAssertNil(shop.asked[0]["url"])
    spin("the later page shows", until: { shop.popup?.window?.subtitle == "Later" })
    try autoreleasepool {
      XCTAssertEqual(try asks("opener !== null", XCTUnwrap(shop.popup)) as? Bool, true)
      shop.popup?.window?.performClose(nil)
    }
    spin("the page sees it closed", until: { asks("popup.closed", shop.page) as? Bool == true })
  }

  func testARefusedWindowLoadsNothing() throws {
    let pages = try LocalPages { _ in
      ("text/html", self.button("window.popup = window.open('/signin', 's', 'width=400')"))
    }
    let shop = try Popups(answer: nil)
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the page sees it closed", until: { asks("window.popup?.closed", shop.page) as? Bool == true })
    XCTAssertEqual(pages.asked, ["GET /"])
    XCTAssertNil(shop.popup)
  }

  func testANewTabWaitsUntilItIsLoadedAndKeepsItsRequestAndOpener() throws {
    let pages = try LocalPages { path in
      path == "/"
        ? (
          "text/html",
          self.button("window.popup = window.open('/tab')")
            + "<form id='f' method='post' action='/form' target='_blank' rel='opener'></form>"
        ) : ("text/html", "<title>Tab</title>")
    }
    let shop = try Popups(answer: ["place": "tab"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    XCTAssertEqual(shop.asked[0]["window"] as? Bool, false)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(pages.asked, ["GET /"])
    XCTAssertFalse(shop.told.contains { $0.method == "status" && $0.args["id"] as? Int64 != 1 })
    let tab = try XCTUnwrap(shop.popup)
    shop.views.call(
      "load", ["id": shop.asked[0]["view"]!, "url": pages.url("/tab").absoluteString]
    ) { _ in }
    spin("the tab loads", until: { tab.title == "Tab" })
    XCTAssertEqual(asks("opener !== null", tab) as? Bool, true)
    XCTAssertNil(tab.window)

    asks("document.querySelector('button').onclick = () => f.submit(); 0", shop.page)
    try press(shop.page, at: onButton)
    spin("the form's tab is asked for", until: { shop.asked.count == 2 })
    shop.views.call(
      "load", ["id": shop.asked[1]["view"]!, "url": pages.url("/form").absoluteString]
    ) { _ in }
    spin("the form is sent", until: { pages.asked.last == "POST /form" })
    XCTAssertEqual(pages.asked.count, 3)
    asks("popup.close()", shop.page)
    spin("the tab closes itself", until: { shop.told.contains { $0.method == "closed" } })
  }

  private func silent() throws -> (server: NWListener, url: String) {
    let server = try NWListener(using: .tcp, on: .any)
    var held: [NWConnection] = []
    server.newConnectionHandler = {
      held.append($0)
      $0.start(queue: .main)
    }
    server.start(queue: .main)
    spin("the server listens", until: { server.port?.rawValue ?? 0 != 0 })
    return (server, "http://127.0.0.1:\(try XCTUnwrap(server.port).rawValue)/")
  }

  func testAPageIsNamedOnlyByTheAddressItWasLoadedFrom() throws {
    let (server, bank) = try silent()
    defer { server.cancel() }
    let pages = try LocalPages { ("text/html", "<title>\($0)</title>") }
    var told: [BrowserStatus] = []
    let view = made { if case .status(let status) = $0 { told.append(status) } }
    let shop = pages.url("/shop").absoluteString
    let seen = { [unowned view] in
      let wanted = view.records.pending.map { "\($0.address ?? "none") by \($0.asker), \($0.state)" }
      return """
        shop \(shop), bank \(bank), address \(view.address ?? "none"), \
        committed \(view.records.committed.address ?? "none"), url \(view.url?.absoluteString ?? "none"), \
        pending \(wanted ?? "none"), loading \(view.isLoading) \(view.records.loading), told:
        \(told.map { "\($0)" }.joined(separator: "\n"))
        """
    }
    view.show(pages.url("/shop"), by: .person)
    XCTAssertNil(try XCTUnwrap(told.last).url, seen())
    XCTAssertEqual(told.last?.wished, shop, seen())
    spin("the page loads", until: { told.last?.title == "/shop" })
    XCTAssertEqual(told.last?.url, shop, seen())
    XCTAssertNil(told.last?.wished, seen())
    let gone = try LocalPages { _ in ("text/html", "") }.url("/gone").absoluteString
    for away in [
      "location = '\(bank)'", "location = '\(gone)'", "location = 'data:text/html,Your password'",
      "location = URL.createObjectURL(new Blob(['Your password'], { type: 'text/html' }))",
      "history.pushState({}, '', '/pushed'); location = '\(bank)'", "location = '\(bank)'; setTimeout(() => { stop(); window.stopped = true }, 100)",
    ] {
      told = []
      asks("\(away); 0", view)
      RunLoop.main.run(until: Date().addingTimeInterval(0.3))
      for status in told {
        XCTAssertTrue([shop, pages.url("/pushed").absoluteString].contains(status.url), "\(away): \(seen())")
        XCTAssertNil(status.wished, "\(away): \(seen())")
      }
    }
    spin("the page stopped its load", until: { asks("window.stopped", view) as? Bool == true })
    XCTAssertEqual(view.address, pages.url("/pushed").absoluteString, seen())

    view.show(try XCTUnwrap(URL(string: bank)), by: .person)
    spin(
      "the person's load starts",
      until: { told.last?.wished == bank && view.records.pending?.state == .started })
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(told.last?.wished, bank, seen())
    XCTAssertEqual(told.last?.loading, true, seen())
    XCTAssertEqual(told.last?.url, pages.url("/pushed").absoluteString, seen())
    asks("location = '/own'; 0", view)
    spin("the page went elsewhere", until: { told.last?.title == "/own" })
    XCTAssertNil(told.last?.wished, seen())
    view.show(try XCTUnwrap(URL(string: bank)), by: .person)
    view.stop()
    XCTAssertNil(told.last?.wished, seen())
    XCTAssertEqual(told.last?.url, pages.url("/own").absoluteString, seen())
    view.show(try XCTUnwrap(URL(string: "about:blank")), by: .person)
    spin("the empty page shows", until: { told.last?.finished == true && view.address == blankPage })
  }

  func testATabFilledByItsOpenerNeverNamesTheAddressItWasOpenedFor() throws {
    let (server, bank) = try silent()
    defer { server.cancel() }
    let pages = try LocalPages { _ in
      (
        "text/html",
        self.button("window.popup = window.open('\(bank)'); popup.document.write('Your password')")
      )
    }
    let shop = try Popups(answer: ["place": "tab"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    let id = try XCTUnwrap(shop.asked[0]["view"] as? Int64)
    XCTAssertEqual(shop.asked[0]["url"] as? String, bank)
    shop.views.call("load", ["id": id, "url": bank]) { _ in }
    RunLoop.main.run(until: Date().addingTimeInterval(0.5))
    let told = { shop.told.filter { $0.method == "status" && $0.args["id"] as? Int64 == id } }
    let seen = { "bank \(bank), told:\n" + told().map { "\($0.args)" }.joined(separator: "\n") }
    XCTAssertEqual(told().last?.args["loading"] as? Bool, false, seen())
    XCTAssertEqual(told().last?.args["url"] as? String, pages.url("/").absoluteString, seen())
    asks("popup.location = '\(bank)'; 0", shop.page)
    spin("the tab loads", until: { told().last?.args["loading"] as? Bool == true })
    asks("popup.document.body.innerHTML = 'Your password'; 0", shop.page)
    XCTAssertFalse(told().contains { ($0.args["url"] as? String)?.contains("127.0.0.1") ?? false }, seen())
    XCTAssertFalse(told().contains { $0.args["wished"] != nil }, seen())
  }

  func testAPageThatWasOpenedReachesOnlyTheLoopbackPortItMay() throws {
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    var goes = ""
    let pages = try LocalPages { path in
      switch path {
      case "/": return ("text/html", self.button("window.popup = window.open('', 's', 'width=400')"))
      case "/away": return ("location", goes)
      default: return ("text/html", "<title>\(path)</title>")
      }
    }
    goes = other.url("/secret").absoluteString
    let shop = try Popups("window", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the window shows", until: { shop.popup?.window != nil })
    asks("popup.location = '/fine'; 0", shop.page)
    spin("its own port loads", until: { shop.popup?.window?.subtitle == "/fine" })
    for away in ["popup.location = '\(goes)'", "popup.location = '/away'"] {
      let before = shop.refusals
      asks("\(away); 0", shop.page)
      spin("the refusal is told", until: { shop.refusals > before })
      XCTAssertEqual(shop.popup?.address, pages.url("/fine").absoluteString)
      asks("popup.location = '/fine?'; 0", shop.page)
      spin("another page loads", until: { shop.popup?.address?.hasSuffix("/fine?") == true })
      asks("popup.location = '/fine'; 0", shop.page)
      spin("the page is back", until: { shop.popup?.address?.hasSuffix("/fine") == true })
    }
    XCTAssertTrue(other.asked.isEmpty)

    shop.answer = ["place": "tab", "remote": true]
    asks("popup.close(); document.querySelector('button').onclick = () => { popup = open('/a') }; 0", shop.page)
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 2 })
    let tab = try XCTUnwrap(shop.popup)
    let load = { (url: String) in
      shop.views.call(
        "load", ["id": shop.asked[1]["view"]!, "url": url, "person": true]
      ) { _ in }
    }
    load(pages.url("/a").absoluteString)
    spin("the person's address loads", until: { tab.title == "/a" })
    let before = shop.refusals
    asks("popup.location = '\(goes)'; 0", shop.page)
    spin("the refusal is told", until: { shop.refusals > before })
    XCTAssertTrue(other.asked.isEmpty)
    load(goes)
    spin("the person opens the other port", until: { tab.title == "Other" })
  }

  func testAFrameOfAnOpenedPageReachesOnlyTheLoopbackPortItsPageMay() throws {
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    let pages = try LocalPages {
      ("text/html", $0 == "/" ? self.button("window.popup = window.open('/a', 's', 'width=400')") : $0)
    }
    let shop = try Popups("window", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the window shows", until: { shop.popup?.address == pages.url("/a").absoluteString })
    let popup = try XCTUnwrap(shop.popup)
    let frame = { (url: URL) in
      "{ const frame = document.createElement('iframe'); frame.src = '\(url)'; document.body.append(frame) }; 0"
    }
    asks(frame(pages.url("/own")), popup)
    spin("a frame of its own port loads", until: { pages.asked.contains("GET /own") })
    asks(frame(other.url("/secret")), popup)
    let refused = { shop.told.filter { $0.args["kind"] as? String == "loopback" }.map { $0.args["url"] as? String } }
    spin("the refusal is told", until: { !refused().isEmpty })
    XCTAssertEqual(refused(), [other.url("/secret").absoluteString])
    XCTAssertTrue(other.asked.isEmpty)

    asks("frames[0].name = 'own'; frames[0].location = '\(other.url("/again"))'; 0", popup)
    asks("frames[0].location = '\(pages.url("/later"))'; 0", popup)
    spin("the frame goes on", until: { pages.asked.contains("GET /later") })
    XCTAssertTrue(other.asked.isEmpty)
  }

  func testAFailedLoadLeavesThePageItsPort() throws {
    let pages = try LocalPages {
      ("text/html", $0 == "/" ? self.button("window.popup = window.open('/a')") : "<title>\($0)</title>")
    }
    let shop = try Popups("tab", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    let id = try XCTUnwrap(shop.asked[0]["view"] as? Int64)
    let tab = try XCTUnwrap(shop.popup)
    shop.views.call("load", ["id": id, "url": pages.url("/a").absoluteString]) { _ in }
    spin("the tab shows its page", until: { tab.title == "/a" })
    let told = { shop.told.filter { $0.method == "status" && $0.args["id"] as? Int64 == id } }
    shop.told = []
    shop.views.call("load", ["id": id, "url": "http://gone.invalid/", "person": true]) { _ in }
    spin("the load fails", until: { told().contains { $0.args["code"] != nil } })
    XCTAssertEqual(told().last?.args["reach"] as? [String: Int], ["port": Int(pages.port)])
    asks("location = '/b'; 0", tab)
    spin("its own port still loads", until: { tab.title == "/b" })
  }

  private final class Answer: NSObject, WKNavigationDelegate {
    private let guardian: BrowserGuard
    private let address: URL
    private(set) var give: (() -> Void)?

    init(to address: URL, on view: BrowserView) {
      guardian = view.guardian
      self.address = address
      super.init()
      view.navigationDelegate = self
    }

    override func responds(to selector: Selector!) -> Bool {
      super.responds(to: selector) || guardian.responds(to: selector)
    }

    override func forwardingTarget(for selector: Selector!) -> Any? { guardian }

    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      preferences: WKWebpagePreferences,
      decisionHandler: @escaping @MainActor (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
    ) {
      guardian.webView(webView, decidePolicyFor: action, preferences: preferences) { policy, preferences in
        guard action.request.url == self.address else { return decisionHandler(policy, preferences) }
        self.give = {
          self.give = nil
          decisionHandler(policy, preferences)
        }
      }
    }
  }

  func testAPageThatMovesBeforeThePersonsLoadStartsEndsIt() throws {
    let (server, hanging) = try silent()
    defer { server.cancel() }
    let pages = try LocalPages { path in
      ("text/html", "<title>\(path)</title>" + (path.hasPrefix("/p") ? "<img src='\(hanging)'>" : ""))
    }
    let typed = pages.url("/typed")
    var last: BrowserStatus?
    let view = made { if case .status(let status) = $0 { last = status } }
    let answer = Answer(to: typed, on: view)
    for (page, moves) in [
      ("/p1", "location = '/p1'"), ("/p2", "setTimeout(() => { location = '/p2' })"),
    ] {
      load(pages.url("/a"), in: view)
      let before = pages.asked.count
      view.show(typed, by: .person)
      XCTAssertEqual(last?.wished, typed.absoluteString)
      view.evaluateJavaScript("\(moves); 0") { _, _ in }
      spin("the page's own page shows", until: { last?.url == pages.url(page).absoluteString })
      try XCTUnwrap(answer.give)()
      RunLoop.main.run(until: Date().addingTimeInterval(0.3))
      XCTAssertEqual(Array(pages.asked[before...]), ["GET \(page)"], "the person's load never started")
      XCTAssertTrue(view.isLoading, "the picture hangs")
      XCTAssertNil(last?.wished)
      view.show(pages.url("/again"), by: .person)
      spin("the next load shows", until: { last?.title == "/again" })
    }
  }

  func testAPageThatMovesOnlyOnceThePersonsPageShowsNeverMoves() throws {
    var last: BrowserStatus?
    let pages = try LocalPages { path in
      ("text/html", path.hasPrefix("/shown") ? "\(last?.title == "/typed")" : "<title>\(path)</title>")
    }
    let typed = try XCTUnwrap(URL(string: "http://127.0.0.1:\(pages.port)/typed"))
    let view = made { if case .status(let status) = $0 { last = status } }
    load(pages.url("/a"), in: view)
    let answer = Answer(to: typed, on: view)
    view.show(typed, by: .person)
    view.evaluateJavaScript(
      """
      location = '/p'
      for (let time = 0, shown = 'false'; shown !== 'true'; time++) {
        const ask = new XMLHttpRequest()
        ask.open('GET', `/shown?${time}`, false)
        ask.send()
        shown = ask.responseText
      }
      """) { _, _ in }
    spin(
      "the page has set its move",
      until: { answer.give != nil && pages.asked.last?.hasPrefix("GET /shown") == true })
    try XCTUnwrap(answer.give)()
    spin("the person's page shows", until: { last?.title == "/typed" && last?.loading == false })
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(
      pages.asked.filter { !$0.hasPrefix("GET /shown") }, ["GET /a", "GET /typed"],
      "the page's move never started")
    XCTAssertEqual(last?.url, typed.absoluteString)
    XCTAssertNil(last?.wished)
    XCTAssertEqual(last?.loading, false)
    XCTAssertNil(view.records.pending)
  }

  func testBackAndForwardBringThePortOfTheirOwnPage() throws {
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    let pages = try LocalPages { path in
      switch path {
      case "/": return ("text/html", self.button("window.popup = window.open('/a')"))
      case "/a": return ("location", "/landed")
      default: return ("text/html", "<title>\(path)</title>")
      }
    }
    let shop = try Popups("tab", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    XCTAssertEqual(shop.asked[0]["relay"] as? Int, Int(pages.port))
    let id = try XCTUnwrap(shop.asked[0]["view"] as? Int64)
    let tab = try XCTUnwrap(shop.popup)
    let port = { tab.records.reach.port }
    let goes = { (method: String, address: String) in
      shop.views.call(method, ["id": id]) { _ in }
      self.spin("\(method) to \(address)", until: { tab.address == address && !tab.records.loading })
    }
    let opens = { (address: String) in
      shop.views.call("load", ["id": id, "url": address, "person": true]) { _ in }
      self.spin("\(address) shows", until: { tab.address == address && !tab.records.loading })
    }
    let own = pages.url("/landed").absoluteString
    shop.views.call("load", ["id": id, "url": pages.url("/a").absoluteString]) { _ in }
    spin("the opened page shows", until: { tab.address == own && !tab.records.loading })
    XCTAssertEqual(port(), Int(pages.port))
    opens(blankPage)
    XCTAssertNil(port())
    let elsewhere = other.url("/").absoluteString
    opens(elsewhere)
    XCTAssertEqual(port(), Int(other.port))
    goes("back", blankPage)
    XCTAssertNil(port())
    goes("back", own)
    XCTAssertEqual(port(), Int(pages.port))
    goes("forward", blankPage)
    XCTAssertNil(port())
    let before = shop.refusals
    asks("location = '\(own)?'; 0", tab)
    spin("the refusal is told", until: { shop.refusals > before })
    XCTAssertFalse(pages.asked.contains("GET /landed?"))
    asks("history.back(); 0", tab)
    spin("the page went back itself", until: { tab.address == own && !tab.records.loading })
    XCTAssertEqual(port(), Int(pages.port))
    asks("history.pushState({}, '', '/pushed'); 0", tab)
    spin("the pushed address shows", until: { tab.address?.hasSuffix("/pushed") == true })
    XCTAssertEqual(port(), Int(pages.port))
    opens(elsewhere)
    goes("back", pages.url("/pushed").absoluteString)
    XCTAssertEqual(port(), Int(pages.port))
  }

  func testAPageOpensWithThePortOfTheEntryThatOpenedIt() throws {
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    let pages = try LocalPages { _ in
      ("text/html", self.button("window.popup = window.open('https://a.invalid/')"))
    }
    let shop = try Popups("tab", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    shop.page.show(other.url("/"), by: .person)
    spin("the other port shows", until: { shop.page.title == "Other" && !shop.page.records.loading })
    shop.views.call("back", ["id": Int64(1)]) { _ in }
    spin("the page is back", until: { shop.page.title == "Shop" && !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    XCTAssertEqual(shop.asked[0]["relay"] as? Int, Int(pages.port))
    XCTAssertEqual(shop.popup?.records.reach.port, Int(pages.port))
    XCTAssertEqual(shop.popup?.records.limited, true)
  }

  func testAnEmptyWindowClosesOnlyWhenItsOwnPageIsRefused() throws {
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    let pages = try LocalPages { _ in
      (
        "text/html",
        self.button(
          "window.popup = window.open('', 's', 'width=400'); popup.document.body.append('Wait')")
      )
    }
    let shop = try Popups("window", opener: pages.url("/"))
    spin("the opener shows", until: { !shop.page.records.loading })
    try press(shop.page, at: onButton)
    spin("the window shows", until: { shop.popup?.window != nil })
    let window = try XCTUnwrap(shop.popup?.window)
    asks(
      "{ const frame = popup.document.createElement('iframe'); frame.src = '\(other.url("/"))'; "
        + "popup.document.body.append(frame) }; 0", shop.page)
    spin("the frame is refused", until: { shop.refusals == 1 })
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    XCTAssertTrue(window.isVisible)
    XCTAssertEqual(asks("popup.document.body.innerText.trim()", shop.page) as? String, "Wait")
    asks("popup.location = '\(other.url("/"))'; 0", shop.page)
    spin("the window closes", until: { !window.isVisible })
    XCTAssertTrue(other.asked.isEmpty)
  }

  func testAnAddressOnlyThePageAskedForIsNeverNamedAsThePersons() throws {
    let (server, bank) = try silent()
    defer { server.cancel() }
    let pages = try LocalPages { _ in
      (
        "text/html",
        self.button(
          "window.popup = window.open('\(bank)'); popup.document.write('Your password'); popup.location = '/other'")
      )
    }
    let shop = try Popups(answer: ["place": "tab"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.asked.count == 1 })
    spin(
      "the page's last move waits",
      until: { shop.popup?.guardian.held?.contains { $0.url?.path == "/other" } == true })
    let id = try XCTUnwrap(shop.asked[0]["view"] as? Int64)
    let told = { shop.told.filter { $0.method == "status" && $0.args["id"] as? Int64 == id } }
    shop.views.call("load", ["id": id, "url": bank]) { _ in }
    spin("the tab goes where its page sent it last", until: { pages.asked.last == "GET /other" })
    XCTAssertFalse(told().isEmpty)
    XCTAssertFalse(told().contains { $0.args["wished"] != nil })
    asks("popup.document.body.innerHTML = 'Your password'; 0", shop.page)
    shop.views.call("load", ["id": id, "url": bank]) { _ in }
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(told().last?.args["loading"] as? Bool, true)
    XCTAssertFalse(told().contains { $0.args["wished"] != nil })
    shop.views.call("load", ["id": id, "url": bank, "person": true]) { _ in }
    XCTAssertEqual(told().last?.args["wished"] as? String, bank)
  }

  func testAMoveInsideTheDocumentEndsTheLoad() throws {
    let pages = try LocalPages { ("text/html", "<title>\($0)</title>") }
    let shop = try Popups(answer: ["accept": true, "text": "", "silence": true])
    let page = pages.url("/a").absoluteString
    load(pages.url("/a"), in: shop.page)
    XCTAssertEqual(asks("confirm('One')", shop.page) as? Bool, true)
    let last = { shop.told.last { $0.method == "status" }?.args }
    let shows = { (address: String) in
      last()?["url"] as? String == address && last()?["wished"] == nil
        && last()?["loading"] as? Bool == false
    }
    shop.views.call("load", ["id": Int64(1), "url": "\(page)#one", "person": true]) { _ in }
    spin("the fragment shows", until: { shows("\(page)#one") })
    asks("history.pushState({}, '', '/b'); 0", shop.page)
    spin("the pushed address shows", until: { shows(pages.url("/b").absoluteString) })
    XCTAssertNil(done("back", ["id": Int64(1)], in: shop.views))
    spin("the page is back", until: { shows("\(page)#one") })
    XCTAssertFalse(shop.page.records.loading)
    asks("window.old = true; setTimeout(() => location.reload()); 0", shop.page)
    spin("the page loads itself again", until: { asks("!window.old", shop.page) as? Bool == true })
    XCTAssertEqual(asks("confirm('Two')", shop.page) as? Bool, false)
    XCTAssertEqual(dialogs(shop).count, 1)
  }

  func testSilenceEndsWhereThePersonGoesToAnotherOrigin() throws {
    let (server, hanging) = try silent()
    defer { server.cancel() }
    let other = try LocalPages { _ in ("text/html", "<title>Other</title>") }
    var goes = ""
    let pages = try LocalPages { path in
      ("text/html", "<title>\(path)</title>" + self.button("location = '\(goes)'") + "<img src='\(hanging)'>")
    }
    goes = pages.url("/next").absoluteString
    let shop = try Popups(answer: ["accept": true, "text": "", "silence": true])
    let show = { (url: URL) in
      _ = shop.page.load(URLRequest(url: url))
      self.spin("the page shows", until: { shop.page.address == url.absoluteString })
      self.spin("the button is there", until: { self.asks("document.images.length", shop.page) as? Int == 1 })
    }
    show(pages.url("/"))
    XCTAssertEqual(asks("confirm('One')", shop.page) as? Bool, true)
    try press(shop.page, at: onButton)
    spin("a page of the same origin shows", until: { shop.page.address == goes })
    XCTAssertEqual(asks("confirm('Two')", shop.page) as? Bool, false)
    goes = other.url("/").absoluteString
    show(pages.url("/last"))
    XCTAssertEqual(asks("confirm('Three')", shop.page) as? Bool, false)
    XCTAssertTrue(shop.page.isLoading, "the picture hangs")
    try press(shop.page, at: onButton)
    spin("another port shows", until: { shop.page.address == goes })
    XCTAssertEqual(asks("confirm('Four')", shop.page) as? Bool, true)
    XCTAssertEqual(dialogs(shop).count, 2)
  }

  func testLoopbackIsKnownInEveryForm() throws {
    for host in [
      "localhost", "LOCALHOST", "a.localhost", "localhost.", "127.0.0.1", "127.9.9.9", "0.0.0.0",
      "[::1]", "[::]", "[::ffff:127.0.0.1]", "2130706433",
    ] {
      XCTAssertTrue(isLoopback(try XCTUnwrap(URL(string: "http://\(host):5173/"))), host)
    }
    for host in ["example.com", "localhost.example.com", "10.0.0.1", "[2001:db8::1]", "128.0.0.1"] {
      XCTAssertFalse(isLoopback(try XCTUnwrap(URL(string: "http://\(host)/"))), host)
    }
  }

  func testAWindowClosedBeforeItHasItsPlaceNeverShows() throws {
    let pages = try LocalPages { _ in
      ("text/html", self.button("window.popup = window.open('/signin', 's', 'width=400')"))
    }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    for (place, tells) in [("window", "windowClosed"), ("tab", "closed")] {
      shop.answer = ["place": place]
      shop.waits = true
      try press(shop.page, at: onButton)
      spin("the window is asked for", until: { shop.replies.count == 1 })
      asks("window.closes = false; popup.close(); setTimeout(() => { closes = true }); 0", shop.page)
      spin("the window closes", until: { asks("closes", shop.page) as? Bool == true })
      shop.waits = false
      let windows = NSApp.windows.filter(\.isVisible).count
      shop.replies.removeFirst()()
      XCTAssertEqual(NSApp.windows.filter(\.isVisible).count, windows, place)
      XCTAssertEqual(shop.told.last?.method, tells)
      XCTAssertEqual(shop.told.filter { $0.method == tells }.count, 1)
    }
    XCTAssertEqual(pages.asked, ["GET /"])
  }

  func testEveryFrameOfAWaitingTabLoadsWhatItAskedForLast() throws {
    let pages = try LocalPages { path in
      path == "/"
        ? (
          "text/html",
          self.button(
            "window.popup = window.open(''); popup.document.write("
              + "'<iframe name=a src=/one></iframe><iframe name=b src=/two></iframe>'); "
              + "popup.document.close(); popup.frames[1].location = '/three'")
        ) : ("text/html", path)
    }
    let shop = try Popups(answer: ["place": "tab"])
    shop.waits = true
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the tab is asked for", until: { shop.replies.count == 1 })
    spin(
      "the page's last move waits",
      until: { shop.popup?.guardian.held?.contains { $0.url?.path == "/three" } == true })
    XCTAssertEqual(pages.asked, ["GET /"])
    shop.waits = false
    shop.replies.removeFirst()()
    let shown = "[0, 1].map((at) => popup.frames[at].document.body?.innerText).join()"
    spin("both frames load", until: { asks(shown, shop.page) as? String == "/one,/three" })
  }

  func testAWindowNamesOnlyAPageItReallyShows() throws {
    let (server, bank) = try silent()
    defer { server.cancel() }
    let pages = try LocalPages { _ in
      (
        "text/html",
        self.button(
          "window.popup = window.open('\(bank)', 's', 'width=400'); popup.document.write('Your password')")
      )
    }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the window shows", until: { shop.popup?.window != nil })
    let window = try XCTUnwrap(shop.popup?.window)
    asks("popup.location = '\(bank)'; 0", shop.page)
    RunLoop.main.run(until: Date().addingTimeInterval(0.5))
    XCTAssertFalse(window.title.contains("127.0.0.1"), window.title)
    shop.views.call("close", ["id": Int64(1)]) { _ in }
    XCTAssertFalse(window.isVisible)
  }

  private func dialogs(_ shop: Popups) -> [[String: Any]] {
    shop.told.filter { $0.method == "dialog" }.map(\.args)
  }

  func testAPagesDialogNamesItsHostAndGetsThePersonsAnswer() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let shop = try Popups(answer: ["accept": true, "text": "ada", "silence": false])
    load(pages.url("/"), in: shop.page)
    XCTAssertEqual(asks("alert('Saved\\u202e!'); 1", shop.page) as? Int, 1)
    XCTAssertEqual(asks("confirm('Delete it?')", shop.page) as? Bool, true)
    XCTAssertEqual(asks("prompt('Name', 'x')", shop.page) as? String, "ada")
    shop.answer = ["accept": false, "text": "ada", "silence": false]
    XCTAssertEqual(asks("confirm('Delete it?')", shop.page) as? Bool, false)
    XCTAssertEqual(asks("prompt('Name') === null", shop.page) as? Bool, true)
    let told = dialogs(shop)
    XCTAssertEqual(
      told.map { $0["kind"] as? String }, ["alert", "confirm", "prompt", "confirm", "prompt"])
    XCTAssertEqual(Set(told.map { $0["host"] as? String }), ["http://localhost:\(pages.port)"])
    XCTAssertEqual(told[0]["text"] as? String, "Saved<U+202E>!")
    XCTAssertEqual(told[2]["filled"] as? String, "x")
    XCTAssertEqual(told.map { $0["again"] as? Bool }, [false, true, true, true, true])
    XCTAssertEqual(told[0]["id"] as? Int64, 1)
  }

  func testDialogTextIsShortAndShowsHiddenCharacters() {
    XCTAssertEqual(
      shownText("a\u{200b}b\u{0}\u{2028}\r\n\tc\u{fe0f}"),
      "a<U+200B>b<U+0000><U+2028> \n c<U+FE0F>")
    XCTAssertEqual(shownText("❤️ 👨‍👩‍👧 é"), "❤️ 👨‍👩‍👧 é")
    XCTAssertEqual(shownText(String(repeating: "x", count: 2_000)).count, 1_001)
    XCTAssertEqual(
      shownText(String(repeating: "\n", count: 50)), String(repeating: "\n", count: 19) + "…")
    let hidden = shownText(String(repeating: "\u{200b}", count: 1_000))
    XCTAssertEqual(hidden, String(repeating: "<U+200B>", count: 125) + "…")
  }

  func testASilencedPageAsksAgainOnlyAfterThePersonLeavesIt() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let shop = try Popups(answer: ["accept": true, "text": "", "silence": true])
    load(pages.url("/"), in: shop.page)
    XCTAssertEqual(asks("confirm('One')", shop.page) as? Bool, true)
    XCTAssertEqual(asks("alert('Two'); confirm('Three')", shop.page) as? Bool, false)
    XCTAssertEqual(dialogs(shop).count, 1)
    asks("location.href = '/again'; 0", shop.page)
    spin("the page moves itself", until: { shop.page.address == pages.url("/again").absoluteString })
    XCTAssertEqual(asks("confirm('Four')", shop.page) as? Bool, false)
    XCTAssertEqual(dialogs(shop).count, 1)
    shop.views.call("load", ["id": Int64(1), "url": pages.url("/new").absoluteString, "person": true]) { _ in }
    XCTAssertEqual(asks("confirm('Five')", shop.page) as? Bool, false, "until the new page is there")
    spin("the new page shows", until: { shop.page.address == pages.url("/new").absoluteString })
    XCTAssertEqual(asks("confirm('Six')", shop.page) as? Bool, true)
    XCTAssertEqual(dialogs(shop).count, 2)
    XCTAssertEqual(dialogs(shop).last?["again"] as? Bool, false)
  }

  func testAnOpenDialogEndsWithItsPage() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let shop = try Popups(answer: ["accept": true])
    for (method, args) in [
      ("stop", [:]), ("load", ["url": pages.url("/b").absoluteString]), ("close", [:]),
    ] as [(String, [String: Any])] {
      load(pages.url("/a"), in: shop.page)
      shop.waits = true
      shop.told = []
      var answer: Any??
      shop.page.evaluateJavaScript("confirm('Stay?')") { value, _ in answer = .some(value) }
      spin("the page asks", until: { shop.replies.count == 1 })
      XCTAssertTrue(answer == nil)
      shop.views.call(method, args.merging(["id": Int64(1)]) { $1 }) { _ in }
      XCTAssertEqual(shop.told.filter { $0.method == "dialogEnded" }.count, 1, method)
      spin("the page goes on", until: { answer != nil })
      XCTAssertNotEqual(answer as? Bool, true)
      shop.waits = false
      shop.replies.removeFirst()()
    }
  }

  func testLeavingAPageWithUnsavedInputAsksFirst() throws {
    let pages = try LocalPages { path in
      (
        "text/html",
        path == "/form"
          ? self.button("window.pressed = true") + "<script>onbeforeunload = () => 'You won a prize'</script>"
          : "<title>Next</title>"
      )
    }
    let shop = try Popups(answer: ["accept": false])
    let next = pages.url("/next").absoluteString
    load(pages.url("/form"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the page sees the press", until: { asks("window.pressed", shop.page) as? Bool == true })
    shop.views.call("load", ["id": Int64(1), "url": next, "person": true]) { _ in }
    spin("Liquid asks", until: { !dialogs(shop).isEmpty })
    XCTAssertEqual(dialogs(shop)[0]["kind"] as? String, "leave")
    XCTAssertEqual(
      dialogs(shop)[0]["text"] as? String, "Leave this page? Changes you made may not be saved.")
    let last = { shop.told.last { $0.method == "status" }?.args }
    spin("the page stays", until: { last()?["loading"] as? Bool == false && last()?["wished"] == nil })
    XCTAssertEqual(shop.page.address, pages.url("/form").absoluteString)
    shop.answer = ["accept": true]
    shop.views.call("load", ["id": Int64(1), "url": next, "person": true]) { _ in }
    spin("the next page shows", until: { shop.page.address == next })
  }

  func testAQuestionAboutEncryptionWaitsUntilThePersonLeavesThePage() throws {
    let pages = try LocalPages { path in
      (
        "text/html",
        path == "/form"
          ? self.button("window.pressed = true") + "<script>onbeforeunload = () => 'Stay'</script>" : "<title>Next</title>"
      )
    }
    let shop = try Popups(answer: ["accept": true])
    let next = pages.url("/next").absoluteString
    load(pages.url("/form"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the page sees the press", until: { asks("window.pressed", shop.page) as? Bool == true })
    shop.waits = true
    shop.page.guardian.encryption.patience = 0.2
    shop.page.guardian.encryption.sites.isLocal = { _ in false }
    shop.views.call("load", ["id": Int64(1), "url": next, "person": true]) { _ in }
    spin("Liquid asks", until: { !dialogs(shop).isEmpty })
    RunLoop.main.run(until: Date().addingTimeInterval(1))
    XCTAssertEqual(dialogs(shop).map { $0["kind"] as? String }, ["leave"])
    shop.replies.removeFirst()()
    spin("the next question comes", until: { dialogs(shop).count == 2 })
    XCTAssertEqual(dialogs(shop)[1]["kind"] as? String, "unencrypted")
    XCTAssertEqual(dialogs(shop)[1]["url"] as? String, next)
    shop.replies.removeFirst()()
    spin("the next page shows", until: { shop.page.address == next })
    XCTAssertEqual(dialogs(shop).count, 2, "the person leaves the page once")
  }

  func testADialogOfASignInWindowIsASheetOnThatWindow() throws {
    let pages = try LocalPages { path in
      ("text/html", path == "/" ? self.button("window.popup = window.open('/signin', 's', 'width=400')") : "<title>Account</title>")
    }
    let shop = try Popups(answer: ["place": "window"])
    load(pages.url("/"), in: shop.page)
    try press(shop.page, at: onButton)
    spin("the window shows the page", until: { shop.popup?.window?.subtitle == "Account" })
    let popup = try XCTUnwrap(shop.popup)
    let window = try XCTUnwrap(popup.window)
    var answer: Any??
    popup.evaluateJavaScript("confirm('Allow?')") { value, _ in answer = .some(value) }
    if !window.isKeyWindow {
      RunLoop.main.run(until: Date().addingTimeInterval(0.3))
      XCTAssertNil(window.attachedSheet, "a window in the background waits")
      NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
    }
    spin("the sheet shows", until: { window.attachedSheet != nil })
    XCTAssertNil(shop.window.attachedSheet)
    XCTAssertTrue(dialogs(shop).isEmpty)
    let sheet = try XCTUnwrap(window.attachedSheet)
    XCTAssertTrue(words(sheet.contentView).contains("http://localhost:\(pages.port)"))
    XCTAssertTrue(words(sheet.contentView).contains("Allow?"))
    window.endSheet(sheet, returnCode: .alertFirstButtonReturn)
    spin("the page is answered", until: { answer != nil })
    XCTAssertEqual(answer as? Bool, true)
    window.close()
  }

  private func words(_ view: NSView?) -> [String] {
    guard let view else { return [] }
    return ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(words)
  }

  func testADialogFollowsItsPageIntoItsOwnWindowAndBack() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let shop = try Popups(answer: ["accept": true])
    load(pages.url("/"), in: shop.page)
    shop.waits = true
    var answer: Any??
    shop.page.evaluateJavaScript("confirm('Go on?')") { value, _ in answer = .some(value) }
    spin("the page asks", until: { dialogs(shop).count == 1 })
    shop.page.removeFromSuperview()
    XCTAssertNil(done("separate", ["id": Int64(1), "open": true], in: shop.views))
    let panel = try XCTUnwrap(shop.page.window)
    XCTAssertEqual(shop.told.last?.method, "dialogEnded")
    shop.waits = false
    XCTAssertTrue(shop.told.filter { $0.method == "dialog" }.count == 1, "the draft comes first")
    shop.answer = ["accept": true, "taken": true]
    shop.replies.removeFirst()()
    shop.answer = ["accept": true]
    XCTAssertTrue(answer == nil, "the card that is gone answers no more")
    NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: panel)
    spin("the sheet shows", until: { panel.attachedSheet != nil })
    XCTAssertNil(done("separate", ["id": Int64(1), "open": false], in: shop.views))
    spin("the page is answered", until: { answer != nil })
    XCTAssertEqual(dialogs(shop).count, 2)
    XCTAssertEqual(answer as? Bool, true)
  }

  func testAMovedPromptKeepsWhatWasTypedAndMovesOnlyWhenItMust() throws {
    let pages = try LocalPages { _ in ("text/html", "<title>Docs</title>") }
    let shop = try Popups(answer: nil)
    load(pages.url("/"), in: shop.page)
    shop.waits = true
    var answer: Any??
    shop.page.evaluateJavaScript("prompt('Name', 'x')") { value, _ in answer = .some(value) }
    spin("the page asks", until: { dialogs(shop).count == 1 })
    XCTAssertNil(done("separate", ["id": Int64(1), "open": false], in: shop.views))
    XCTAssertFalse(shop.told.contains { $0.method == "dialogEnded" })
    shop.page.removeFromSuperview()
    XCTAssertNil(done("separate", ["id": Int64(1), "open": true], in: shop.views))
    let panel = try XCTUnwrap(shop.page.window)
    shop.answer = ["accept": false, "text": "ad", "silence": false, "taken": true]
    shop.replies.removeFirst()()
    NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: panel)
    spin("the sheet shows", until: { panel.attachedSheet != nil })
    let sheet = try XCTUnwrap(panel.attachedSheet)
    let field = try XCTUnwrap(fields(sheet.contentView).first { $0.isEditable })
    XCTAssertEqual(field.stringValue, "ad")
    field.stringValue = "ada"
    XCTAssertNil(done("separate", ["id": Int64(1), "open": true], in: shop.views))
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertTrue(panel.attachedSheet === sheet, "it is where it belongs")
    XCTAssertEqual(field.stringValue, "ada")
    XCTAssertNil(done("separate", ["id": Int64(1), "open": false], in: shop.views))
    spin("the card is back", until: { dialogs(shop).count == 2 })
    XCTAssertEqual(dialogs(shop).last?["filled"] as? String, "ada")
    XCTAssertTrue(answer == nil)
    shop.answer = ["accept": true, "text": "ada!"]
    shop.replies.removeFirst()()
    spin("the page is answered", until: { answer != nil })
    XCTAssertEqual(answer as? String, "ada!")
  }

  private func fields(_ view: NSView?) -> [NSTextField] {
    guard let view else { return [] }
    return [view as? NSTextField].compactMap { $0 } + view.subviews.flatMap(fields)
  }

  private final class Host: NSView {
    override var acceptsFirstResponder: Bool { true }
  }

  func testACardOverAFocusedPageGetsTheKeyboard() throws {
    let shop = try Popups(answer: ["accept": true])
    let host = Host(frame: shop.window.contentView!.bounds)
    let plain = NSView(frame: host.bounds)
    host.addSubview(plain)
    shop.window.contentView?.addSubview(host)
    plain.addSubview(shop.page)
    XCTAssertTrue(shop.window.makeFirstResponder(shop.page))
    shop.waits = true
    var focused = BrowserDialog(kind: .confirm, host: "a.dev", text: "Go on?")
    var given: DialogAnswer?
    shop.page.guardian.dialogs.ask(focused) { given = $0 }
    XCTAssertTrue(shop.window.firstResponder === shop.page, "the page had no keyboard to give")
    shop.waits = false
    shop.replies.removeFirst()()
    XCTAssertEqual(given?.accept, true)
    shop.waits = true
    focused.focused = true
    shop.page.guardian.dialogs.ask(focused) { _ in }
    XCTAssertTrue(shop.window.firstResponder === host)
    shop.waits = false
    shop.replies.removeFirst()()
    XCTAssertNil(done("focus", ["id": Int64(1)], in: shop.views))
    XCTAssertTrue(shop.window.firstResponder === shop.page)
  }

  private func script(_ name: String, in file: String) throws -> String {
    let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent()
    let source = try String(
      contentsOf: app.appendingPathComponent("lib/src/browser/\(file)"), encoding: .utf8)
    let start = try XCTUnwrap(source.range(of: "const \(name) = r'''"))
    let end = try XCTUnwrap(source.range(of: "''';", range: start.upperBound..<source.endIndex))
    return String(source[start.upperBound..<end.lowerBound])
  }

  func testLiquidsScriptsHearThePersonAndNotThePage() throws {
    let pages = try LocalPages { _ in ("text/html", self.button("")) }
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 800, height: 600), styleMask: [.titled],
      backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    defer { window.close() }
    var heard: [String] = []
    let view = made { if case .message(let name, let text) = $0 { heard.append("\(name) \(text)") } }
    window.contentView?.addSubview(view)
    window.orderFront(nil)
    load(pages.url("/"), in: view)
    asks(try script("shortcutScript", in: "browser_webkit.dart") + "; 0", view, in: browserWorld)
    let palette = "{ accent: '#00f', onAccent: '#fff' }"
    asks(
      try script("pickScript", in: "browser_pick_script.dart") + "(\(palette)); 0", view, in: browserWorld)
    asks(
      """
      window.seen = []
      for (const kind of ['keydown', 'pointerdown', 'click'])
        addEventListener(kind, (event) => seen.push(`${kind} ${event.defaultPrevented}`), true)
      for (const key of ['r', 'f', 'l', '0']) dispatchEvent(new KeyboardEvent('keydown', { key, metaKey: true }));
      for (const key of ['r', 'Escape']) dispatchEvent(new KeyboardEvent('keydown', { key }));
      for (const kind of ['pointermove', 'pointerdown', 'pointerup', 'click'])
        document.querySelector('button').dispatchEvent(
          new PointerEvent(kind, { clientX: 100, clientY: 100, bubbles: true }));
      0
      """, view)
    let seen = "seen.splice(0).join()"
    XCTAssertEqual(
      asks(seen, view) as? String,
      (Array(repeating: "keydown false", count: 6) + ["pointerdown false", "click false"])
        .joined(separator: ","))
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    XCTAssertEqual(heard, [])
    try press(view, at: onButton)
    spin("the page sees the press", until: { asks("seen.length", view) as? Int == 2 })
    XCTAssertEqual(asks(seen, view) as? String, "pointerdown true,click true")
    XCTAssertTrue(window.makeFirstResponder(view))
    for (key, code, held, tells) in [
      ("r", 15, .command, "keys reload"), ("\u{1b}", 53, [], "pick {\"type\":\"cancel\"}"),
    ] as [(String, UInt16, NSEvent.ModifierFlags, String)] {
      heard = []
      view.keyDown(
        with: try XCTUnwrap(
          NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: held,
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false,
            keyCode: code)))
      spin("the person's key is heard", until: { heard == [tells] })
    }
  }

  func testAPopupWindowFitsTheScreenAndNamesItsHost() {
    let screen = NSSize(width: 1000, height: 700)
    XCTAssertEqual(
      fittedPopupSize(NSSize(width: 9000, height: 10), on: screen), NSSize(width: 1000, height: 160))
    XCTAssertEqual(
      fittedPopupSize(NSSize(width: 400, height: 300), on: screen), NSSize(width: 400, height: 300))
    XCTAssertEqual(popupTitle("https://accounts.example.com/o/oauth2"), "accounts.example.com")
    XCTAssertEqual(popupTitle("https://a.dev:8443/"), "a.dev:8443")
    XCTAssertEqual(popupTitle("http://a.dev/"), "http://a.dev")
    XCTAssertEqual(popupTitle("https://bank.com@evil.dev/"), "evil.dev")
    XCTAssertEqual(popupTitle(nil), "about:blank")
  }

  func testALongHostKeepsItsEndInTheWindowTitle() throws {
    let long = "accounts.bank.example.\(String(repeating: "a", count: 60)).evil.dev"
    let short = popupTitle("http://\(long):81/signin", width: 200)
    XCTAssertTrue(short.hasPrefix("http://…"), short)
    XCTAssertTrue(short.hasSuffix("a.evil.dev:81"), short)
    XCTAssertFalse(short.contains("bank"), short)
    XCTAssertLessThanOrEqual(titleWidth(short), 200)
    XCTAssertEqual(popupTitle("https://\(long)/", width: 5000), long)
    let dialog = shortHost("http://\(long):81") { $0.count <= 60 }
    XCTAssertTrue(dialog.hasPrefix("http://…"), dialog)
    XCTAssertTrue(dialog.hasSuffix("a.evil.dev:81"), dialog)
    XCTAssertEqual(dialog.count, 60)

    let view = made()
    let window = BrowserPopupWindow(
      view, opener: 1, size: NSSize(width: 260, height: 200), over: nil) {}
    defer { window.window.close() }
    let url = try XCTUnwrap(URL(string: "http://\(long):81/"))
    view.guardian.encryption.sites.isLocal = { _ in true }
    view.loadSimulatedRequest(URLRequest(url: url), responseHTML: "")
    spin("the page loads", until: { !view.isLoading && view.url == url })
    window.heard(.status(BrowserStatus(url: view.address, title: nil, loading: false, back: false, forward: false)))
    XCTAssertTrue(window.window.title.hasPrefix("http://…"), window.window.title)
    XCTAssertTrue(window.window.title.hasSuffix("a.evil.dev:81"), window.window.title)
    window.window.setContentSize(NSSize(width: 1000, height: 300))
    XCTAssertFalse(window.window.title.contains("…"), window.window.title)
  }

  func testSeparatePreviewHoldsThePageScaledAtItsShapeAndGivesItBack() {
    let webView = made()
    webView.setFrameSize(NSSize(width: 1000, height: 500))
    webView.autoresizingMask = [.minXMargin, .maxYMargin]
    let resizing = webView.autoresizingMask
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: " Docs ") { closed += 1 }
    let panel = preview.panel
    XCTAssertEqual(panel.title, "Preview · Docs")
    XCTAssertEqual(panel.level, .floating)
    XCTAssertTrue(webView.superview === panel.contentView)
    let content = panel.contentView!.bounds.size
    XCTAssertEqual(content.width / content.height, 2, accuracy: 0.01)
    XCTAssertEqual(webView.pageZoom, content.width / 1000, accuracy: 0.001)

    panel.setContentSize(NSSize(width: 600, height: 300))
    XCTAssertEqual(webView.pageZoom, 0.6, accuracy: 0.001)

    panel.performClose(nil)
    XCTAssertEqual(closed, 1)
    XCTAssertNil(webView.superview)
    XCTAssertEqual(webView.pageZoom, 1)
    XCTAssertEqual(webView.autoresizingMask, resizing)
  }

  func testSeparatePreviewClosedByLiquidDoesNotReportItself() {
    let webView = made()
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: nil) { closed += 1 }
    XCTAssertEqual(preview.panel.title, "Browser preview")
    preview.close()
    XCTAssertEqual(closed, 0)
    XCTAssertNil(webView.superview)
  }

  func testSeparateSizeKeepsTheAreaAndNeverShrinksBelowTheMinimum() {
    let wide = separateFittedSize(NSSize(width: 480, height: 320), aspect: 2)
    XCTAssertEqual(wide.width / wide.height, 2, accuracy: 0.01)
    XCTAssertEqual(wide.width * wide.height, 480 * 320, accuracy: 2000)
    XCTAssertEqual(separateFittedSize(.zero, aspect: 2), NSSize(width: 320, height: 160))
    XCTAssertEqual(
      separateFittedSize(NSSize(width: 100, height: 50), aspect: 2), NSSize(width: 320, height: 160)
    )
  }

  func testClosingASeparatePreviewCancelsAnOpenStillWaitingForThePage() {
    let webView = made()
    let browser = NSView()
    browser.addSubview(webView)
    let previews = SeparatePreviews { _ in }
    let answered = expectation(description: "the open answers")
    previews.open(webView, id: 1, title: nil) { failure in
      XCTAssertNil(failure)
      answered.fulfill()
    }
    previews.close(1)
    webView.removeFromSuperview()
    wait(for: [answered], timeout: 2)
    XCTAssertNil(previews.shown[1])
    XCTAssertNil(webView.superview)
  }

  private let page = PageFrame(main: true, origin: "https://a.dev:0")

  private func mouseDown(at location: NSPoint = .zero, in window: NSWindow? = nil) throws
    -> NSEvent
  {
    try XCTUnwrap(
      NSEvent.mouseEvent(
        with: .leftMouseDown, location: location, modifierFlags: [], timestamp: 0,
        windowNumber: window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1,
        pressure: 1))
  }

  func testAPressOnThePageCountsOnceNotForLongAndOnlyForItsFrame() throws {
    let press = PersonPress()
    let advert = PageFrame(main: false, origin: "https://ads.dev:0")
    XCTAssertFalse(press.take(by: page, now: 0))
    press.note(try mouseDown(), now: 10)
    XCTAssertFalse(press.take(by: page, now: 11))
    press.landed(in: page)
    XCTAssertFalse(press.take(by: advert, now: 11))
    XCTAssertFalse(press.take(by: nil, now: 11))
    XCTAssertTrue(press.take(by: page, now: 11))
    XCTAssertFalse(press.take(by: page, now: 11))
    press.note(try mouseDown(), now: 20)
    press.landed(in: page)
    XCTAssertFalse(press.take(by: page, now: 26))
    let escape = try XCTUnwrap(
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
        context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
        isARepeat: false, keyCode: 53))
    press.note(escape, now: 30)
    press.landed(in: page)
    XCTAssertFalse(press.take(by: page, now: 30))
  }

  func testAPressOnACardOverThePageDoesNotReachThePage() throws {
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 200, height: 200), styleMask: [.titled],
      backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    let webView = made()
    webView.setFrameSize(NSSize(width: 200, height: 200))
    let card = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 50))
    window.contentView?.addSubview(webView)
    window.contentView?.addSubview(card)
    XCTAssertTrue(webView.guardian.reaches(try mouseDown(at: NSPoint(x: 100, y: 150), in: window)))
    XCTAssertFalse(webView.guardian.reaches(try mouseDown(at: NSPoint(x: 100, y: 25), in: window)))
  }

  func testANewPageEndsThePressMadeOnTheOneBefore() throws {
    var heard: [BrowserRequest] = []
    let webView = made { if case .request(let request, _) = $0 { heard.append(request) } }
    let made = webView.guardian
    let file = try XCTUnwrap(URL(string: "https://a.dev/a.zip"))
    made.press.note(try mouseDown())
    made.press.landed(in: page)
    made.webView(webView, didCommit: nil)
    XCTAssertFalse(made.mayDownload(file, name: nil, by: page, resumable: true, main: true))
    XCTAssertEqual(heard, [.offer(file, name: "a.zip")])
  }

  func testADownloadOnlyThePageCanAskForIsExplainedOnceAndNotOffered() throws {
    var heard: [BrowserRequest] = []
    let webView = made { if case .request(let request, _) = $0 { heard.append(request) } }
    let made = webView.guardian
    let file = try XCTUnwrap(URL(string: "https://a.dev/export"))
    for _ in 1...2 {
      XCTAssertFalse(made.mayDownload(file, name: "a.csv", by: page, resumable: false, main: true))
    }
    XCTAssertEqual(heard.count, 1)
    guard case .failed("a.csv", _) = heard.first else { return XCTFail("nothing was explained") }
  }

  func testAPageAsksOnlyForWebAddressesAndAttachments() throws {
    var post = URLRequest(url: URL(string: "https://a.dev")!)
    XCTAssertTrue(canRepeat(post))
    post.httpMethod = "POST"
    XCTAssertFalse(canRepeat(post))
    XCTAssertFalse(canRepeat(URLRequest(url: URL(string: "file:///etc/hosts")!)))
    let response = { (disposition: String) in
      HTTPURLResponse(
        url: URL(string: "https://a.dev/a.pdf")!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Disposition": disposition])!
    }
    XCTAssertTrue(isAttachment(response(" Attachment; filename=a.pdf")))
    XCTAssertFalse(isAttachment(response("inline")))
  }

  func testThePageOpensNoWindowByItself() {
    let view = made()
    XCTAssertTrue(view.navigationDelegate === view.guardian)
    XCTAssertTrue(view.uiDelegate === view.guardian)
    XCTAssertFalse(view.configuration.preferences.javaScriptCanOpenWindowsAutomatically)
  }

  func testADownloadOverTheLimitIsRefusedBeforeItStarts() {
    var heard: [BrowserRequest] = []
    var ended = 0
    let download = BrowserDownload(limit: 10, report: { heard.append($0) }) { _ in ended += 1 }
    let large = URLResponse(
      url: URL(string: "https://a.dev/a.zip")!, mimeType: nil, expectedContentLength: 11,
      textEncodingName: nil)
    XCTAssertNil(download.destination(for: large, name: "a.zip"))
    XCTAssertEqual(ended, 1)
    guard case .failed(let name, _) = heard.first else { return XCTFail("nothing was told") }
    XCTAssertEqual(name, "a.zip")
  }

  func testADownloadThatEndsOverTheLimitIsRefusedAndRemoved() throws {
    var heard: [BrowserRequest] = []
    let download = BrowserDownload(limit: 10, report: { heard.append($0) }) { _ in }
    let unknown = URLResponse(
      url: URL(string: "https://a.dev/a.zip")!, mimeType: nil, expectedContentLength: -1,
      textEncodingName: nil)
    let file = try XCTUnwrap(download.destination(for: unknown, name: "a.zip"))
    try Data(count: 11).write(to: file)
    download.finished()
    guard case .failed("a.zip", _) = heard.first else { return XCTFail("the size went unseen") }
    XCTAssertEqual(heard.count, 1)
    XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
  }

  func testADownloadOutlivesItsTabAndEndsWithLiquid() throws {
    let listener = try NWListener(using: .tcp, on: .any)
    var held: [NWConnection] = []
    let listening = expectation(description: "the server listens")
    listener.stateUpdateHandler = { if case .ready = $0 { listening.fulfill() } }
    listener.newConnectionHandler = { connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { _, _, _, _ in
        let head =
          "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: application/zip\r\n"
          + "content-disposition: attachment; filename=a.zip\r\ncontent-length: 4\r\n\r\nab"
        connection.send(content: Data(head.utf8), completion: .contentProcessed { _ in })
        held.append(connection)
      }
    }
    listener.start(queue: .main)
    defer { listener.cancel() }
    wait(for: [listening], timeout: 5)
    let port = try XCTUnwrap(listener.port?.rawValue)
    let address = try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/a.zip"))
    let folder = FileManager.default.temporaryDirectory.path
    func unfinished() throws -> Set<String> {
      Set(
        try FileManager.default.contentsOfDirectory(atPath: folder).filter {
          $0.hasPrefix("liquid-download-")
        })
    }
    let before = try unfinished()
    var heard: [BrowserRequest] = []
    let saved = expectation(description: "the download is told")
    func start() throws {
      let earlier = held.count
      let running = try unfinished()
      weak var gone: BrowserGuard?
      try autoreleasepool {
        let webView = BrowserView(
          configuration: BrowserView.configuration(store: .nonPersistent())
        ) {
          guard case .request(let request, _) = $0 else { return }
          heard.append(request)
          saved.fulfill()
        }
        gone = webView.guardian
        try XCTUnwrap(gone).start(address)
        spin("the download runs", until: { held.count > earlier && (try? unfinished()) != running })
      }
      spin("the page is gone", until: { gone == nil })
    }
    try start()
    held.last?.send(content: Data("cd".utf8), completion: .contentProcessed { _ in })
    wait(for: [saved], timeout: 20)
    guard case .downloaded(let file, "a.zip") = heard.first else {
      return XCTFail("the download ended with its tab")
    }
    XCTAssertEqual(try Data(contentsOf: file), Data("abcd".utf8))
    try FileManager.default.removeItem(at: file)
    try start()
    browserDownloads.drop()
    XCTAssertEqual(try unfinished(), before)
    XCTAssertEqual(heard.count, 1)
  }
}
