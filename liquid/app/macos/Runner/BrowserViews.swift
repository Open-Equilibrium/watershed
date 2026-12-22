import Cocoa
import WebKit

struct BrowserFault: Error, Equatable {
  let code: String
  let message: String
}

typealias BrowserAnswer = (Result<Any?, BrowserFault>) -> Void

final class BrowserViews {
  private var views: [Int64: BrowserView] = [:]
  private let send: (String, [String: Any]) -> Void
  private lazy var separates = SeparatePreviews { [weak self] id in
    self?.send("separateClosed", ["id": id])
  }

  init(send: @escaping (String, [String: Any]) -> Void) { self.send = send }

  func view(_ id: Int64) -> BrowserView? { views[id] }

  func call(_ method: String, _ args: [String: Any], answer: @escaping BrowserAnswer) {
    guard let id = args["id"] as? Int64 else {
      return answer(.failure(BrowserFault(code: "no-view", message: "The call names no page.")))
    }
    if method == "open" {
      open(id)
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
      view.load(URLRequest(url: url))
    case "reload": view.reload()
    case "reloadFromOrigin": view.reloadFromOrigin()
    case "stop": view.stop()
    case "back": view.goBack()
    case "forward": view.goForward()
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
    case "clear":
      let types: Set<String> =
        args["what"] as? String == "cookies"
        ? [WKWebsiteDataTypeCookies]
        : [
          WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeDiskCache,
          WKWebsiteDataTypeOfflineWebApplicationCache, WKWebsiteDataTypeFetchCache,
        ]
      return view.configuration.websiteDataStore.removeData(
        ofTypes: types, modifiedSince: .distantPast
      ) { answer(.success(nil)) }
    case "separate":
      guard args["open"] as? Bool == true else {
        separates.close(id)
        break
      }
      return separates.open(view, id: id, title: args["title"] as? String) { failure in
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

  private func open(_ id: Int64) {
    guard views[id] == nil else { return }
    views[id] = BrowserView(configuration: BrowserView.configuration(store: .default())) {
      [weak self] in self?.tell($0, of: id)
    }
  }

  private func close(_ id: Int64) {
    separates.close(id)
    views.removeValue(forKey: id)?.stop()
  }

  private func tell(_ event: BrowserEvent, of id: Int64) {
    switch event {
    case .status(let status): send("status", status.arguments.merging(["id": id]) { $1 })
    case .message(let channel, let text):
      send("message", ["id": id, "channel": channel, "text": text])
    case .request(let request): send("request", request.arguments(id: id))
    }
  }
}
