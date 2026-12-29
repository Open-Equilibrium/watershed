import Cocoa
import IOKit.hid
import IOKit.hidsystem
import ServiceManagement

func removeLiquidKey() {
  guard #available(macOS 13, *), let liquid = Bundle.main.bundleIdentifier else { return }
  let identifier = liquid + ".key"
  let helpers = { NSRunningApplication.runningApplications(withBundleIdentifier: identifier) }
  DispatchQueue.global(qos: .utility).async {
    let item = SMAppService.loginItem(identifier: identifier)
    removeLiquidKey(
      registered: [.enabled, .requiresApproval].contains(item.status),
      running: { !helpers().isEmpty },
      unregister: item.unregister,
      stop: { for helper in helpers() { kill(helper.processIdentifier, SIGTERM) } },
      giveBack: { giveCapsLockBack(on: attachedKeyboards(), read: mappings, write: setMappings) },
      wait: { usleep(100_000) })
  }
}

func removeLiquidKey(
  registered: Bool, running: () -> Bool, unregister: () throws -> Void, stop: () -> Void,
  giveBack: () -> Void, wait: () -> Void
) {
  guard registered || running() else { return }
  giveBack()
  do { try unregister() } catch { NSLog("Liquid key: login item kept: \(error)") }
  stop()
  for _ in 0..<50 where running() { wait() }
  giveBack()
}

func giveCapsLockBack<Keyboard>(
  on keyboards: [Keyboard], read: (Keyboard) -> [[String: Any]],
  write: (Keyboard, [[String: Any]]) -> Void
) {
  for keyboard in keyboards {
    let current = read(keyboard)
    let kept = current.filter {
      $0[kIOHIDKeyboardModifierMappingSrcKey] as? UInt64 != 0x7_0000_0039
        || $0[kIOHIDKeyboardModifierMappingDstKey] as? UInt64 != 0x7_0000_006D
    }
    if kept.count < current.count { write(keyboard, kept) }
  }
}

private let userMapping = kIOHIDUserKeyUsageMapKey as CFString

private func attachedKeyboards() -> [IOHIDServiceClient] {
  let client = IOHIDEventSystemClientCreateSimpleClient(kCFAllocatorDefault)
  let services = IOHIDEventSystemClientCopyServices(client) as? [IOHIDServiceClient] ?? []
  return services.filter {
    IOHIDServiceClientConformsTo(
      $0, UInt32(kHIDPage_GenericDesktop), UInt32(kHIDUsage_GD_Keyboard)) != 0
  }
}

private func mappings(_ keyboard: IOHIDServiceClient) -> [[String: Any]] {
  IOHIDServiceClientCopyProperty(keyboard, userMapping) as? [[String: Any]] ?? []
}

private func setMappings(_ keyboard: IOHIDServiceClient, _ mappings: [[String: Any]]) {
  IOHIDServiceClientSetProperty(keyboard, userMapping, mappings as CFArray)
}
