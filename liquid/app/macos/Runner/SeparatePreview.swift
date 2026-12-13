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

final class SeparatePreviews {
  private(set) var shown: [Int64: SeparatePreview] = [:]
  private var waiting: [Int64: Int] = [:]
  private var opens = 0
  private let onClosed: (Int64) -> Void

  init(onClosed: @escaping (Int64) -> Void) { self.onClosed = onClosed }

  func open(
    _ webView: WKWebView, id: Int64, title: String?, done: @escaping (String?) -> Void
  ) {
    opens += 1
    waiting[id] = opens
    attempt(webView, id: id, title: title, open: opens, tries: 100, done: done)
  }

  func close(_ id: Int64) {
    waiting[id] = nil
    shown.removeValue(forKey: id)?.close()
  }

  private func attempt(
    _ webView: WKWebView, id: Int64, title: String?, open: Int, tries: Int,
    done: @escaping (String?) -> Void
  ) {
    guard waiting[id] == open else { return done(nil) }
    if shown[id] == nil && webView.superview != nil {
      guard tries > 0 else {
        waiting[id] = nil
        return done("The Browser still shows the page.")
      }
      return DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { [weak self] in
        self?.attempt(webView, id: id, title: title, open: open, tries: tries - 1, done: done)
      }
    }
    waiting[id] = nil
    if shown[id] == nil {
      shown[id] = SeparatePreview(webView: webView, title: title) { [weak self] in
        self?.shown[id] = nil
        self?.onClosed(id)
      }
    }
    done(nil)
  }
}
