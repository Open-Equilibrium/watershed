import XCTest

@testable import Liquid

private struct Chance: RandomNumberGenerator {
  var state: UInt64

  mutating func next() -> UInt64 {
    state &+= 0x9E37_79B9_7F4A_7C15
    var mixed = state
    mixed = (mixed ^ (mixed >> 30)) &* 0xBF58_476D_1CE4_E5B9
    mixed = (mixed ^ (mixed >> 27)) &* 0x94D0_49BB_1331_11EB
    return mixed ^ (mixed >> 31)
  }
}

private final class Entry: NSObject {
  let address: String
  let document: Int
  var granted: Set<Int>
  var port: Int?

  init(_ address: String, document: Int, granted: Set<Int> = [], port: Int? = nil) {
    self.address = address
    self.document = document
    self.granted = granted
    self.port = port
  }
}

private final class Load {
  let navigation = NSObject()
  let address: String
  let person: Bool
  let pressed: Bool
  let entry: Entry?
  let gives: LoopbackReach?
  var answered = false
  var begun: Int?
  var heard = false
  var met = false
  var order = Int.max
  var dropped = false

  init(
    _ address: String, person: Bool = false, pressed: Bool = false, entry: Entry? = nil,
    gives: LoopbackReach? = nil
  ) {
    self.address = address
    self.person = person
    self.pressed = pressed
    self.entry = entry
    self.gives = gives
  }

  func port(from leading: Entry) -> Int? {
    if let entry { return entry.port }
    return gives.map(\.port) ?? leading.port
  }

  func grants(from leading: Entry) -> Set<Int> {
    guard let gives else { return leading.granted }
    return gives.port.map { [$0] } ?? []
  }
}

private struct Web {
  enum Event {
    case ask(Load)
    case start(Load)
    case commit(Load, Entry)
    case end(Load, failed: Bool)
    case move(Entry)
    case open

    var name: String {
      switch self {
      case .ask(let load): return "ask \(load.address)"
      case .start(let load): return "start \(load.address)"
      case .commit(let load, let entry): return "commit \(load.address):\(entry.granted)"
      case .end(let load, let failed): return "\(failed ? "fail" : "finish") \(load.address)"
      case .move(let entry): return "move \(entry.address):\(entry.granted)"
      case .open: return "open"
      }
    }
  }

  var called: Load?
  var asking: Load?
  var trying: Load?
  var history: [Entry]
  var at = 0
  var running: Load?
  var events: [Event] = []
  var lost = false
  private var asks = 0
  private var begun = 0
  private var documents = 0

  init(_ first: Entry) { history = [first] }

  var page: Entry { history[at] }

  var idle: Bool { called == nil && asking == nil && trying == nil && running == nil }

  private mutating func drop() {
    if let asking {
      lost = true
      asking.dropped = true
    }
    asking = nil
  }

  private mutating func fail() {
    if let trying { events.append(.end(trying, failed: true)) }
    trying = nil
  }

  private mutating func push(_ entry: Entry) {
    history = history[...at] + [entry]
    at += 1
  }

  mutating func ask(_ load: Load) {
    drop()
    asks += 1
    load.order = asks
    if let entry = load.entry {
      guard let to = history.firstIndex(of: entry) else { return lost = true }
      if entry.document == page.document {
        fail()
        at = to
        return events.append(.move(entry))
      }
    } else if load.address.contains("#"), document(load.address) == document(page.address) {
      fail()
      return move(to: load.address)
    }
    asking = load
    events.append(.ask(load))
  }

  mutating func take() {
    guard let load = called else { return }
    called = nil
    ask(load)
  }

  mutating func begin() {
    guard let load = asking, load.answered else { return }
    asking = nil
    fail()
    begun += 1
    load.begun = begun
    trying = load
    events.append(.start(load))
  }

  mutating func move(to address: String) {
    push(Entry(address, document: page.document))
    events.append(.move(page))
  }

  mutating func commit() {
    guard let load = trying else { return }
    finish(failed: true)
    trying = nil
    documents += 1
    let entry = Entry(load.address, document: documents)
    if let to = load.entry.flatMap(history.firstIndex) {
      at = to
      running = load
      return events.append(.commit(load, page))
    }
    push(entry)
    running = load
    events.append(.commit(load, entry))
  }

  mutating func finish(failed: Bool = false) {
    if let running { events.append(.end(running, failed: failed)) }
    running = nil
  }

  mutating func stop() {
    called = nil
    drop()
    fail()
    finish(failed: true)
  }

  mutating func failTry() { fail() }

  private func document(_ address: String) -> Substring { address.prefix { $0 != "#" } }
}

private struct Told {
  typealias Target = (address: String, reach: LoopbackReach, port: Int?)

  var records: BrowserRecords
  var waits: Load?
  var called = false
  var shown: Load?
  var entry: Entry
  var known: [Entry] = []
  var person = false
  var failed: Target?
  var opened: Target?

  init(_ first: Entry, limited: Bool) {
    entry = first
    records = BrowserRecords(address: first.address)
    if limited { records.limit(LoopbackReach(port: first.port)) }
  }

  var target: Target {
    if let failed { return failed }
    if let wished = records.wished(over: entry.address), let waits {
      return (wished.address ?? "", records.reach(of: wished), waits.port(from: entry))
    }
    return (entry.address, records.reach, entry.port)
  }

  mutating func call(_ load: Load) {
    waits = load
    called = true
    failed = nil
    records.call(
      load.navigation, by: load.person ? .person : .page, to: load.address, reach: load.gives)
  }

  mutating func stop() {
    waits = nil
    records.stop()
  }

  mutating func rest() {
    waits?.met = true
    records.rest()
  }

  mutating func hear(_ event: Web.Event) -> String? {
    switch event {
    case .ask(let load):
      load.answered = true
      if let waits, waits.dropped, waits.order < load.order { waits.met = true }
      records.ask(
        load.navigation, to: load.address, entry: load.entry, returns: load.entry != nil)
    case .start(let load):
      load.heard = true
      if waits === load {
        load.met = false
      } else if waits.map({ $0.met || $0.begun ?? .max < load.begun! }) ?? true {
        waits = load
        called = false
      }
      failed = nil
      records.start(load.navigation, leaves: load.pressed)
    case .commit(let load, let made):
      let own = waits === load
      person = own && called && load.person
      let left = person || load.pressed && origin(load.address) != origin(entry.address)
      if made !== load.entry {
        made.port = load.port(from: entry)
        made.granted = load.grants(from: entry)
      }
      know(made)
      shown = load
      if own { waits = nil }
      let forgives = records.commit(
        load.navigation, to: load.address, entry: made, leaves: load.pressed)
      if forgives != left { return "silence" }
    case .end(let load, let fails):
      let own = waits === load || shown === load
      let port = shown === load ? entry.port : load.port(from: entry)
      if waits === load { waits = nil }
      let record = records.end(load.navigation)
      if (record != nil) != own { return "end" }
      if fails, let record { failed = (load.address, records.reach(of: record), port) }
    case .move(let made):
      if !known.contains(made) { made.granted = entry.granted }
      let awaited = waits.flatMap { !$0.heard && $0.address == made.address ? $0 : nil }
      if let awaited, !awaited.met, called {
        made.port = awaited.gives.map(\.port) ?? (known.contains(made) ? made.port : entry.port)
        made.granted.formUnion(awaited.grants(from: entry))
      } else if !known.contains(made) {
        made.port = entry.port
      }
      know(made)
      awaited?.met = true
      records.move(to: made.address, entry: made)
    case .open: opened = (entry.address, records.reach, entry.port)
    }
    return nil
  }

  private mutating func know(_ made: Entry) {
    if !known.contains(made) { known.append(made) }
    entry = made
  }

  var disagrees: String? {
    if let port = records.reach.port, !entry.granted.contains(port) { return "granted" }
    let open = waits.flatMap { $0.met ? nil : $0 }
    let wished = open.flatMap {
      called && $0.person && $0.address != entry.address ? $0.address : nil
    }
    if records.wished(over: entry.address)?.address != wished { return "wished" }
    if records.committed.asker != (person ? .person : .page) { return "asker" }
    if records.reach.port != entry.port { return "reach" }
    if records.committed.address != entry.address { return "address" }
    if open != nil && !records.loading { return "loading" }
    if target.reach.port != target.port { return "target" }
    if let opened, opened.reach.port != opened.port { return "opened" }
    return nil
  }

  private func origin(_ address: String) -> [String] {
    Array(address.components(separatedBy: "/").prefix(3))
  }
}

final class BrowserRecordsTests: XCTestCase {
  private let places = [
    "http://a.dev", "http://a.dev:81", "https://b.dev", "http://localhost:3000",
    "http://localhost:9200",
  ]

  private func fault(_ seed: UInt64) -> String? {
    var chance = Chance(state: seed)
    var limited = Bool.random(using: &chance)
    let first = Entry(
      "http://a.dev/", document: 0, granted: limited ? [3000] : [], port: limited ? 3000 : nil)
    var web = Web(first)
    var told = Told(first, limited: limited)
    var log = [limited ? "limited" : "own"]
    func random(_ range: ClosedRange<Int>) -> Int { Int.random(in: range, using: &chance) }
    func pick() -> String { "\(places.randomElement(using: &chance)!)/\(random(0...2))" }
    func part(of address: String) -> String {
      "\(address.prefix { $0 != "#" })#\(random(0...2))"
    }
    func check(_ heard: String?) -> String? {
      (heard ?? told.disagrees).map { "\($0), seed \(seed): \(log.joined(separator: " "))" }
    }
    func deliver() -> String? {
      guard !web.events.isEmpty else { return nil }
      let event = web.events.removeFirst()
      log.append("| \(event.name)")
      return check(told.hear(event))
    }
    func call(_ load: Load) {
      log.append("| \(load.person ? "person" : "Liquid") \(load.address)")
      web.called = load
      told.call(load)
    }
    func load(_ address: String, person: Bool) -> Load {
      let gives = person || !limited ? LoopbackReach(to: URL(string: address)!) : nil
      return Load(address, person: person, gives: gives)
    }
    func make(_ target: Told.Target, limited now: Bool, _ how: String) {
      log.append("| \(how) \(target.address):\(target.port ?? 0)")
      limited = now
      let port = now ? target.port : nil
      let first = Entry(
        "about:blank", document: 0, granted: port.map { [$0] } ?? [], port: port)
      web = Web(first)
      told = Told(first, limited: now)
      call(load(target.address, person: false))
    }
    for _ in 0..<60 {
      var fault: String?
      switch random(0...24) {
      case 0: call(load(pick(), person: random(0...3) > 0))
      case 1: call(load(part(of: told.entry.address), person: true))
      case 2, 3:
        guard let entry = told.known.randomElement(using: &chance) else { break }
        call(
          Load(
            entry.address, person: true, entry: entry, gives: told.records.reach(ofEntry: entry)))
      case 4: call(Load(told.entry.address, person: true))
      case 5: web.ask(Load(pick(), pressed: Bool.random(using: &chance)))
      case 6 where web.history.count > 1:
        web.ask(Load(web.history[random(1...web.history.count - 1)]))
      case 7: web.move(to: part(of: web.page.address))
      case 8, 9: web.take()
      case 10, 11: web.begin()
      case 12, 13: web.commit()
      case 14: web.finish()
      case 15: web.failTry()
      case 16 where Bool.random(using: &chance):
        web.stop()
        told.stop()
      case 17 where web.idle: told.rest()
      case 18 where random(0...2) == 0: make(told.target, limited: limited, "again")
      case 19: web.events.append(.open)
      case 20:
        if let opened = told.opened {
          make((pick(), opened.reach, opened.port), limited: true, "popup")
        }
      default: fault = deliver()
      }
      fault = fault ?? check(nil)
      if let fault { return fault }
    }
    for _ in 0..<2 {
      web.take()
      while !web.events.isEmpty { if let fault = deliver() { return fault } }
      web.begin()
      web.commit()
      web.finish()
      while !web.events.isEmpty { if let fault = deliver() { return fault } }
    }
    if web.lost { told.rest() }
    return told.records.loading ? check("still loading") : nil
  }

  func testEveryOrderOfNavigationsKeepsEachRecordItsOwn() {
    let faults = (0..<10_000).lazy.compactMap { self.fault($0) }
    if let first = faults.first { XCTFail(first) }
  }
}

extension Load {
  fileprivate convenience init(_ entry: Entry) { self.init(entry.address, entry: entry) }
}
