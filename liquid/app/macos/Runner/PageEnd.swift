import Darwin
import FlutterMacOS
import WebKit
import webview_flutter_wkwebview

private let pageProcess = "_webProcessIdentifier"
private let contentProcess = "/com.apple.WebKit.WebContent"

func pageProcessIdentifier(of webView: WKWebView) -> pid_t? {
  guard webView.responds(to: NSSelectorFromString(pageProcess)),
    let process = webView.value(forKey: pageProcess) as? pid_t, process > 0
  else { return nil }
  var path = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
  guard proc_pidpath(process, &path, UInt32(path.count)) > 0,
    String(cString: path).hasSuffix(contentProcess)
  else { return nil }
  return process
}

func endPage(
  _ webView: WKWebView, tries: Int = 25,
  processOf: @escaping (WKWebView) -> pid_t? = pageProcessIdentifier,
  sparing open: @escaping () -> [WKWebView]
) {
  webView.stopLoading()
  let process = processOf(webView)
  if process == nil, tries > 0, webView.responds(to: NSSelectorFromString(pageProcess)) {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) {
      endPage(webView, tries: tries - 1, processOf: processOf, sparing: open)
    }
    return
  }
  let shared = open().contains { $0 !== webView && processOf($0) == process }
  if let process, !shared, kill(process, SIGKILL) == 0 { return }
  webView.loadHTMLString("", baseURL: nil)
}

final class PagePresses {
  private weak var page: WKWebView?
  private var at = -TimeInterval.infinity

  func watch() {
    _ = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .keyDown]) { event in
      self.saw(event)
      return event
    }
  }

  private func saw(_ event: NSEvent) {
    let window = event.window
    var view =
      event.type == .keyDown
      ? window?.firstResponder as? NSView
      : window?.contentView?.hitTest(event.locationInWindow)
    while let inner = view, !(inner is WKWebView) { view = inner.superview }
    page = view as? WKWebView
    at = event.timestamp
  }

  func took(_ asked: WKWebView) -> Bool {
    guard asked === page, ProcessInfo.processInfo.systemUptime - at < 5 else { return false }
    page = nil
    return true
  }
}

func pagesCall(of registry: FlutterPluginRegistry) -> FlutterMethodCallHandler {
  let presses = PagePresses()
  presses.watch()
  return { [weak registry] call, result in
    guard let registry, let args = call.arguments as? [String: Any], let id = args["id"] as? Int64
    else { return result(FlutterMethodNotImplemented) }
    let page = { (id: Int64) in
      FWFWebViewFlutterWKWebViewExternalAPI.webView(
        forIdentifier: id, withPluginRegistry: registry)
    }
    if call.method == "encrypt" {
      guard let shown = page(id) else {
        return result(FlutterError(code: "no-view", message: "The page has no view.", details: nil))
      }
      return keepEncrypted(shown) { failure in
        result(failure.map { FlutterError(code: "rules", message: $0, details: nil) })
      }
    }
    if call.method == "pressed" { return result(page(id).map(presses.took) ?? false) }
    guard call.method == "end", let open = args["open"] as? [Int64] else {
      return result(FlutterMethodNotImplemented)
    }
    if let closed = page(id) { endPage(closed) { open.compactMap(page) } }
    result(nil)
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
