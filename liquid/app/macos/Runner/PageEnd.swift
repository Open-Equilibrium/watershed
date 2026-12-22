import Darwin
import WebKit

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
