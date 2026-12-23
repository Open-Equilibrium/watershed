import Cocoa
import WebKit

let popupSize = NSSize(width: 500, height: 600)
private let popupLeast = NSSize(width: 240, height: 160)
private let plainScheme = "http://"
private let besideTitle: CGFloat = 110

struct BrowserPopup: Equatable {
  let url: URL?
  let asking: String?
  let window: NSSize?
  let reach: LoopbackReach

  func arguments(id: Int64, view: Int64) -> [String: Any] {
    var told: [String: Any] = ["id": id, "view": view, "window": window != nil]
    told["url"] = url?.absoluteString
    told["asking"] = asking
    told["relay"] = reach.port
    return told
  }
}

func popupWindowSize(_ features: WKWindowFeatures) -> NSSize? {
  guard features.width != nil || features.height != nil else { return nil }
  return NSSize(
    width: features.width.map { CGFloat($0.doubleValue) } ?? popupSize.width,
    height: features.height.map { CGFloat($0.doubleValue) } ?? popupSize.height)
}

func fittedPopupSize(_ asked: NSSize, on screen: NSSize) -> NSSize {
  NSSize(
    width: min(max(asked.width, popupLeast.width), max(screen.width, popupLeast.width)),
    height: min(max(asked.height, popupLeast.height), max(screen.height, popupLeast.height)))
}

func titleWidth(_ title: String) -> CGFloat {
  (title as NSString).size(withAttributes: [.font: NSFont.titleBarFont(ofSize: 0)]).width
}

func popupTitle(_ address: String?, width: CGFloat = .infinity) -> String {
  guard let address, let url = URL(string: address), isWeb(url),
    let place = hostName(scheme: url.scheme, host: url.host, port: url.port ?? 0)
  else { return blankPage }
  return shortHost(place) { titleWidth($0) <= width }
}

func shortHost(_ name: String, fits: (String) -> Bool) -> String {
  let scheme = name.hasPrefix(plainScheme) ? plainScheme : ""
  let host = String(name.dropFirst(scheme.count))
  if fits(name) { return name }
  var end = host.dropFirst()
  while !end.isEmpty && !fits("\(scheme)…\(end)") { end.removeFirst() }
  return "\(scheme)…\(end)"
}

func hostName(scheme: String?, host: String?, port: Int) -> String? {
  guard let host, !host.isEmpty else { return nil }
  return (scheme?.lowercased() == "https" ? "" : plainScheme) + host + (port == 0 ? "" : ":\(port)")
}

private final class PopupPanel: NSWindow {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    if event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
      event.charactersIgnoringModifiers == "w"
    {
      performClose(nil)
      return true
    }
    return super.performKeyEquivalent(with: event)
  }
}

final class BrowserPopupWindow: NSObject, NSWindowDelegate {
  let window: NSWindow
  let opener: Int64
  private let view: BrowserView
  private let onClosed: () -> Void
  private var address: String?

  init(
    _ view: BrowserView, opener: Int64, size: NSSize, over parent: NSWindow?,
    onClosed: @escaping () -> Void
  ) {
    self.view = view
    self.opener = opener
    self.onClosed = onClosed
    let room = (parent?.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(origin: .zero, size: size)
    let style: NSWindow.StyleMask = [.titled, .closable, .miniaturizable, .resizable]
    let most = NSWindow.contentRect(forFrameRect: room, styleMask: style).size
    window = PopupPanel(
      contentRect: NSRect(origin: .zero, size: fittedPopupSize(size, on: most)), styleMask: style,
      backing: .buffered, defer: false)
    super.init()
    window.isReleasedWhenClosed = false
    window.tabbingMode = .disallowed
    window.contentMinSize = popupLeast
    window.delegate = self
    view.frame = window.contentView!.bounds
    view.autoresizingMask = [.width, .height]
    window.contentView!.addSubview(view)
    if let parent {
      let around = parent.frame
      let frame = window.frame
      window.setFrameOrigin(
        NSPoint(
          x: min(max(around.midX - frame.width / 2, room.minX), room.maxX - frame.width),
          y: min(max(around.midY - frame.height / 2, room.minY), room.maxY - frame.height)))
    } else {
      window.center()
    }
    tell(view.address, title: nil)
    window.makeKeyAndOrderFront(nil)
    window.makeFirstResponder(view)
  }

  func heard(_ event: BrowserEvent) {
    switch event {
    case .status(let status):
      let failure = status.failure.flatMap { $0.code == NSURLErrorCancelled ? nil : $0.reason }
      tell(status.url, title: failure ?? status.title)
    case .request(_, main: true) where view.address == blankPage: window.close()
    case .closed: window.close()
    case .request, .message, .audible: break
    }
  }

  func windowDidResize(_ notification: Notification) { name() }

  func windowWillClose(_ notification: Notification) {
    window.delegate = nil
    view.stop()
    view.removeFromSuperview()
    onClosed()
  }

  private func tell(_ address: String?, title: String?) {
    self.address = address
    window.subtitle = title ?? ""
    name()
  }

  private func name() {
    window.title = popupTitle(address, width: window.frame.width - besideTitle)
  }
}
