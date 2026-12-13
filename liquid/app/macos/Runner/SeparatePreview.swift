import Cocoa
import WebKit

let separateInitialSize = NSSize(width: 480, height: 320)
let separateMinimumSize = NSSize(width: 240, height: 160)

func separateFittedSize(_ current: NSSize, aspect: CGFloat) -> NSSize {
  let area = max(1, current.width) * max(1, current.height)
  var width = (area * aspect).squareRoot()
  var height = width / aspect
  let scale = max(1, separateMinimumSize.width / width, separateMinimumSize.height / height)
  width *= scale
  height *= scale
  return NSSize(width: width.rounded(), height: height.rounded())
}

final class SeparatePreview: NSObject, NSWindowDelegate {
  let panel: NSPanel
  private let webView: WKWebView
  private let reference: NSSize
  private let resizing: NSView.AutoresizingMask
  private let onClosed: () -> Void
  private var leaving = false

  init(webView: WKWebView, title: String?, onClosed: @escaping () -> Void) {
    let shown = webView.frame.size
    reference = shown.width >= 1 && shown.height >= 1 ? shown : NSSize(width: 1280, height: 800)
    let aspect = reference.width / reference.height
    self.webView = webView
    self.onClosed = onClosed
    resizing = webView.autoresizingMask
    panel = NSPanel(
      contentRect: NSRect(
        origin: .zero, size: separateFittedSize(separateInitialSize, aspect: aspect)),
      styleMask: [.titled, .closable, .resizable, .utilityWindow],
      backing: .buffered, defer: false)
    super.init()
    let named = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    panel.title = named.isEmpty ? "Browser preview" : "Preview · \(named)"
    panel.isFloatingPanel = true
    panel.level = .floating
    panel.hidesOnDeactivate = false
    panel.isReleasedWhenClosed = false
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    panel.backgroundColor = NSColor(white: 0x11 / 255.0, alpha: 1)
    panel.contentAspectRatio = reference
    panel.contentMinSize = separateFittedSize(.zero, aspect: aspect)
    panel.delegate = self
    let content = panel.contentView!
    webView.removeFromSuperview()
    webView.frame = content.bounds
    webView.autoresizingMask = [.width, .height]
    content.addSubview(webView)
    fitZoom()
    panel.center()
    panel.orderFrontRegardless()
  }

  func close() {
    leaving = true
    panel.close()
  }

  func windowDidResize(_ notification: Notification) { fitZoom() }

  func windowWillClose(_ notification: Notification) {
    panel.delegate = nil
    if webView.superview === panel.contentView { webView.removeFromSuperview() }
    webView.autoresizingMask = resizing
    webView.pageZoom = 1
    if !leaving { onClosed() }
  }

  private func fitZoom() {
    webView.pageZoom = (panel.contentView?.bounds.width ?? reference.width) / reference.width
  }
}
