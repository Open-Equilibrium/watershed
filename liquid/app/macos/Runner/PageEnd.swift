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

func endPage(_ webView: WKWebView, tries: Int = 25) {
  webView.stopLoading()
  if let process = pageProcessIdentifier(of: webView) {
    kill(process, SIGKILL)
  } else if !webView.responds(to: NSSelectorFromString(pageProcess)) {
    webView.loadHTMLString("", baseURL: nil)
  } else if tries > 0 {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { endPage(webView, tries: tries - 1) }
  }
}
