import Foundation

struct BrowserRecord {
  enum Asker { case person, page }
  enum State { case called, started, resting }

  let asker: Asker
  var navigation: AnyObject?
  var address: String?
  var reach: LoopbackReach?
  var leaves = false
  var state = State.started
  var running = true
}

struct BrowserRecords {
  private(set) var committed: BrowserRecord
  private(set) var pending: BrowserRecord?

  init(address: String? = nil) {
    committed = BrowserRecord(asker: .page, address: address, reach: .any, running: false)
  }

  var reach: LoopbackReach { committed.reach ?? .any }

  var loading: Bool { committed.running || (pending.map { $0.state != .resting } ?? false) }

  func wished(over address: String?) -> String? {
    guard let pending, pending.asker == .person, pending.state != .resting,
      pending.address != address
    else { return nil }
    return pending.address
  }

  private func owns(_ navigation: AnyObject?) -> Bool {
    navigation != nil && pending?.navigation === navigation
  }

  private func awaits(_ address: String?) -> Bool {
    guard let pending, pending.state == .called else { return false }
    return isSamePage(pending.address, address)
  }

  func reach(of navigation: AnyObject?, to url: URL) -> LoopbackReach {
    guard let pending, let brought = pending.reach else { return reach }
    let unnamed = navigation == nil || pending.navigation == nil
    let own = owns(navigation) || (unnamed && awaits(url.absoluteString))
    return own ? brought : reach
  }

  func reachBrought(by url: URL) -> LoopbackReach {
    guard reach != .any else { return .any }
    return .only(isLoopback(url) ? portOf(url) : nil)
  }

  mutating func limit(_ reach: LoopbackReach) { committed.reach = reach }

  mutating func call(
    _ navigation: AnyObject?, by asker: BrowserRecord.Asker, to address: String?,
    reach: LoopbackReach? = nil
  ) {
    pending = BrowserRecord(
      asker: asker, navigation: navigation, address: address, reach: reach,
      leaves: asker == .person, state: .called)
  }

  mutating func start(_ navigation: AnyObject?, to address: String?, leaves: Bool) {
    if owns(navigation) || (pending?.navigation == nil && awaits(address)) {
      pending?.navigation = navigation
      pending?.state = .started
    } else if pending?.state != .called {
      pending = BrowserRecord(asker: .page, navigation: navigation, leaves: leaves)
    }
  }

  mutating func commit(_ navigation: AnyObject?, to address: String?) -> Bool {
    let before = committed
    if let pending, owns(navigation) {
      committed = pending
      self.pending = nil
    } else {
      committed = BrowserRecord(asker: .page, navigation: navigation)
    }
    committed.reach = committed.reach ?? before.reach
    committed.address = address
    return committed.leaves
      && (committed.asker == .person || originOf(address) != originOf(before.address))
  }

  mutating func end(_ navigation: AnyObject?) -> Bool {
    if owns(navigation) {
      pending = nil
      return true
    }
    guard let navigation, committed.navigation === navigation else { return false }
    committed.running = false
    return true
  }

  mutating func move(to address: String?) {
    committed.address = address
    if awaits(address) { pending?.state = .resting }
  }

  mutating func rest() {
    pending?.state = .resting
    committed.running = false
  }

  mutating func stop() {
    pending = nil
    committed.running = false
  }
}

private func isSamePage(_ one: String?, _ other: String?) -> Bool {
  func plain(_ address: String?) -> URLComponents? {
    var parts = address.flatMap(URLComponents.init(string:))
    if parts?.path == "" { parts?.path = "/" }
    return parts
  }
  return plain(one) == plain(other)
}

func originOf(_ address: String?) -> String? {
  guard let address, let url = URL(string: address), isWeb(url) else { return address }
  return "\(url.scheme!)://\(url.host!):\(portOf(url))".lowercased()
}
