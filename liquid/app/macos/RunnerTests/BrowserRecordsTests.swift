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

private final class Load {
  let navigation = NSObject()
  let address: String
  let person: Bool
  let pressed: Bool
  let brings: LoopbackReach?
  var begun: Int?
  var heard = false
  var met = false

  init(_ address: String, person: Bool = false, pressed: Bool = false, brings: LoopbackReach? = nil)
  {
    self.address = address
    self.person = person
    self.pressed = pressed
    self.brings = brings
  }
}

private struct Web {
  enum Event {
    case start(Load)
    case commit(Load)
    case end(Load)
    case move(String)

    var name: String {
      switch self {
      case .start(let load): return "start \(load.address)"
      case .commit(let load): return "commit \(load.address)"
      case .end(let load): return "end \(load.address)"
      case .move(let address): return "move \(address)"
      }
    }
  }

  var asked: Load?
  var trying: Load?
  var page = Load("http://a.dev/")
  var running = false
  var events: [Event] = []
  private var begun = 0

  var idle: Bool { asked == nil && trying == nil && !running }

  private mutating func drop() {
    if let trying { events.append(.end(trying)) }
    trying = nil
  }

  mutating func begin(_ load: Load) {
    begun += 1
    load.begun = begun
    drop()
    trying = load
    events.append(.start(load))
  }

  mutating func take() {
    guard let load = asked else { return }
    asked = nil
    guard load.address.contains("#"), document(load.address) == document(page.address) else {
      return begin(load)
    }
    drop()
    move(to: load.address)
  }

  mutating func move(to address: String) {
    page = Load(address, person: page.person)
    events.append(.move(address))
  }

  mutating func commit() {
    guard let trying else { return }
    finish()
    self.trying = nil
    page = trying
    running = true
    ending = trying
    events.append(.commit(trying))
  }

  private var ending: Load?

  mutating func finish() {
    if running, let ending { events.append(.end(ending)) }
    running = false
  }

  mutating func fail() { drop() }

  mutating func stop() {
    asked = nil
    drop()
    finish()
  }

  private func document(_ address: String) -> Substring { address.prefix { $0 != "#" } }
}

private struct Told {
  var records = BrowserRecords(address: "http://a.dev/")
  var waits: Load?
  var called = false
  var shown: Load?
  var address = "http://a.dev/"
  var reach = LoopbackReach.any

  mutating func limit() {
    reach = .only(3000)
    records.limit(reach)
  }

  mutating func call(_ load: Load) {
    waits = load
    called = true
    records.call(
      load.navigation, by: load.person ? .person : .page, to: load.address, reach: load.brings)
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
    case .start(let load):
      load.heard = true
      if waits === load {
        load.met = false
      } else if waits.map({ $0.met || $0.begun ?? .max < load.begun! }) ?? true {
        waits = load
        called = false
      }
      records.start(load.navigation, to: load.address, leaves: load.pressed)
    case .commit(let load):
      let known = waits === load
      let person = known && called && load.person
      let left = person || known && load.pressed && origin(load.address) != origin(address)
      reach = person ? load.brings ?? reach : reach
      address = load.address
      shown = load
      if known { waits = nil }
      if records.commit(load.navigation, to: load.address) != left { return "silence" }
      if records.committed.asker != (person ? .person : .page) { return "asker" }
    case .end(let load):
      let known = waits === load || shown === load
      if waits === load { waits = nil }
      if records.end(load.navigation) != known { return "end" }
    case .move(let address):
      self.address = address
      if let waits, !waits.heard, waits.address == address { waits.met = true }
      records.move(to: address)
    }
    return nil
  }

  var disagrees: String? {
    let open = waits.flatMap { $0.met ? nil : $0 }
    let wished = open.flatMap { called && $0.person && $0.address != address ? $0.address : nil }
    if records.wished(over: address) != wished { return "wished" }
    if records.reach != reach { return "reach" }
    if records.committed.address != address { return "address" }
    if open != nil && !records.loading { return "loading" }
    return nil
  }

  private func origin(_ address: String) -> [String] {
    Array(address.components(separatedBy: "/").prefix(3))
  }
}

final class BrowserRecordsTests: XCTestCase {
  private let places = ["http://a.dev", "http://a.dev:81", "https://b.dev", "http://localhost:3000"]

  private func fault(_ seed: UInt64) -> String? {
    var chance = Chance(state: seed)
    var web = Web()
    var told = Told()
    var log: [String] = []
    func pick() -> String { "\(places.randomElement(using: &chance)!)/\(Int.random(in: 0...2, using: &chance))" }
    if Bool.random(using: &chance) { told.limit() }
    func check(_ heard: String?) -> String? {
      (heard ?? told.disagrees).map { "\($0), seed \(seed): \(log.joined(separator: " "))" }
    }
    func deliver() -> String? {
      guard !web.events.isEmpty else { return nil }
      let event = web.events.removeFirst()
      log.append("hears \(event.name)")
      return check(told.hear(event))
    }
    for _ in 0..<40 {
      let step = Int.random(in: 0..<16, using: &chance)
      log.append("\(step)")
      var fault: String?
      switch step {
      case 0, 1:
        let address = step == 0 ? pick() : "\(told.address.prefix { $0 != "#" })#\(Int.random(in: 0...2, using: &chance))"
        let person = Int.random(in: 0...3, using: &chance) > 0
        let brings = person ? told.records.reachBrought(by: URL(string: address)!) : nil
        let load = Load(address, person: person, brings: brings)
        log.append("\(person ? "person" : "Liquid") \(address)")
        web.asked = load
        told.call(load)
        fault = check(nil)
      case 2: web.begin(Load(pick(), pressed: Bool.random(using: &chance)))
      case 3: web.move(to: "\(web.page.address.prefix { $0 != "#" })#\(Int.random(in: 0...2, using: &chance))")
      case 4, 5: web.take()
      case 6, 7: web.commit()
      case 8: web.finish()
      case 9: web.fail()
      case 10 where Bool.random(using: &chance):
        web.stop()
        told.stop()
        fault = check(nil)
      case 11 where web.idle:
        told.rest()
        fault = check(nil)
      default: fault = deliver()
      }
      if let fault { return fault }
    }
    web.take()
    web.commit()
    web.finish()
    while !web.events.isEmpty { if let fault = deliver() { return fault } }
    return told.records.loading ? check("still loading") : nil
  }

  func testEveryOrderOfNavigationsKeepsEachRecordItsOwn() {
    let faults = (0..<20_000).lazy.compactMap { self.fault($0) }
    if let first = faults.first { XCTFail(first) }
  }
}
