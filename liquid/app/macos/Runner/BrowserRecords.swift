import Foundation

struct BrowserRecord {
  enum Asker { case person, page }
  enum State { case called, started, waiting, resting }

  let asker: Asker
  var navigation: AnyObject?
  var address: String?
  var reach: LoopbackReach?
  var leaves = false
  var state = State.started
  var asked = false
  var running = true
}

private final class Kept: NSObject {
  let reach: LoopbackReach

  init(_ reach: LoopbackReach) { self.reach = reach }
}

struct BrowserRecords {
  private(set) var committed: BrowserRecord
  private(set) var pending: BrowserRecord?
  private(set) var limited = false
  private let kept = NSMapTable<AnyObject, Kept>(
    keyOptions: [.weakMemory, .objectPointerPersonality], valueOptions: .strongMemory)

  init(address: String? = nil) {
    committed = BrowserRecord(asker: .page, address: address, running: false)
  }

  var navigation: AnyObject? { pending?.navigation }

  var reach: LoopbackReach { committed.reach ?? .none }

  var loading: Bool {
    committed.running || pending?.state == .called || pending?.state == .started
  }

  func asker(of navigation: AnyObject?) -> BrowserRecord.Asker {
    owns(navigation) ? pending?.asker ?? .page : .page
  }

  mutating func wait(_ navigation: AnyObject?, at address: String) {
    guard owns(navigation) else { return }
    pending?.state = .waiting
    pending?.address = address
  }

  mutating func goOn(_ navigation: AnyObject?) {
    if owns(navigation), pending?.state == .waiting { pending?.state = .started }
  }

  func hasStarted(_ navigation: AnyObject?) -> Bool {
    owns(navigation) && pending?.state != .called
  }

  func wished(over address: String?) -> BrowserRecord? {
    guard let pending, pending.asker == .person, pending.state != .resting,
      pending.address != address
    else { return nil }
    return pending
  }

  func reach(of record: BrowserRecord) -> LoopbackReach {
    record.reach ?? reach(of: record.navigation)
  }

  func reach(of navigation: AnyObject?) -> LoopbackReach { kept(for: navigation) ?? reach }

  func reach(ofEntry entry: AnyObject?) -> LoopbackReach { kept(for: entry) ?? .none }

  private func kept(for owner: AnyObject?) -> LoopbackReach? {
    owner.flatMap { kept.object(forKey: $0)?.reach }
  }

  private func keep(_ reach: LoopbackReach?, for owner: AnyObject?) {
    if let reach, let owner { kept.setObject(Kept(reach), forKey: owner) }
  }

  private func owns(_ navigation: AnyObject?) -> Bool {
    navigation != nil && pending?.navigation === navigation
  }

  private func awaits(_ address: String?) -> Bool {
    guard let pending, pending.state == .called else { return false }
    return isSamePage(pending.address, address)
  }

  mutating func limit(_ reach: LoopbackReach) {
    limited = true
    committed.reach = reach
  }

  mutating func call(
    _ navigation: AnyObject?, by asker: BrowserRecord.Asker, to address: String?,
    reach: LoopbackReach? = nil
  ) {
    pending = BrowserRecord(
      asker: asker, navigation: navigation, address: address, reach: reach,
      leaves: asker == .person, state: .called)
    keep(reach, for: navigation)
  }

  mutating func ask(
    _ navigation: AnyObject?, to address: String?, entry: AnyObject?, returns: Bool
  ) {
    if pending?.navigation == nil, awaits(address) {
      pending?.navigation = navigation
      keep(pending?.reach, for: navigation)
    }
    if owns(navigation) {
      pending?.asked = true
      return
    }
    if pending?.state == .called, pending?.asked == true { pending?.state = .resting }
    if returns, navigation !== committed.navigation {
      keep(reach(ofEntry: entry), for: navigation)
    }
  }

  mutating func start(_ navigation: AnyObject?, leaves: Bool) {
    if owns(navigation) {
      pending?.state = .started
    } else if pending?.state != .called {
      pending = BrowserRecord(asker: .page, navigation: navigation, leaves: leaves)
    }
  }

  mutating func commit(
    _ navigation: AnyObject?, to address: String?, entry: AnyObject?, leaves: Bool
  ) -> Bool {
    let before = committed
    var made = BrowserRecord(asker: .page, navigation: navigation, leaves: leaves)
    if let pending, owns(navigation) {
      made = pending
      self.pending = nil
    }
    made.reach = reach(of: made)
    made.address = address
    committed = made
    if let navigation { kept.removeObject(forKey: navigation) }
    keep(made.reach, for: entry)
    return made.leaves
      && (made.asker == .person || originOf(address) != originOf(before.address))
  }

  mutating func end(_ navigation: AnyObject?) -> BrowserRecord? {
    if owns(navigation) {
      defer { pending = nil }
      return pending
    }
    guard let navigation, committed.navigation === navigation else { return nil }
    committed.running = false
    return committed
  }

  mutating func move(to address: String?, entry: AnyObject?) {
    let given = awaits(address) ? pending?.reach : nil
    if awaits(address) { pending?.state = .resting }
    committed.address = address
    committed.reach = given ?? kept(for: entry) ?? reach
    keep(committed.reach, for: entry)
  }

  mutating func rest() {
    if pending?.state != .waiting { pending?.state = .resting }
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
