import Cocoa
import WebKit

typealias Capture = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
typealias SetFlag = @convention(c) (AnyObject, Selector, Bool) -> Void
typealias SetSize = @convention(c) (AnyObject, Selector, CGFloat) -> Void
let capture = unsafeBitCast(
  dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage"),
  to: Optional<Capture>.self)

final class Free: NSWindow {
  override var isKeyWindow: Bool { true }
  override var isMainWindow: Bool { true }
  override func constrainFrameRect(_ rect: NSRect, to _: NSScreen?) -> NSRect { rect }
}

final class Recorder: NSObject, WKNavigationDelegate {
  let zoomed = CommandLine.arguments.contains("zoom")
  let window = Free(
    contentRect: NSRect(x: -4000, y: 0, width: 760, height: 800), styleMask: [.borderless],
    backing: .buffered, defer: false)
  let view: WKWebView
  var loaded: (() -> Void)?

  override init() {
    let settings = WKWebViewConfiguration()
    settings.websiteDataStore = .nonPersistent()
    view = WKWebView(frame: .zero, configuration: settings)
    super.init()
    view.navigationDelegate = self
    let awake = Selector(("_setWindowOcclusionDetectionEnabled:"))
    unsafeBitCast(view.method(for: awake), to: SetFlag.self)(view, awake, false)
    let scale = Selector(("_setOverrideDeviceScaleFactor:"))
    unsafeBitCast(view.method(for: scale), to: SetSize.self)(view, scale, 2)
    let holder = NSView()
    holder.wantsLayer = true
    window.contentView = holder
    holder.addSubview(view)
    window.ignoresMouseEvents = true
    window.orderBack(nil)
  }

  func say(_ value: Any) {
    let data = try! JSONSerialization.data(withJSONObject: ["value": value], options: .fragmentsAllowed)
    FileHandle.standardOutput.write(data + Data([10]))
  }

  func webView(_: WKWebView, didFinish _: WKNavigation!) {
    loaded?()
    loaded = nil
  }

  func size(_ width: Double, _ height: Double) {
    let by = zoomed ? 2.0 : 1.0
    window.setFrame(NSRect(x: -4000, y: 0, width: width * by, height: height * by), display: true)
    window.contentView!.setBoundsSize(NSSize(width: width, height: height))
    view.frame = NSRect(x: 0, y: 0, width: width, height: height)
  }

  func write(_ image: CGImage, _ path: String, _ crop: CGRect?) {
    let part = crop.flatMap { image.cropping(to: $0) } ?? image
    let place = CGContext(
      data: nil, width: part.width, height: part.height, bitsPerComponent: 8, bytesPerRow: 0,
      space: CGColorSpace(name: CGColorSpace.sRGB)!,
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    place.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
    let data = NSBitmapImageRep(cgImage: place.makeImage()!).representation(using: .png, properties: [:])!
    try! data.write(to: URL(fileURLWithPath: path))
    say(["\(part.width)", "\(part.height)", "\(image.colorSpace?.name ?? "" as CFString)"])
  }

  func act(_ asked: [String: Any]) {
    switch asked["do"] as! String {
    case "size":
      size(asked["width"] as! Double, asked["height"] as! Double)
      say(0)
    case "theme":
      window.appearance = NSAppearance(named: asked["dark"] as! Bool ? .darkAqua : .aqua)
      say(0)
    case "goto":
      loaded = { self.say(0) }
      view.load(URLRequest(url: URL(string: asked["url"] as! String)!))
    case "run":
      view.callAsyncJavaScript(asked["code"] as! String, arguments: [:], in: nil, in: .page) {
        switch $0 {
        case .success(let value): self.say(value)
        case .failure(let error):
          self.say(["fault": "\((error as NSError).userInfo["WKJavaScriptExceptionMessage"] ?? error)"])
        }
      }
    case "shot":
      let box = (asked["box"] as! [Double])
      let path = asked["path"] as! String
      if zoomed {
        let number = UInt32(window.windowNumber)
        let finish = Selector(("_doAfterNextPresentationUpdate:"))
        let taken: @convention(block) () -> Void = {
          DispatchQueue.global().asyncAfter(deadline: .now() + 0.12) {
            let image = capture!(.null, 8, number, 1 | 16)!.takeRetainedValue()
            DispatchQueue.main.async {
              self.write(image, path, CGRect(x: box[0] * 2, y: box[1] * 2, width: box[2] * 2, height: box[3] * 2))
            }
          }
        }
        view.perform(finish, with: taken)
      } else {
        let settings = WKSnapshotConfiguration()
        settings.rect = CGRect(x: box[0], y: box[1], width: box[2], height: box[3])
        view.takeSnapshot(with: settings) { image, error in
          guard let image = image?.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            return self.say(["fault": "\(error!)"])
          }
          self.write(image, path, nil)
        }
      }
    default: exit(2)
    }
  }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let recorder = Recorder()
Thread.detachNewThread {
  while let line = readLine() {
    let asked = try! JSONSerialization.jsonObject(with: Data(line.utf8)) as! [String: Any]
    DispatchQueue.main.async { recorder.act(asked) }
  }
  exit(0)
}
app.run()
