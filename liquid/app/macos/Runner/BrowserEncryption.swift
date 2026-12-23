import Cocoa
import WebKit

private let answersWithin: TimeInterval = 5
private let staysPlain: TimeInterval = 600
private let mostAllowed = 500
private let noAnswer: Set<Int> = [
  NSURLErrorTimedOut, NSURLErrorCannotConnectToHost, NSURLErrorNetworkConnectionLost,
  NSURLErrorSecureConnectionFailed,
]
private let badCertificate: Set<Int> = [
  NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted,
  NSURLErrorServerCertificateHasUnknownRoot, NSURLErrorServerCertificateNotYetValid,
]
private let upgradeLoop = 304
private let elsewhere = URL(string: "https://elsewhere.invalid/")

func numericHost(_ host: String) -> [UInt8]? {
  var short = in_addr()
  if inet_aton(host, &short) != 0 { return withUnsafeBytes(of: &short) { Array($0) } }
  var long = in6_addr()
  guard inet_pton(AF_INET6, host, &long) == 1 else { return nil }
  let bytes = withUnsafeBytes(of: &long) { Array($0) }
  let mapped = bytes[..<10].allSatisfy { $0 == 0 } && bytes[10...11] == [0xff, 0xff]
  return mapped ? Array(bytes[12...]) : bytes
}

func plainHost(_ url: URL) -> String? {
  guard var host = url.host?.lowercased() else { return nil }
  if host.hasSuffix(".") { host.removeLast() }
  return host.isEmpty ? nil : host
}

func isLocalNetwork(_ url: URL) -> Bool {
  guard let host = plainHost(url) else { return false }
  if isLoopback(url) { return true }
  guard let address = numericHost(host) else {
    return [".local", ".ts.net"].contains { host.hasSuffix($0) && host.count > $0.count }
  }
  guard address.count == 4 else {
    return address[0] & 0xfe == 0xfc || (address[0] == 0xfe && address[1] & 0xc0 == 0x80)
  }
  return switch (address[0], address[1]) {
  case (10, _), (192, 168), (169, 254), (172, 16...31), (100, 64...127): true
  default: false
  }
}

private func isPlain(_ url: URL) -> Bool { url.scheme?.lowercased() == "http" }

private func changed(_ url: URL, to scheme: String, dropping port: Int) -> URL? {
  var parts = URLComponents(url: url, resolvingAgainstBaseURL: false)
  parts?.scheme = scheme
  if parts?.port == port { parts?.port = nil }
  return parts?.url
}

enum PlainReason: String {
  case page, form, file, certificate

  var action: String {
    switch self {
    case .page, .certificate: "Load anyway"
    case .form: "Send anyway"
    case .file: "Download anyway"
    }
  }
}

final class BrowserSites {
  var name: String?
  var isLocal = isLocalNetwork
  var allowed: ((String) -> Void)?
  private var hosts: [String] = []
  private var plain: [String: (until: TimeInterval, reason: PlainReason)] = [:]

  func tell(_ told: [String]) { hosts = told.suffix(mostAllowed) }

  func remember(_ url: URL) {
    guard let host = plainHost(url), !hosts.contains(host) else { return }
    tell(hosts + [host])
    allowed?(host)
  }

  func allows(_ url: URL) -> Bool {
    isLocal(url) || plainHost(url).map(hosts.contains) == true
  }

  func found(_ url: URL, _ reason: PlainReason) {
    let now = ProcessInfo.processInfo.systemUptime
    plain = plain.filter { $0.value.until > now }
    if let server = server(url) { plain[server] = (now + staysPlain, reason) }
  }

  func known(_ url: URL) -> PlainReason? {
    server(url).flatMap { plain[$0] }
      .flatMap { $0.until > ProcessInfo.processInfo.systemUptime ? $0.reason : nil }
  }

  private func server(_ url: URL) -> String? { plainHost(url).map { "\($0):\(portOf(url))" } }
}

private final class Course {
  var trail: [URL?]
  var tried: Set<String> = []
  var moved = false

  init(_ trail: [URL?] = []) { self.trail = trail }

  func site(leadingTo url: URL) -> URL? {
    let others = trail.filter { $0.flatMap(plainHost) != plainHost(url) }
    let hosts = Set(others.map { $0.flatMap(plainHost) })
    if hosts.isEmpty { return trail.isEmpty ? nil : url }
    return hosts.count == 1 && hosts.first! != nil ? others[0] : elsewhere
  }
}

private final class Attempt {
  let plain: URL
  let course: Course
  let explicit: Bool
  let pressed: Bool
  var navigation: AnyObject?
  var begun: Bool
  var answered = false
  var timed = false
  var asked = false
  var over = false

  init(
    _ plain: URL, on course: Course, by navigation: AnyObject?, explicit: Bool, pressed: Bool,
    begun: Bool
  ) {
    self.plain = plain
    self.course = course
    self.navigation = navigation
    self.explicit = explicit
    self.pressed = pressed
    self.begun = begun
  }
}

final class PageEncryption {
  enum Way { case allow, upgrade, cancel }

  weak var view: BrowserView?
  let sites: BrowserSites
  var patience = answersWithin
  private let dialogs: PageDialogs
  private let press: PersonPress
  private var attempt: Attempt?
  private let courses = NSMapTable<AnyObject, Course>(
    keyOptions: [.weakMemory, .objectPointerPersonality], valueOptions: .strongMemory)
  private var spent = false
  private(set) var left = false

  init(_ sites: BrowserSites, asking dialogs: PageDialogs, press: PersonPress) {
    self.sites = sites
    self.dialogs = dialogs
    self.press = press
  }

  func opens(_ navigation: AnyObject?) {
    if let navigation { courses.setObject(Course(), forKey: navigation) }
  }

  func guess(_ url: URL, by navigation: AnyObject?) {
    guard let plain = changed(url, to: "http", dropping: 443) else { return }
    let course = course(of: navigation, from: nil)
    if let host = plainHost(plain) { course.tried.insert(host) }
    begin(
      Attempt(plain, on: course, by: navigation, explicit: false, pressed: true, begun: false))
  }

  func guessesPlain(_ url: URL) -> URL? {
    guard let plain = changed(url, to: "http", dropping: 443), sites.known(plain) == .page
    else { return nil }
    return plain
  }

  func decide(
    _ request: URLRequest, by navigation: AnyObject?, from source: PageFrame?, returns: Bool,
    pressed: Bool, answer: @escaping (Way) -> Void
  ) {
    let before = attempt.flatMap { $0.navigation === navigation ? $0 : nil }
    dialogs.endOwn()
    guard let view, let url = request.url, isWeb(url) else { return answer(.allow) }
    let course = course(of: navigation, from: source)
    let moved = course.moved
    let site = course.site(leadingTo: url)
    course.moved = true
    course.trail.append(url)
    if let before, !before.begun {
      before.begun = true
      if !isPlain(url) { return answer(.allow) }
    }
    guard isPlain(url), !sites.isLocal(url) else {
      if let before { before.answered = true } else { attempt = nil }
      return answer(.allow)
    }
    if before != nil { attempt = nil }
    if let host = plainHost(url), course.tried.contains(host) { sites.found(url, .page) }
    let get = (request.httpMethod ?? "GET").uppercased() == "GET"
    let person = view.records.asker(of: navigation) == .person || pressed
    if get, !returns, sites.known(url) == nil, person || !leadsBack(to: url) {
      if let host = plainHost(url) { course.tried.insert(host) }
      let own = moved || !upgrades(url)
      let trial = Attempt(
        url, on: course, by: own ? nil : navigation, explicit: true, pressed: person, begun: !own)
      if !own {
        begin(trial)
        return answer(.upgrade)
      }
      guard let encrypted = changed(url, to: "https", dropping: 80) else { return answer(.cancel) }
      let asker = view.records.asker(of: navigation)
      answer(.cancel)
      trial.navigation = view.lead(to: encrypted, by: asker, from: site)
      hand(course, from: navigation, to: trial.navigation)
      return begin(trial)
    }
    if sites.allows(url) {
      attempt = nil
      return answer(.allow)
    }
    ask(get ? sites.known(url) ?? .page : .form, url, of: navigation, pressed: person) {
      [weak self] _, yes in
      if yes { self?.attempt = nil }
      answer(yes ? .allow : .cancel)
    }
  }

  func mayFetch(_ url: URL, answer: @escaping (Bool) -> Void) {
    if !isPlain(url) || sites.allows(url) { return answer(true) }
    guard view != nil else { return answer(false) }
    ask(.file, url, of: nil, pressed: true) { _, yes in answer(yes) }
  }

  func mayShow(_ url: URL, by navigation: AnyObject?, answer: @escaping (Bool) -> Void) {
    let trial = attempt.flatMap { $0.navigation === navigation ? $0 : nil }
    let pressed = trial?.pressed ?? (view?.records.asker(of: navigation) == .person)
    if trial != nil { attempt = nil }
    dialogs.endOwn()
    guard isPlain(url), !sites.allows(url) else { return answer(true) }
    sites.found(url, .page)
    ask(.page, url, of: navigation, pressed: pressed) { _, yes in answer(yes) }
  }

  func failed(_ error: Error, by navigation: AnyObject?) -> Bool {
    guard let trial = attempt, trial.navigation === navigation else { return false }
    let error = error as NSError
    let loops = error.domain == "WebKitErrorDomain" && error.code == upgradeLoop
    let reason: PlainReason
    if loops || (!trial.answered && noAnswer.contains(error.code)) {
      reason = .page
    } else if trial.explicit, !trial.answered, badCertificate.contains(error.code) {
      reason = .certificate
    } else {
      attempt = nil
      left = false
      if trial.asked { dialogs.endOwn() }
      return false
    }
    sites.found(trial.plain, reason)
    if trial.asked, reason == .page {
      trial.over = true
      view?.waits(navigation, at: trial.plain)
      return true
    }
    attempt = nil
    if trial.asked { dialogs.endOwn() }
    if sites.allows(trial.plain) {
      lead(trial)
    } else {
      ask(reason, trial.plain, of: navigation, pressed: trial.pressed) { [weak self] _, yes in
        if yes { self?.lead(trial) }
      }
    }
    return true
  }

  func shown(_ navigation: AnyObject?) {
    if let navigation { courses.removeObject(forKey: navigation) }
    if attempt?.navigation === navigation || view?.records.navigation !== attempt?.navigation {
      attempt = nil
    }
    left = false
  }

  func leftPage() { left = attempt != nil }

  func forgive() { spent = false }

  func leaves(by asker: BrowserRecord.Asker) {
    attempt = nil
    left = false
    if asker == .person { forgive() }
  }

  func started(_ navigation: AnyObject?) {
    guard let attempt, attempt.navigation === navigation, !attempt.timed else { return }
    attempt.timed = true
    time(attempt)
  }

  private func begin(_ trial: Attempt) {
    attempt = trial
    if view?.records.hasStarted(trial.navigation) == true { started(trial.navigation) }
  }

  private func time(_ trial: Attempt) {
    DispatchQueue.main.asyncAfter(deadline: .now() + patience) { [weak self, weak trial] in
      guard let self, let trial, self.attempt === trial, !trial.answered else { return }
      if self.dialogs.busy { return self.time(trial) }
      if self.sites.allows(trial.plain) {
        self.attempt = nil
        self.sites.found(trial.plain, .page)
        return self.lead(trial)
      }
      trial.asked = true
      self.ask(.page, trial.plain, of: nil, pressed: trial.pressed) { [weak self] ended, yes in
        guard let self else { return }
        trial.asked = false
        if yes {
          self.attempt = nil
          self.sites.found(trial.plain, .page)
          self.lead(trial)
        } else if !ended {
          self.view?.stop()
        } else if trial.over {
          if self.attempt === trial { self.attempt = nil }
          self.view?.settle(trial.navigation)
        }
      }
    }
  }

  private func lead(_ trial: Attempt) {
    guard let view else { return }
    let asker = view.records.asker(of: trial.navigation)
    let site = trial.course.site(leadingTo: trial.plain)
    let started = view.lead(to: trial.plain, by: asker, from: site)
    hand(trial.course, from: trial.navigation, to: started)
  }

  private func ask(
    _ reason: PlainReason, _ url: URL, of navigation: AnyObject?, pressed: Bool,
    answer: @escaping (_ ended: Bool, _ yes: Bool) -> Void
  ) {
    guard let host = plainHost(url), pressed || !spent else {
      answer(false, false)
      return view?.declined(navigation) ?? ()
    }
    spent = true
    press.end()
    view?.waits(navigation, at: url)
    dialogs.askOwn(BrowserDialog(asking: reason, about: host, at: url, in: sites.name)) {
      [weak self] given in
      guard let self else { return answer(true, false) }
      if given.accept {
        self.spent = false
        self.sites.remember(url)
        self.view?.goesOn(navigation)
        if reason != .file { self.dialogs.endPages() }
      }
      answer(given.ended, given.accept)
      if given.accept { return }
      self.left = false
      if given.ended { self.view?.settle(navigation) } else { self.view?.declined(navigation) }
    }
  }

  private func course(of navigation: AnyObject?, from source: PageFrame?) -> Course {
    guard let navigation else {
      let unknown = Course([nil])
      unknown.moved = true
      return unknown
    }
    if let course = courses.object(forKey: navigation) { return course }
    let made = Course([source.flatMap { $0.main ? URL(string: $0.origin) : nil }])
    courses.setObject(made, forKey: navigation)
    return made
  }

  private func hand(_ course: Course, from ended: AnyObject?, to navigation: AnyObject?) {
    course.moved = false
    if let ended { courses.removeObject(forKey: ended) }
    if let navigation { courses.setObject(course, forKey: navigation) }
  }

  private func leadsBack(to url: URL) -> Bool {
    guard let shown = view?.address.flatMap(URL.init(string:)) else { return false }
    return shown.scheme == "https" && plainHost(shown) == plainHost(url)
  }

  private func upgrades(_ url: URL) -> Bool {
    guard #available(macOS 15.2, *), let host = plainHost(url), numericHost(host) == nil
    else { return false }
    return view?.address.flatMap(URL.init(string:))?.scheme == "https"
  }
}

extension BrowserDialog {
  init(asking reason: PlainReason, about host: String, at url: URL, in profile: String?) {
    let risk = "thers on your network can read and change what you see and type there."
    let kept = "Liquid remembers your choice for this website"
    let first =
      switch reason {
      case .page: "O\(risk)"
      case .form: "The form on this page is sent there as plain text. O\(risk)"
      case .file: "The file comes from there without encryption. O\(risk)"
      case .certificate:
        "Its encrypted connection cannot be trusted. Without encryption, o\(risk)"
      }
    self.init(
      kind: .unencrypted, host: host,
      text: "\(first) \(kept) \(profile.map { "in the profile \($0)" } ?? "until it quits").",
      focused: true, reason: reason, url: url.absoluteString)
  }
}

private let renderRules = """
  [
    {"trigger": {"url-filter": "^http://"}, "action": {"type": "block"}},
    {"trigger": {"url-filter": "^ws://"}, "action": {"type": "block"}},
    {"trigger": {"url-filter": "^[a-z]+://localhost/"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^[a-z]+://localhost:[0-9]+/"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^[a-z]+://127\\\\.0\\\\.0\\\\.1/"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^[a-z]+://127\\\\.0\\\\.0\\\\.1:[0-9]+/"}, "action": {"type": "ignore-previous-rules"}}
  ]
  """

func keepEncrypted(_ view: WKWebView, done: @escaping (String?) -> Void) {
  guard let store = WKContentRuleListStore.default() else { return done("WebKit has no rules.") }
  store.compileContentRuleList(
    forIdentifier: "encrypted", encodedContentRuleList: renderRules
  ) { rules, error in
    guard let rules else { return done(error?.localizedDescription ?? "WebKit has no rules.") }
    view.configuration.userContentController.add(rules)
    done(nil)
  }
}
