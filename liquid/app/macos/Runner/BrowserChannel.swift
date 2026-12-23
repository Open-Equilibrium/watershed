import Cocoa
import FlutterMacOS

final class BrowserChannel: NSObject, FlutterPlatformViewFactory {
  private let views: BrowserViews

  static func register(with registrar: FlutterPluginRegistrar) -> BrowserViews {
    let channel = FlutterMethodChannel(
      name: "liquid/browser", binaryMessenger: registrar.messenger)
    let views = BrowserViews { channel.invokeMethod($0, arguments: $1, result: $2) }
    channel.setMethodCallHandler { call, result in
      views.call(call.method, call.arguments as? [String: Any] ?? [:]) { answer in
        switch answer {
        case .success(let png as Data): result(FlutterStandardTypedData(bytes: png))
        case .success(let value): result(value)
        case .failure(let fault):
          result(FlutterError(code: fault.code, message: fault.message, details: nil))
        }
      }
    }
    registrar.register(BrowserChannel(views), withId: "liquid/browser")
    return views
  }

  private init(_ views: BrowserViews) { self.views = views }

  func create(withViewIdentifier viewId: Int64, arguments args: Any?) -> NSView {
    (args as? NSNumber).flatMap { views.view($0.int64Value) } ?? NSView()
  }

  func createArgsCodec() -> (FlutterMessageCodec & NSObjectProtocol)? {
    FlutterStandardMessageCodec.sharedInstance()
  }
}
