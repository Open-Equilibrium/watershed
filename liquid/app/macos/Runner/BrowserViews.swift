import Cocoa
import WebKit

struct BrowserFault: Error, Equatable {
  let code: String
  let message: String
}

private let noProfile = BrowserFault(
  code: "profile", message: "The Browser has no such profile here.")

typealias BrowserAnswer = (Result<Any?, BrowserFault>) -> Void

final class BrowserViews {
  private var views: [Int64: BrowserView] = [:]
  private var windows: [Int64: BrowserPopupWindow] = [:]
  private var popups: Int64 = 0
  private var sheets: [Int64: DialogSheet] = [:]
  private var dialogWindows: [Int64: NSWindow] = [:]
  private var placing: Set<Int64> = []
  private var left: Set<Int64> = []
  private lazy var profiles = BrowserProfiles { [weak self] in
    self?.send("allowed", ["profile": $0, "host": $1], nil)
  }
  private let send: (String, [String: Any], ((Any?) -> Void)?) -> Void
  private lazy var separates = SeparatePreviews { [weak self] id in
    self?.moveDialog(of: id)
    self?.send("separateClosed", ["id": id], nil)
  }

  init(send: @escaping (String, [String: Any], ((Any?) -> Void)?) -> Void) { self.send = send }

  var all: [WKWebView] { Array(views.values) }

  func view(_ id: Int64) -> BrowserView? { views[id] }

  func call(_ method: String, _ args: [String: Any], answer: @escaping BrowserAnswer) {
    let profile = args["profile"] as? String
    switch method {
    case "hasProfiles": return answer(.success(BrowserProfiles.supported))
    case "sites":
      let sites = profiles.sites(profile ?? "")
      sites.name = args["name"] as? String
      sites.tell(args["hosts"] as? [String] ?? [])
      return answer(.success(nil))
    case "clearProfile": return clear(profiles.store(profile), "all", answer)
    case "deleteProfile":
      return profiles.delete(profile) { failure in
        answer(failure.map { .failure(BrowserFault(code: "profile", message: $0)) } ?? .success(nil))
      }
    default: break
    }
    guard let id = args["id"] as? Int64 else {
      return answer(.failure(BrowserFault(code: "no-view", message: "The call names no page.")))
    }
    if method == "open" {
      guard let profile, let store = profiles.store(profile) else { return answer(.failure(noProfile)) }
      if views[id] == nil {
        add(BrowserView.configuration(store: store), as: id, sites: profiles.sites(profile))
      }
      return answer(.success(nil))
    }
    guard let view = views[id] else {
      return answer(.failure(BrowserFault(code: "no-view", message: "The page has no view.")))
    }
    switch method {
    case "close": close(id)
    case "load":
      guard let url = (args["url"] as? String).flatMap(URL.init(string:)), mayShow(url) else {
        return answer(
          .failure(BrowserFault(code: "address", message: "The address is not a web page.")))
      }
      view.show(
        url, by: args["person"] as? Bool == true ? .person : .page,
        guessed: args["guessed"] as? Bool == true)
    case "limit": view.limit(LoopbackReach(args["reach"]) ?? .none)
    case "reload": view.renew { view.reload() }
    case "reloadFromOrigin": view.renew { view.reloadFromOrigin() }
    case "stop": view.stop()
    case "back": view.go(to: view.backForwardList.backItem)
    case "forward": view.go(to: view.backForwardList.forwardItem)
    case "zoom": view.zoom = CGFloat(args["factor"] as? Double ?? 1)
    case "layout": view.layoutWidth = (args["width"] as? Double).map { CGFloat($0) }
    case "focus": focusPage(view)
    case "appearance":
      view.appearance =
        switch args["scheme"] as? String {
        case "light": NSAppearance(named: .aqua)
        case "dark": NSAppearance(named: .darkAqua)
        default: nil
        }
    case "mute":
      guard view.mute(args["on"] as? Bool == true) else {
        return answer(
          .failure(BrowserFault(code: "mute", message: "This macOS cannot mute a page.")))
      }
    case "download":
      if let url = (args["url"] as? String).flatMap(URL.init(string:)), isWeb(url) {
        view.guardian.start(url)
      }
    case "run":
      return view.run(args["script"] as? String ?? "") { result in
        answer(
          result.mapError { BrowserFault(code: "script", message: $0.localizedDescription) })
      }
    case "inspect": return answer(.success(view.inspect()))
    case "clear": return clear(view.configuration.websiteDataStore, args["what"], answer)
    case "separate":
      guard args["open"] as? Bool == true else {
        moveDialog(of: id, from: separates.shown[id]?.panel) { separates.close(id) }
        break
      }
      return separates.open(view, id: id, title: args["title"] as? String) { failure in
        if failure == nil { self.moveDialog(of: id) }
        answer(
          failure.map { .failure(BrowserFault(code: "separate", message: $0)) } ?? .success(nil))
      }
    case "snapshot":
      let crop = (args["rect"] as? [Double]).flatMap {
        $0.count == 4 ? CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) : nil
      }
      return view.picture(of: crop) { png, failure in
        answer(
          png.map { .success($0) }
            ?? .failure(BrowserFault(code: "snapshot", message: failure ?? "")))
      }
    default:
      return answer(.failure(BrowserFault(code: "unknown", message: "No such call: \(method)")))
    }
    answer(.success(nil))
  }

  private func clear(_ store: WKWebsiteDataStore?, _ what: Any?, _ answer: @escaping BrowserAnswer) {
    guard let store, let types = browserData(what as? String) else {
      return answer(.failure(noProfile))
    }
    store.removeData(ofTypes: types, modifiedSince: .distantPast) { answer(.success(nil)) }
  }

  @discardableResult
  private func add(
    _ configuration: WKWebViewConfiguration, as id: Int64, sites: BrowserSites, shown: String? = nil
  ) -> BrowserView {
    let view = BrowserView(configuration: configuration, shown: shown, sites: sites) { [weak self] in
      self?.tell($0, of: id)
    }
    view.opens = { [weak self] in self?.popup($0, with: $1, from: id) }
    let dialogs = view.guardian.dialogs
    dialogs.show = { [weak self] in self?.show($0, of: id, give: $1) }
    dialogs.hide = { [weak self] in self?.hideDialog(of: id) }
    views[id] = view
    return view
  }

  private func show(_ dialog: BrowserDialog, of id: Int64, give: @escaping PageDialogs.Give) {
    guard let view = views[id], !placing.contains(id), !view.guardian.holds else {
      return give(DialogAnswer())
    }
    let window = ownWindow(of: id)
    dialogWindows[id] = window
    if let window {
      sheets[id] = DialogSheet(dialog, on: window) { [weak self] in
        self?.sheets[id] = nil
        self?.dialogWindows[id] = nil
        give($0)
      }
    } else {
      if dialog.focused { giveKeyboardUp(view) }
      send("dialog", dialog.arguments(id: id)) { give(DialogAnswer($0)) }
    }
  }

  private func ownWindow(of id: Int64) -> NSWindow? {
    windows[id]?.window ?? separates.shown[id]?.panel
  }

  private func moveDialog(
    of id: Int64, from leaving: NSWindow? = nil, _ page: () -> Void = {}
  ) {
    let moves = leaving != nil || ownWindow(of: id) !== dialogWindows[id]
    guard moves, let dialogs = views[id]?.guardian.dialogs else { return page() }
    dialogs.move(page)
  }

  private func hideDialog(of id: Int64) {
    if let sheet = sheets.removeValue(forKey: id) { return sheet.end() }
    send("dialogEnded", ["id": id], nil)
  }

  private func popup(
    _ popup: BrowserPopup, with configuration: WKWebViewConfiguration, from asking: Int64
  ) -> BrowserView? {
    let opener = windows[asking]?.opener ?? asking
    guard let sites = views[asking]?.guardian.encryption.sites else { return nil }
    popups -= 1
    let id = popups
    let view = add(configuration, as: id, sites: sites, shown: blankPage)
    view.guardian.hold(popup.url)
    placing.insert(id)
    send("popup", popup.arguments(id: opener, view: id)) { [weak self] answer in
      guard let self else { return }
      self.placing.remove(id)
      let gone = self.left.remove(id) != nil
      guard self.views[id] === view else { return }
      let answer = answer as? [String: Any] ?? [:]
      if answer["remote"] as? Bool == true { view.limit(popup.reach) }
      switch answer["place"] as? String {
      case "tab" where gone: self.send("closed", ["id": id], nil)
      case "window" where gone: self.left(id, opener: opener)
      case "tab" where self.views[opener] != nil:
        if popup.url == nil { view.guardian.letGo() }
      case "window" where self.views[opener] != nil:
        self.windows[id] = BrowserPopupWindow(
          view, opener: opener, size: popup.window ?? popupSize,
          over: self.views[asking]?.window ?? NSApp.mainWindow
        ) { [weak self] in self?.left(id, opener: opener) }
        view.guardian.letGo()
      default: self.close(id)
      }
    }
    return view
  }

  private func left(_ id: Int64, opener: Int64) {
    windows[id] = nil
    close(id)
    send("windowClosed", ["id": opener], nil)
  }

  private func close(_ id: Int64) {
    separates.close(id)
    guard let view = views.removeValue(forKey: id) else { return }
    view.guardian.letGo(false)
    view.stop()
    dialogWindows[id] = nil
    windows.values.filter { $0.opener == id }.forEach { $0.window.close() }
  }

  private func tell(_ event: BrowserEvent, of id: Int64) {
    if let window = windows[id] {
      if case .request(let request, _) = event {
        send("request", request.arguments(id: window.opener), nil)
      }
      return window.heard(event)
    }
    switch event {
    case .status where views[id]?.guardian.holds == true: break
    case .status(let status): send("status", status.arguments.merging(["id": id]) { $1 }, nil)
    case .message(let channel, let text):
      send("message", ["id": id, "channel": channel, "text": text], nil)
    case .request(let request, _): send("request", request.arguments(id: id), nil)
    case .audible(let on): send("audible", ["id": id, "on": on], nil)
    case .closed where placing.contains(id): left.insert(id)
    case .closed: if id < 0 { send("closed", ["id": id], nil) }
    }
  }
}

func giveKeyboardUp(_ view: NSView) {
  var above = view.superview
  while let host = above, !host.acceptsFirstResponder { above = host.superview }
  if let above { view.window?.makeFirstResponder(above) }
}
