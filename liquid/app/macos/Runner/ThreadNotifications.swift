import Cocoa
import FlutterMacOS
import UserNotifications

final class ThreadNotifications: NSObject, UNUserNotificationCenterDelegate {
  private let channel: FlutterMethodChannel
  private let center = UNUserNotificationCenter.current()
  private weak var window: NSWindow?

  init(messenger: FlutterBinaryMessenger, window: NSWindow) {
    channel = FlutterMethodChannel(name: "liquid/notifications", binaryMessenger: messenger)
    self.window = window
    super.init()
    center.delegate = self
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self else { return result(nil) }
      self.handle(call, result)
    }
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "ask":
      center.requestAuthorization(options: [.alert, .badge]) { allowed, error in
        DispatchQueue.main.async {
          if let error, !allowed, (error as? UNError)?.code != .notificationsNotAllowed {
            return result(
              FlutterError(code: "ask", message: error.localizedDescription, details: nil))
          }
          result(allowed)
        }
      }
    case "show":
      guard let thread = call.arguments as? [String: String],
        let content = threadNotificationContent(thread)
      else { return result(nil) }
      center.add(
        UNNotificationRequest(
          identifier: threadNotificationIdentifier(thread), content: content, trigger: nil)
      ) { error in
        DispatchQueue.main.async {
          result(
            error.map {
              FlutterError(code: "show", message: $0.localizedDescription, details: nil)
            })
        }
      }
    case "withdraw":
      let threads = call.arguments as? [[String: String]] ?? []
      let identifiers = threads.map(threadNotificationIdentifier)
      center.removePendingNotificationRequests(withIdentifiers: identifiers)
      center.removeDeliveredNotifications(withIdentifiers: identifiers)
      result(nil)
    case "badge":
      let count = call.arguments as? Int ?? 0
      NSApp.dockTile.badgeLabel = count > 0 ? String(count) : nil
      result(nil)
    case "play":
      let sound = NSSound(named: call.arguments as? String == "input" ? "Ping" : "Glass")
      if sound?.isPlaying == false { sound?.play() }
      result(nil)
    default: result(FlutterMethodNotImplemented)
    }
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler:
      @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    completionHandler([.banner, .list])
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    let thread = response.notification.request.content.userInfo
    let opens = response.actionIdentifier == UNNotificationDefaultActionIdentifier
    DispatchQueue.main.async { [weak self] in
      if opens, let self {
        NSApp.activate(ignoringOtherApps: true)
        if self.window?.isMiniaturized == true { self.window?.deminiaturize(nil) }
        self.window?.makeKeyAndOrderFront(nil)
        self.channel.invokeMethod("open", arguments: thread)
      }
      completionHandler()
    }
  }
}

func threadNotificationIdentifier(_ thread: [String: String]) -> String {
  "\(thread["environment"] ?? "")\n\(thread["thread"] ?? "")"
}

func threadNotificationContent(_ thread: [String: String]) -> UNNotificationContent? {
  guard let title = thread["title"], let body = thread["body"],
    let environment = thread["environment"], let id = thread["thread"]
  else { return nil }
  let content = UNMutableNotificationContent()
  content.title = title
  content.body = body
  content.userInfo = ["environment": environment, "thread": id]
  return content
}
