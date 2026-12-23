import Cocoa
import FlutterMacOS

@main
class AppDelegate: FlutterAppDelegate {
  override func applicationWillFinishLaunching(_ notification: Notification) {
    if drawsOneApp { NSApp.setActivationPolicy(.prohibited) }
    super.applicationWillFinishLaunching(notification)
  }

  override func application(_ application: NSApplication, open urls: [URL]) {
    incomingLinks.receive(urls)
    guard let window = mainFlutterWindow else { return }
    if window.isMiniaturized { window.deminiaturize(nil) }
    window.makeKeyAndOrderFront(nil)
  }

  override func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    return true
  }

  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return !drawsOneApp
  }
}

let incomingLinks = IncomingLinks()

final class IncomingLinks {
  static let limit = 1024

  private(set) var waiting: String?
  private var deliver: ((String) -> Void)?

  func attach(_ messenger: FlutterBinaryMessenger) {
    deliver = nil
    let channel = FlutterMethodChannel(name: "liquid/links", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self, call.method == "listen" else { return result(FlutterMethodNotImplemented) }
      result(self.listen { channel.invokeMethod("open", arguments: $0) })
    }
  }

  func listen(_ deliver: @escaping (String) -> Void) -> String? {
    self.deliver = deliver
    defer { waiting = nil }
    return waiting
  }

  func receive(_ urls: [URL]) {
    guard let url = urls.last(where: { $0.scheme?.lowercased() == "liquid" }) else { return }
    let link = url.absoluteString.utf8.count > Self.limit ? "" : url.absoluteString
    if let deliver { deliver(link) } else { waiting = link }
  }
}
