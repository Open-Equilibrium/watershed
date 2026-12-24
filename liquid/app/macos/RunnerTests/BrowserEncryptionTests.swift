import Cocoa
import Network
import WebKit
import XCTest

@testable import Liquid

private final class Server {
  private let listener: NWListener
  private var held: [NWConnection] = []
  private(set) var asked: [String] = []
  private(set) var cookies: [String] = []
  private(set) var open = 0
  var holds: String?
  private var release: (() -> Void)?
  var met: Int { held.count }
  private(set) var encrypted = 0
  let port: UInt16

  init(_ answer: @escaping (_ path: String) -> String?) throws {
    listener = try NWListener(using: .tcp, on: .any)
    var meet: (NWConnection) -> Void = { _ in }
    listener.newConnectionHandler = { meet($0) }
    listener.start(queue: .main)
    let end = Date() + 5
    while listener.port?.rawValue ?? 0 == 0, Date() < end {
      RunLoop.main.run(until: Date() + 0.01)
    }
    port = try XCTUnwrap(listener.port?.rawValue)
    meet = { [weak self] connection in
      self?.held.append(connection)
      self?.open += 1
      connection.start(queue: .main)
      self?.read(connection, Data(), at: "", answer)
    }
  }

  private func read(
    _ connection: NWConnection, _ before: Data, at host: String,
    _ answer: @escaping (String) -> String?
  ) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) {
      [weak self] data, _, over, _ in
      let bytes = before + (data ?? Data())
      let text = String(decoding: bytes, as: UTF8.self)
      guard ["GET ", "POST ", "CONNECT "].contains(where: { $0.hasPrefix(text) || text.hasPrefix($0) })
      else {
        self?.encrypted += 1
        if answer("tls") == nil { return self?.waits(connection) ?? () }
        return connection.cancel()
      }
      let length =
        text.range(of: "(?<=content-length: )\\d+", options: [.regularExpression, .caseInsensitive])
        .flatMap { Int(text[$0]) } ?? 0
      guard let end = bytes.range(of: Data("\r\n\r\n".utf8))?.upperBound,
        bytes.count - end >= length
      else {
        if over || data == nil { return connection.cancel() }
        return self?.read(connection, bytes, at: host, answer) ?? ()
      }
      let words = text.split(separator: " ")
      if words[0] == "CONNECT" {
        connection.send(content: Data("HTTP/1.1 200 OK\r\n\r\n".utf8), completion: .idempotent)
        let host = words[1].split(separator: ":")[0]
        return self?.read(connection, Data(), at: String(host), answer) ?? ()
      }
      let body = String(decoding: bytes[end...], as: UTF8.self)
      let cookie = text.components(separatedBy: "\r\n").first { $0.lowercased().hasPrefix("cookie: ") }
      self?.cookies.append(String(cookie?.dropFirst(8) ?? ""))
      self?.asked.append("\(words[0]) \(host)\(words[1])" + (body.isEmpty ? "" : " \(body)"))
      let page = answer(host + words[1]) ?? ""
      let moves = page.hasPrefix("http")
      let head =
        moves
        ? "302 Found\r\nlocation: \(page)"
        : "200 OK\r\ncontent-type: text/html\r\ncache-control: no-store"
      let reply = {
        connection.send(
          content: Data(
            "HTTP/1.1 \(head)\r\nconnection: close\r\ncontent-length: \(moves ? 0 : page.utf8.count)\r\n\r\n\(moves ? "" : page)"
              .utf8),
          completion: .contentProcessed { _ in connection.cancel() })
      }
      if host + words[1] == self?.holds { self?.release = reply } else { reply() }
    }
  }

  func drop() { held.forEach { $0.cancel() } }

  func letGo() {
    release?()
    release = nil
  }

  private func waits(_ connection: NWConnection) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) {
      [weak self] _, _, over, error in
      if over || error != nil { self?.open -= 1 } else { self?.waits(connection) }
    }
  }

  deinit {
    drop()
    listener.cancel()
  }

  func url(_ path: String = "/", host: String = "127.0.0.1", scheme: String = "http") -> URL {
    URL(string: "\(scheme)://\(host):\(port)\(path)")!
  }
}

private let tlsServer = """
  import http.server, ssl
  server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), http.server.SimpleHTTPRequestHandler)
  context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
  context.load_cert_chain("cert.pem", "key.pem")
  server.socket = context.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
  print(server.server_port, flush=True)
  server.serve_forever()
  """

private final class Tab {
  let view: BrowserView
  let sites = BrowserSites()
  var questions: [BrowserDialog] = []
  var answer: PageDialogs.Give?
  var remembered: [String] = []
  var failures: [Int] = []
  var requests: [BrowserRequest] = []
  var statuses = 0

  init(patience: TimeInterval = 20, through proxy: Server? = nil) {
    var hear: (BrowserEvent) -> Void = { _ in }
    let store = WKWebsiteDataStore.nonPersistent()
    if #available(macOS 14, *), let port = proxy.flatMap({ NWEndpoint.Port(rawValue: $0.port) }) {
      let server = NWEndpoint.hostPort(host: "127.0.0.1", port: port)
      store.proxyConfigurations = [ProxyConfiguration(httpCONNECTProxy: server)]
    }
    view = BrowserView(
      frame: NSRect(x: 0, y: 0, width: 400, height: 300),
      configuration: BrowserView.configuration(store: store), sites: sites
    ) { hear($0) }
    sites.isLocal = { _ in false }
    sites.allowed = { [weak self] in self?.remembered.append($0) }
    view.guardian.encryption.patience = patience
    view.guardian.dialogs.show = { [weak self] in
      self?.questions.append($0)
      self?.answer = $1
    }
    view.guardian.dialogs.hide = { [weak self] in self?.answer = nil }
    hear = { [weak self] in
      switch $0 {
      case .status(let status):
        self?.statuses += 1
        if let failure = status.failure { self?.failures.append(failure.code) }
      case .request(let request, _): self?.requests.append(request)
      default: break
      }
    }
  }

  deinit {
    for case .downloaded(let file, _) in requests { try? FileManager.default.removeItem(at: file) }
  }

  func say(_ accept: Bool) {
    let give = answer
    answer = nil
    give?(DialogAnswer(accept: accept))
  }
}

final class BrowserEncryptionTests: XCTestCase {
  override func setUp() { continueAfterFailure = false }

  private func spin(_ what: String, for time: TimeInterval = 20, until done: () -> Bool, line: UInt = #line) {
    let end = Date() + time
    while !done() && Date() < end {
      autoreleasepool { RunLoop.main.run(until: Date() + 0.02) }
    }
    XCTAssertTrue(done(), what, line: line)
  }

  private func rest(_ time: TimeInterval = 0.5) {
    let end = Date() + time
    while Date() < end { autoreleasepool { RunLoop.main.run(until: Date() + 0.02) } }
  }

  private func run(_ script: String, _ tab: Tab) {
    var ran = false
    tab.view.evaluateJavaScript(script + ";1") { _, error in
      XCTAssertNil(error)
      ran = true
    }
    spin("the script runs", until: { ran })
  }

  func testOnlyAddressesThatAreLocalByThemselvesNeedNoQuestion() throws {
    for host in [
      "localhost", "a.localhost.", "127.0.0.1", "[::1]", "10.1.2.3", "172.16.0.1", "172.31.9.9",
      "192.168.1.20", "169.254.3.4", "100.64.0.1", "100.127.255.1", "3232235777", "0300.0250.1.1",
      "0xc0a80101", "[::ffff:192.168.1.1]", "[fd7a:115c:a1e0::1]", "[fe80::1]", "nas.local",
      "NAS.LOCAL.", "box.tail1234.ts.net", "example.com@192.168.1.1",
    ] {
      XCTAssertTrue(isLocalNetwork(try XCTUnwrap(URL(string: "http://\(host)/"))), host)
    }
    for host in [
      "example.com", "nas", "local", "ts.net", "evilts.net", "local.example.com", "172.32.0.1",
      "172.15.0.1", "100.63.0.1", "100.128.0.1", "192.169.0.1", "11.0.0.1", "134744072",
      "[2001:db8::1]", "[::ffff:8.8.8.8]", "192.168.1.1.example.com", "10.0.0.1.nip.io",
      "192.168.1.1@example.com",
    ] {
      XCTAssertFalse(isLocalNetwork(try XCTUnwrap(URL(string: "http://\(host)/"))), host)
    }
  }

  func testAPermissionIsForExactlyOneHostUntilItIsTakenBack() throws {
    let sites = BrowserSites()
    let url = { (address: String) in try XCTUnwrap(URL(string: address)) }
    sites.remember(try url("http://Shop.example./a"))
    XCTAssertTrue(sites.allows(try url("http://shop.example:8080/b")))
    XCTAssertFalse(sites.allows(try url("http://www.shop.example/")))
    XCTAssertFalse(sites.allows(try url("http://example/")))
    sites.tell([])
    XCTAssertFalse(sites.allows(try url("http://shop.example/")))
  }

  func testAWebsiteWithoutEncryptionIsAskedForOnceAndNotContactedBefore() throws {
    let server = try Server { $0 == "tls" ? "" : "<title>Plain</title>" }
    let tab = Tab()
    tab.view.show(server.url(), by: .person)
    spin("the question comes", until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.map(\.reason), [.page])
    XCTAssertEqual(tab.questions[0].title, "127.0.0.1 is not encrypted")
    XCTAssertEqual(server.asked, [])
    tab.say(true)
    spin("the page shows", until: { tab.view.title == "Plain" })
    XCTAssertEqual(tab.remembered, ["127.0.0.1"])
    XCTAssertEqual(tab.view.address, server.url().absoluteString)
    tab.view.show(server.url("/next"), by: .person)
    spin("the next page shows", until: { tab.view.address == server.url("/next").absoluteString })
    XCTAssertEqual(tab.questions.count, 1)
    XCTAssertEqual(server.asked, ["GET /", "GET /next"])
  }

  func testAnAnswerThatArrivesAfterItsPermissionIsGoneWaitsAndIsNotAskedForAgain() throws {
    for (accepts, sends) in [(false, false), (true, false), (true, true)] {
      let tab = Tab()
      let server = try Server { path in
        if path == "tls" { return "" }
        tab.sites.tell([])
        return "<title>Plain</title>"
      }
      tab.sites.tell(["127.0.0.1"])
      if sends {
        showForm(in: tab)
        send(to: server.url("/send"), in: tab)
      } else {
        tab.view.show(server.url("/send"), by: .person)
      }
      spin("the question comes", until: { tab.answer != nil })
      let before = tab.view.address
      XCTAssertEqual(before, sends ? "https://form.example/" : nil)
      tab.say(accepts)
      if accepts {
        spin("the page shows", until: { tab.view.title == "Plain" })
      } else {
        rest()
        XCTAssertEqual(tab.view.address, before)
        XCTAssertEqual(tab.failures.filter { $0 != 102 }, [])
      }
      XCTAssertEqual(server.asked, [sends ? "POST /send a=b" : "GET /send"])
    }
  }

  private func start(_ tab: Tab, at address: String) throws {
    tab.view.loadHTMLString("<title>Start</title>", baseURL: URL(string: address))
    spin("the page shows", until: { tab.view.title == "Start" })
  }

  private func move(_ tab: Tab, to address: String) { run("location.href = '\(address)'", tab) }

  func testANameNobodyAllowedGetsNoPlainRequestBeforeTheAnswer() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let other = "http://two.site.test/in"
    let ways: [(String, (Tab) throws -> Void)] = [
      ("typed", { $0.view.show(URL(string: other)!, by: .person) }),
      (
        "from a page over HTTP",
        {
          $0.view.show(URL(string: "http://one.site.test/")!, by: .person)
          let tab = $0
          self.spin("the first page shows", until: { tab.view.title == "one.site.test/" })
          self.move(tab, to: other)
        }
      ),
      ("redirected", { $0.view.show(URL(string: "http://one.site.test/move")!, by: .person) }),
      (
        "from a page over HTTPS",
        {
          try self.start($0, at: "https://one.site.test/")
          self.move($0, to: other)
        }
      ),
      (
        "redirected from a page over HTTPS",
        {
          try self.start($0, at: "https://one.site.test/")
          self.move($0, to: "http://one.site.test/move")
        }
      ),
    ]
    for (way, go) in ways {
      let server = try Server {
        $0 == "tls" ? "" : $0.hasSuffix("/move") ? other : "<title>\($0)</title>"
      }
      let tab = Tab(through: server)
      tab.sites.tell(["one.site.test"])
      try go(tab)
      spin("\(way): the question comes", until: { tab.answer != nil })
      XCTAssertEqual(tab.questions.map(\.title), ["two.site.test is not encrypted"], way)
      XCTAssertEqual(server.asked.filter { $0.contains("two.") }, [], way)
      tab.say(true)
      spin("\(way): the page shows", until: { tab.view.title == "two.site.test/in" })
      XCTAssertEqual(server.asked.filter { $0.contains("two.") }, ["GET two.site.test/in"], way)
    }
  }

  private func keepCookies(in tab: Tab) throws {
    let policies: [(String, HTTPCookieStringPolicy)] = [
      ("strict", .sameSiteStrict), ("lax", .sameSiteLax),
    ]
    for (name, policy) in policies {
      let cookie = HTTPCookie(properties: [
        .name: name, .value: "1", .domain: "two.site.test", .path: "/", .sameSitePolicy: policy,
      ])
      var kept = false
      tab.view.configuration.websiteDataStore.httpCookieStore
        .setCookie(try XCTUnwrap(cookie)) { kept = true }
      spin("the cookie is kept", until: { kept })
    }
  }

  func testAWebsiteGetsItsStrictCookiesOnlyWhereItsOwnSiteLedThere() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let bank = "http://two.site.test/in"
    let window = { (tab: Tab, address: String, features: String) throws -> BrowserView? in
      var made: BrowserView?
      tab.view.opens = { _, configuration in
        made = BrowserView(configuration: configuration, shown: blankPage, sites: tab.sites) {
          _ in
        }
        return made
      }
      let press = tab.view.guardian.press
      let key = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
        context: nil, characters: "a", charactersIgnoringModifiers: "a", isARepeat: false,
        keyCode: 0)
      press.note(try XCTUnwrap(key))
      let origin = String(try XCTUnwrap(tab.view.address).dropLast()) + ":0"
      press.landed(in: PageFrame(main: true, origin: origin))
      self.run("window.open('\(address)', '_blank', '\(features)')", tab)
      return made
    }
    let shop = "https://one.other.test/"
    let own = "https://one.site.test/"
    let away = "http://three.other.test/move"
    let cases: [(String, String?, String, String?, Bool)] = [
      ("opened by the person", nil, bank, nil, true),
      ("opened by the person, led there by another site", nil, away, nil, false),
      ("a window of another site", shop, bank, "", false),
      ("a window of another site, no opener", shop, bank, "noopener", false),
      ("a window of another site, redirected", shop, away, "", false),
      ("a window of the same site", own, bank, "", true),
      ("a window of the same site, led there by another", own, away, "", false),
      ("a page of the same site", own, bank, nil, true),
      ("a page of the same site, led there by another", own, away, nil, false),
      ("a page of the same site, redirected by it", own, "http://one.site.test/move", nil, true),
    ]
    for (way, from, to, features, strict) in cases {
      let server = try Server {
        $0 == "tls" ? "" : $0.hasSuffix("/move") ? bank : "<title>\($0)</title>"
      }
      let tab = Tab(through: server)
      tab.sites.tell(["one.site.test", "two.site.test", "three.other.test"])
      try keepCookies(in: tab)
      var shown: BrowserView? = tab.view
      if let from {
        try start(tab, at: from)
        if let features { shown = try window(tab, to, features) } else { move(tab, to: to) }
      } else {
        tab.view.show(URL(string: to)!, by: .person)
      }
      spin("\(way): the page shows", until: { shown?.title == "two.site.test/in" })
      XCTAssertEqual(server.asked.last, "GET two.site.test/in", way)
      let got = server.cookies.last?.components(separatedBy: "; ").sorted()
      XCTAssertEqual(got, strict ? ["lax=1", "strict=1"] : ["lax=1"], way)
    }
  }

  private final class Answers {
    var ways: [PageEncryption.Way] = []
  }

  private func decide(
    _ request: URLRequest, by navigation: AnyObject?, from source: PageFrame? = nil, in tab: Tab
  ) -> Answers {
    let answers = Answers()
    tab.view.guardian.encryption.decide(
      request, by: navigation, from: source, returns: false, pressed: false
    ) { answers.ways.append($0) }
    return answers
  }

  func testALoadWebKitNamesNoNavigationForCountsAsLedByAnotherSite() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let server = try Server { $0 == "tls" ? "" : "<title>\($0)</title>" }
    let tab = Tab(through: server)
    tab.sites.tell(["two.site.test"])
    try keepCookies(in: tab)
    let answers = decide(
      URLRequest(url: URL(string: "http://two.site.test/in")!), by: nil,
      from: PageFrame(main: true, origin: "https://one.site.test:0"), in: tab)
    spin("the page shows", until: { tab.view.title == "two.site.test/in" })
    XCTAssertEqual(server.cookies, ["lax=1"])
    XCTAssertEqual(answers.ways, [.cancel])
  }

  func testEveryLoadWebKitNamesNoNavigationForIsTriedOverHttps() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let server = try Server { $0 == "tls" ? nil : "" }
    let tab = Tab(through: server)
    tab.sites.tell(["two.site.test"])
    let request = URLRequest(url: URL(string: "http://two.site.test/in")!)
    let answers = [1, 2].map { _ in decide(request, by: nil, in: tab) }
    rest()
    XCTAssertEqual(answers.map(\.ways), [[.cancel], [.cancel]])
    XCTAssertNil(tab.sites.known(request.url!))
    XCTAssertEqual(server.asked, [])
  }

  func testATypedAddressKeepsWhereItPassedWhileThePageMovesToo() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    for (shown, short, known, strict) in [
      ("form.site.test", "three.other.test", true, false),
      ("form.site.test", "three.other.test", false, false),
      ("form.third.test", "one.site.test", true, true),
      ("form.third.test", "one.site.test", false, true),
    ] {
      let server = try Server {
        $0 == "tls" ? "" : $0.hasSuffix("/move") ? "http://two.site.test/in" : "<title>\($0)</title>"
      }
      let typed = URL(string: "http://\(short)/move")!
      let tab = Tab(through: server)
      tab.sites.tell([short, "two.site.test"])
      if known { tab.sites.found(typed, .page) }
      try keepCookies(in: tab)
      try start(tab, at: "https://\(shown)/")
      server.holds = "\(short)/move"
      tab.view.show(typed, by: .person)
      spin("the typed address is asked", until: { server.asked == ["GET \(short)/move"] })
      send(to: URL(string: "http://nobody.other.test/")!, in: tab)
      spin("the form waits", until: { tab.answer != nil })
      server.letGo()
      spin("the page shows", until: { tab.view.title == "two.site.test/in" })
      XCTAssertEqual(tab.questions.map(\.host), ["nobody.other.test"])
      XCTAssertEqual(server.asked.last, "GET two.site.test/in")
      let got = server.cookies.last?.components(separatedBy: "; ").sorted()
      XCTAssertEqual(got, strict ? ["lax=1", "strict=1"] : ["lax=1"], "\(short), known \(known)")
    }
  }

  func testAnOlderPageThatShowsLateChangesNothingForATypedAddress() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    for guessed in [false, true] {
      let server = try Server { $0 == "tls" ? "" : "<title>\($0)</title>" }
      let tab = Tab(through: server)
      tab.sites.tell(["two.site.test"])
      try keepCookies(in: tab)
      let typed = URL(string: "\(guessed ? "https" : "http")://two.site.test/in")!
      tab.view.show(typed, by: .person, guessed: guessed)
      tab.view.guardian.webView(tab.view, didCommit: nil)
      spin("the page shows", until: { tab.view.title == "two.site.test/in" })
      let got = server.cookies.last?.components(separatedBy: "; ").sorted()
      XCTAssertEqual(got, ["lax=1", "strict=1"], "guessed \(guessed)")
    }
  }

  func testAFormThatWaitsDoesNotEndTheAttemptOfATypedAddress() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    var hangs = true
    let server = try Server { $0 == "tls" ? (hangs ? nil : "") : "<title>\($0)</title>" }
    let tab = Tab(through: server)
    tab.sites.tell(["two.site.test"])
    showForm(in: tab)
    tab.view.show(URL(string: "http://two.site.test/in")!, by: .person)
    spin("HTTPS is tried", until: { server.encrypted > 0 })
    send(to: URL(string: "http://nobody.other.test/")!, in: tab)
    spin("the form waits", until: { tab.answer != nil })
    rest()
    XCTAssertEqual(server.asked, [])
    hangs = false
    server.drop()
    spin("the page shows", until: { tab.view.title == "two.site.test/in" })
    XCTAssertEqual(server.asked, ["GET two.site.test/in"])
  }

  func testAFormThePersonSendsEndsTheQuestionThatWaitedBehindIt() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    var hangs = true
    let server = try Server { $0 == "tls" ? (hangs ? nil : "") : "<title>\($0)</title>" }
    let tab = Tab(through: server)
    showForm(in: tab)
    let typed = URL(string: "http://two.site.test/in")!
    tab.view.show(typed, by: .person)
    spin("HTTPS is tried", until: { server.encrypted > 0 })
    send(to: URL(string: "http://nobody.other.test/")!, in: tab)
    spin("the form waits", until: { tab.answer != nil })
    tab.view.guardian.start(URL(string: "http://files.third.test/a.zip")!)
    hangs = false
    server.drop()
    spin("HTTPS fails", until: { tab.sites.known(typed) == .page })
    server.holds = "nobody.other.test/"
    tab.say(true)
    spin("the form is sent", until: { !server.asked.isEmpty })
    spin("the file is asked about", until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.map(\.host), ["nobody.other.test", "files.third.test"])
    tab.say(false)
    rest(1)
    XCTAssertEqual(tab.questions.count, 2)
    server.letGo()
    spin("the answer shows", until: { tab.view.title == "nobody.other.test/" })
    XCTAssertEqual(server.asked, ["POST nobody.other.test/ a=b"])
  }

  func testAPageBringsOneQuestionUntilThePersonActsAndCannotChangeItsHost() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let server = try Server { $0 == "tls" ? "" : "<title>\($0)</title>" }
    let tab = Tab(through: server)
    try start(tab, at: "https://one.site.test/")
    move(tab, to: "http://a.site.test/")
    spin("the question comes", until: { tab.answer != nil })
    for name in ["b", "c"] {
      move(tab, to: "http://\(name).site.test/")
      rest(1)
      XCTAssertNil(tab.answer)
    }
    XCTAssertEqual(tab.questions.map(\.host), ["a.site.test"])
    tab.view.show(URL(string: "http://d.site.test/")!, by: .person)
    spin("the person's own question comes", until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.last?.host, "d.site.test")
    XCTAssertEqual(server.asked, [])
  }

  func testRedirectsThatComeBackToAWebsiteAlreadyTriedEndWithAQuestion() throws {
    guard #available(macOS 14, *) else { throw XCTSkip("A proxy needs macOS 14.") }
    let server = try Server { $0 == "tls" ? nil : "" }
    let tab = Tab(through: server)
    let a = URL(string: "http://a.site.test/")!
    let records = { tab.view.records }
    var form = URLRequest(url: URL(string: "http://c.third.test/")!)
    form.httpMethod = "POST"
    var answers: [Answers] = []
    tab.view.show(a, by: .person)
    for next in [URL(string: "http://b.other.test/")!, a] {
      spin("HTTPS is tried", until: { records().hasStarted(records().navigation) })
      XCTAssertNil(tab.answer)
      answers.append(decide(form, by: NSObject(), in: tab))
      answers.append(decide(URLRequest(url: next), by: records().navigation, in: tab))
    }
    spin("the question comes", for: 5, until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.map(\.host), ["c.third.test", "a.site.test"])
    XCTAssertEqual(server.asked, [])
    tab.view.stop()
    XCTAssertEqual(answers.map(\.ways), Array(repeating: [.cancel], count: 4))
  }

  func testAQuestionAboutAFileWaitsBehindAnOpenOne() throws {
    let server = try Server { $0 == "tls" ? "" : "file" }
    let tab = Tab()
    tab.view.show(server.url(), by: .person)
    spin("the question comes", until: { tab.answer != nil })
    tab.view.guardian.start(server.url("/a.zip", host: "localhost"))
    rest()
    XCTAssertEqual(tab.questions.map(\.host), ["127.0.0.1"])
    tab.say(false)
    spin("the file is asked about", until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.map(\.host), ["127.0.0.1", "localhost"])
  }

  func testAPageThatCrashedIsNotTriedAnyFurther() throws {
    let server = try Server { $0 == "tls" ? nil : "<title>Plain</title>" }
    for hosts in [[], ["127.0.0.1"]] {
      let tab = Tab(patience: 0.4)
      tab.sites.tell(hosts)
      tab.view.show(server.url(scheme: "https"), by: .person, guessed: true)
      rest(0.2)
      tab.view.crashed()
      rest(1)
      XCTAssertEqual(tab.questions.count, 0)
      XCTAssertEqual(server.asked, [])
    }
  }

  func testAQuestionClosedByLiquidLeavesNoPageWaiting() throws {
    var hangs = true
    let server = try Server { $0 == "tls" ? (hangs ? nil : "") : "<title>Plain</title>" }
    let tab = Tab(patience: 0.4)
    tab.view.show(server.url(scheme: "https"), by: .person, guessed: true)
    spin("the question comes", until: { tab.answer != nil })
    tab.view.guardian.dialogs.end()
    hangs = false
    server.drop()
    spin("the question comes again", until: { tab.answer != nil })
    tab.say(true)
    spin("the page shows", until: { tab.view.title == "Plain" })
  }

  func testAnAddressTypedWithoutASchemeMayFallBackButOneWithHttpsMayNot() throws {
    let server = try Server { $0 == "tls" ? "" : "<title>Plain</title>" }
    let typed = Tab()
    typed.view.show(server.url(scheme: "https"), by: .person, guessed: true)
    spin("the question comes", until: { typed.answer != nil })
    typed.say(true)
    spin("the page shows", until: { typed.view.title == "Plain" })
    let explicit = Tab()
    explicit.view.show(server.url(scheme: "https"), by: .person)
    spin("the failure shows", until: { !explicit.failures.isEmpty })
    XCTAssertEqual(explicit.questions.count, 0)
  }

  func testAServerThatNeverAnswersIsAskedAboutInTimeAndGetsNothingAfterCancel() throws {
    let server = try Server { $0 == "tls" ? nil : "<title>Plain</title>" }
    let tab = Tab(patience: 0.4)
    tab.view.show(server.url(scheme: "https"), by: .person, guessed: true)
    spin("the question comes", for: 5, until: { tab.answer != nil })
    XCTAssertEqual(server.met, 1)
    tab.say(false)
    spin("the load ends", for: 2, until: { !tab.view.isLoading })
    spin("WebKit closes the connection", until: { server.open == 0 })
    XCTAssertEqual(server.met, 1)
    XCTAssertEqual(server.asked, [])
    XCTAssertEqual(tab.questions.count, 1)
  }

  private func showForm(in tab: Tab) {
    tab.view.loadHTMLString("<title>Form</title>", baseURL: URL(string: "https://form.example/"))
    spin("the form shows", until: { tab.view.title == "Form" })
  }

  private func send(to url: URL, in tab: Tab) {
    run(
      """
      { const form = document.createElement('form'); form.method = 'post';
      form.action = '\(url)'; form.innerHTML = '<input name=a value=b>';
      document.body.append(form); form.submit() }
      """, tab)
  }

  func testAFormIsHeldAndSentOnceAfterTheAnswer() throws {
    let server = try Server { $0 == "tls" ? "" : "<title>Got it</title>" }
    let tab = Tab()
    showForm(in: tab)
    let send = { (time: Int) in self.send(to: server.url("/send?\(time)"), in: tab) }
    send(1)
    spin("the question comes", until: { tab.answer != nil })
    XCTAssertEqual(tab.questions.map(\.reason), [.form])
    rest()
    XCTAssertEqual(server.met, 0)
    tab.say(false)
    rest()
    XCTAssertEqual(server.asked, [])
    let told = tab.statuses
    send(2)
    spin("the page is refused", until: { tab.statuses > told })
    XCTAssertEqual(tab.questions.count, 1, "a page asks no second time by itself")
    tab.view.guardian.encryption.forgive()
    send(3)
    spin("the question comes again", until: { tab.answer != nil })
    tab.say(true)
    spin("the form arrives", until: { tab.view.title == "Got it" })
    XCTAssertEqual(server.asked, ["POST /send?3 a=b"])
  }

  func testBackToAPageWhosePermissionIsGoneAsksAndKeepsTheHistory() throws {
    let server = try Server { $0 == "tls" ? "" : "<title>\($0)</title>" }
    let tab = Tab()
    tab.sites.tell(["127.0.0.1"])
    for path in ["/one", "/two"] {
      tab.view.show(server.url(path), by: .person)
      spin("\(path) shows", until: { tab.view.title == path })
    }
    tab.sites.tell([])
    tab.view.go(to: tab.view.backForwardList.backItem)
    spin("the question comes", until: { tab.answer != nil })
    tab.say(true)
    spin("the first page shows", until: { tab.view.title == "/one" })
    XCTAssertTrue(tab.view.canGoForward)
  }

  func testAQuestionEndsWithItsLoad() throws {
    let server = try Server { $0 == "tls" ? "" : "<title>Plain</title>" }
    let tab = Tab()
    tab.view.show(server.url(), by: .person)
    spin("the question comes", until: { tab.answer != nil })
    tab.view.show(server.url("/other"), by: .person)
    XCTAssertNil(tab.answer)
    spin("the next question comes", until: { tab.answer != nil })
    tab.view.stop()
    XCTAssertNil(tab.answer)
    rest()
    XCTAssertEqual(server.asked, [])
    XCTAssertEqual(tab.remembered, [])
  }

  func testAFileOverHttpWaitsForTheAnswer() throws {
    let server = try Server { $0 == "tls" ? "" : "file" }
    let tab = Tab()
    tab.view.guardian.start(server.url("/a.zip"))
    XCTAssertEqual(tab.questions.map(\.reason), [.file])
    tab.say(false)
    rest()
    XCTAssertEqual(server.asked, [])
    tab.view.guardian.start(server.url("/a.zip"))
    spin("the question comes again", until: { tab.answer != nil })
    tab.say(true)
    spin("the file arrives", until: { tab.requests.contains { if case .downloaded = $0 { true } else { false } } })
    XCTAssertEqual(server.asked, ["GET /a.zip"])
  }

  func testADownloadThatMovesToAnUnencryptedAddressIsAskedAboutOrEnds() throws {
    let last = try Server { $0 == "tls" ? "" : "file" }
    let first = try Server { _ in last.url("/b.zip", host: "localhost").absoluteString }
    for accepts in [false, true] {
      let tab = Tab()
      tab.sites.tell(["127.0.0.1"])
      tab.view.guardian.start(first.url("/a.zip"))
      spin("the question comes", until: { tab.answer != nil })
      XCTAssertEqual(tab.questions[0].host, "localhost")
      XCTAssertEqual(last.asked, [])
      tab.say(accepts)
      spin("the download ends", until: { !tab.requests.isEmpty })
      XCTAssertEqual(last.asked, accepts ? ["GET /b.zip"] : [])
    }
  }

  func testACertificateNobodyCanTrustIsNamedAndNeverPassedOver() throws {
    let folder = FileManager.default.temporaryDirectory
      .appendingPathComponent("liquid-certificate-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let told = Pipe()
    func start(_ program: String, _ words: [String], out: Any = FileHandle.nullDevice) throws -> Process {
      let made = Process()
      made.executableURL = URL(fileURLWithPath: program)
      made.currentDirectoryURL = folder
      made.arguments = words
      made.standardInput = FileHandle.nullDevice
      made.standardOutput = out
      made.standardError = FileHandle.nullDevice
      try made.run()
      return made
    }
    try start(
      "/usr/bin/openssl",
      [
        "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "key.pem", "-out", "cert.pem",
        "-days", "2", "-subj", "/CN=localhost",
      ]
    ).waitUntilExit()
    let server = try start("/usr/bin/python3", ["-c", tlsServer], out: told)
    defer { server.terminate() }
    let line = String(decoding: told.fileHandleForReading.availableData, as: UTF8.self)
    let port = try XCTUnwrap(Int(line.trimmingCharacters(in: .whitespacesAndNewlines)))
    let plain = try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/"))
    let asked = Tab()
    asked.view.show(plain, by: .person)
    spin("the question comes", until: { asked.answer != nil })
    XCTAssertEqual(asked.questions[0].reason, .certificate)
    XCTAssertEqual(asked.questions[0].title, "127.0.0.1 has no valid certificate")
    let typed = Tab()
    typed.view.show(try XCTUnwrap(URL(string: "https://127.0.0.1:\(port)/")), by: .person, guessed: true)
    spin("the failure shows", until: { !typed.failures.isEmpty })
    XCTAssertEqual(typed.questions.count, 0)
    XCTAssertEqual(typed.failures, [NSURLErrorServerCertificateUntrusted])
  }

  func testAnHtmlRenderReachesHttpOnlyOnThisComputer() throws {
    let server = try Server { $0 == "tls" ? "" : "ok" }
    let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 200, height: 200))
    var ready = false
    keepEncrypted(view) {
      XCTAssertNil($0)
      ready = true
    }
    spin("the rules are there", until: { ready })
    view.loadHTMLString("<title>Render</title>", baseURL: nil)
    spin("the render shows", until: { view.title == "Render" })
    for host in ["localhost", "127.0.0.1", "a.localhost", "localhost:1@a.localhost"] {
      var over: Result<Any?, Error>?
      view.callAsyncJavaScript(
        """
        const picture = new Image()
        return new Promise((over) => {
          picture.onload = picture.onerror = () => over(true)
          picture.src = url
        })
        """, arguments: ["url": server.url("/\(host.prefix(9))-\(host.count)", host: host).absoluteString],
        in: nil, in: .page
      ) { over = $0.map { $0 } }
      spin("the picture of \(host) ends", until: { over != nil })
      XCTAssertEqual(try over?.get() as? Bool, true)
    }
    XCTAssertEqual(Set(server.asked), ["GET /localhost-9", "GET /127.0.0.1-9"])
  }

  func testTabsShareTheMemoryOfTheirProfileOnly() throws {
    var told: [[String: Any]] = []
    let views = BrowserViews { method, args, _ in
      if method == "allowed" { told.append(args) }
    }
    for (id, profile) in [(Int64(1), "incognito"), (2, "incognito"), (3, "default")] {
      views.call("open", ["id": id, "profile": profile]) { _ in }
    }
    views.call("sites", ["profile": "default", "name": "Default", "hosts": ["old.example"]]) { _ in }
    let sites = { (id: Int64) throws -> BrowserSites in
      try XCTUnwrap(views.view(id)?.guardian.encryption.sites)
    }
    let shop = try XCTUnwrap(URL(string: "http://shop.example/"))
    let old = try XCTUnwrap(URL(string: "http://old.example/"))
    try sites(1).remember(shop)
    XCTAssertTrue(try sites(2).allows(shop))
    XCTAssertFalse(try sites(3).allows(shop))
    XCTAssertTrue(try sites(3).allows(old))
    XCTAssertEqual(told.count, 1)
    XCTAssertEqual(told[0]["profile"] as? String, "incognito")
    XCTAssertEqual(told[0]["host"] as? String, "shop.example")
    views.call("sites", ["profile": "default", "name": "Default", "hosts": [String]()]) { _ in }
    XCTAssertFalse(try sites(3).allows(old))
    for id in Int64(1)...3 { views.call("close", ["id": id]) { _ in } }
  }
}
