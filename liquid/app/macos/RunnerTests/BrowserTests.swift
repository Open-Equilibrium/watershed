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
        let head =
          "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: \(type)\r\n"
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

  func url(_ path: String, host: String = "localhost") -> URL {
    URL(string: "http://\(host):\(port)\(path)")!
  }
}

final class BrowserTests: XCTestCase {
  private var views: [BrowserView] = []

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
    while !done() && Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
    XCTAssertTrue(done(), what, line: line)
  }

  func load(_ url: URL, in view: BrowserView, line: UInt = #line) {
    let loaded = view.load(URLRequest(url: url))
    XCTAssertNotNil(loaded, line: line)
    spin("the page loads", until: { !view.isLoading && view.url == url }, line: line)
  }

  func asks(_ script: String, _ view: BrowserView, in world: WKContentWorld = .page) -> Any? {
    var answer: Any??
    view.evaluateJavaScript(script, in: nil, in: world) { answer = .some(try? $0.get()) }
    spin("the page answers", until: { answer != nil })
    return answer ?? nil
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
    let webView = made { if case .request(let request) = $0 { heard.append(request) } }
    let made = webView.guardian
    let file = try XCTUnwrap(URL(string: "https://a.dev/a.zip"))
    made.press.note(try mouseDown())
    made.press.landed(in: page)
    made.webView(webView, didCommit: nil)
    XCTAssertFalse(made.mayDownload(file, name: nil, by: page, resumable: true))
    XCTAssertEqual(heard, [.offer(file, name: "a.zip")])
  }

  func testADownloadOnlyThePageCanAskForIsExplainedOnceAndNotOffered() throws {
    var heard: [BrowserRequest] = []
    let webView = made { if case .request(let request) = $0 { heard.append(request) } }
    let made = webView.guardian
    let file = try XCTUnwrap(URL(string: "https://a.dev/export"))
    for _ in 1...2 {
      XCTAssertFalse(made.mayDownload(file, name: "a.csv", by: page, resumable: false))
    }
    XCTAssertEqual(heard.count, 1)
    guard case .failed("a.csv", _) = heard.first else { return XCTFail("nothing was explained") }
  }

  func testAPageAsksOnlyForWebAddressesAndAttachments() throws {
    var post = URLRequest(url: URL(string: "https://a.dev")!)
    XCTAssertTrue(opensAsTab(post))
    post.httpMethod = "POST"
    XCTAssertFalse(opensAsTab(post))
    XCTAssertFalse(opensAsTab(URLRequest(url: URL(string: "file:///etc/hosts")!)))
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
          guard case .request(let request) = $0 else { return }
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
