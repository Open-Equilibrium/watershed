import Cocoa
import WebKit

private let longestText = 1_000
private let longestFilled = 10_000
private let mostLines = 20
private let longestTitle = 60
private let leaveText = "Leave this page? Changes you made may not be saved."
private let betweenOwn: TimeInterval = 0.5
private let silenceLabel = "Don’t let this page ask again"

enum DialogKind: String {
  case alert, confirm, prompt, leave, unencrypted
}

struct BrowserDialog: Equatable {
  let kind: DialogKind
  var host: String
  let text: String
  var filled = ""
  var again = false
  var silence = false
  var focused = false
  var reason: PlainReason?
  var url: String?

  var title: String {
    switch reason {
    case nil: host
    case .certificate: "\(host) has no valid certificate"
    default: "\(host) is not encrypted"
    }
  }

  func arguments(id: Int64) -> [String: Any] {
    var told: [String: Any] = [
      "id": id, "kind": kind.rawValue, "host": host, "text": text, "filled": filled,
      "again": again, "silence": silence, "focused": focused,
    ]
    if let reason {
      told["title"] = title
      told["action"] = reason.action
      told["url"] = url
    }
    return told
  }
}

struct DialogAnswer: Equatable {
  var accept = false
  var text = ""
  var silence = false
  var taken = false
  var ended = false
}

extension DialogAnswer {
  init(_ reply: Any?) {
    let reply = reply as? [String: Any] ?? [:]
    self.init(
      accept: reply["accept"] as? Bool ?? false, text: reply["text"] as? String ?? "",
      silence: reply["silence"] as? Bool ?? false, taken: reply["taken"] as? Bool ?? false)
  }
}

private func isHidden(_ scalar: Unicode.Scalar, after last: Unicode.Scalar?) -> Bool {
  let code = scalar.value
  let joins = code == 0xFE0F || code == 0x200D
  if joins, let last, !last.isASCII, last.properties.isEmoji || last.value == 0xFE0F {
    return false
  }
  if (0xFE00...0xFE0F).contains(code) || (0xE0100...0xE01EF).contains(code) { return true }
  switch scalar.properties.generalCategory {
  case .control, .format, .lineSeparator, .paragraphSeparator: return true
  default: return false
  }
}

func shownText(_ text: String) -> String {
  var shown = String.UnicodeScalarView()
  var lines = 1
  var last: Unicode.Scalar?
  for scalar in text.unicodeScalars {
    var piece = String(scalar)
    if scalar == "\n" {
      lines += 1
    } else if scalar == "\r" || scalar == "\t" {
      piece = " "
    } else if isHidden(scalar, after: last) {
      piece = "<U+\(String(format: "%04X", scalar.value))>"
    }
    if lines > mostLines || shown.count + piece.unicodeScalars.count > longestText {
      return String(shown) + "…"
    }
    shown.append(contentsOf: piece.unicodeScalars)
    last = scalar
  }
  return String(shown)
}

final class PageDialogs {
  typealias Give = (DialogAnswer) -> Void

  var show: ((BrowserDialog, @escaping Give) -> Void)?
  var hide: (() -> Void)?
  private var open: (dialog: BrowserDialog, answer: Give)?
  private var later: [(dialog: BrowserDialog, answer: Give)] = []
  private var closed: TimeInterval = 0
  private var turn = 0
  private var moving = false
  private var taken = false
  private var asked = 0
  private var silent = false

  deinit { end() }

  var busy: Bool { open != nil || !later.isEmpty }

  func askOwn(_ dialog: BrowserDialog, answer: @escaping Give) {
    later.append((dialog, answer))
    next()
  }

  func endOwn() { end { $0.kind == .unencrypted } }

  func endPages() { end { $0.kind == .unencrypted && $0.reason != .file } }

  private func next() {
    guard open == nil, let first = later.first else { return }
    let rest = closed + betweenOwn - ProcessInfo.processInfo.systemUptime
    guard rest <= 0 else {
      return DispatchQueue.main.asyncAfter(deadline: .now() + rest) { [weak self] in self?.next() }
    }
    later.removeFirst()
    open = first
    present()
  }

  func ask(_ dialog: BrowserDialog, answer: @escaping Give) {
    guard open == nil, !silent else {
      return answer(DialogAnswer(accept: silent && dialog.kind == .leave))
    }
    asked += 1
    var dialog = dialog
    dialog.again = asked > 1
    open = (dialog, answer)
    present()
  }

  func move(_ page: () -> Void = {}) {
    guard open != nil else { return page() }
    moving = true
    hide?()
    page()
    moving = false
    if taken { present() }
  }

  func end() { end { _ in true } }

  private func end(_ which: (BrowserDialog) -> Bool) {
    var ended = later.filter { which($0.dialog) }
    later.removeAll { which($0.dialog) }
    if let open, which(open.dialog) {
      self.open = nil
      close(open.dialog)
      hide?()
      ended.insert(open, at: 0)
    }
    ended.forEach { $0.answer(DialogAnswer(ended: true)) }
    next()
  }

  private func close(_ dialog: BrowserDialog) {
    if dialog.kind == .unencrypted { closed = ProcessInfo.processInfo.systemUptime }
  }

  func forgive() {
    asked = 0
    silent = false
  }

  private func present() {
    guard let open else { return }
    taken = false
    turn += 1
    let now = turn
    guard let show else { return give(DialogAnswer(), turn: now) }
    show(open.dialog) { [weak self] in self?.give($0, turn: now) }
  }

  private func give(_ given: DialogAnswer, turn: Int) {
    guard turn == self.turn, let open else { return }
    if given.taken {
      if open.dialog.kind == .prompt { self.open?.dialog.filled = given.text }
      self.open?.dialog.silence = given.silence
      taken = true
      if !moving { present() }
      return
    }
    self.open = nil
    close(open.dialog)
    if given.silence { silent = true }
    open.answer(given)
    next()
  }
}

final class DialogSheet {
  private let alert = NSAlert()
  private let field: NSTextField?
  private weak var window: NSWindow?
  private var waiting: NSObjectProtocol?
  private let give: PageDialogs.Give
  private let accepts: NSApplication.ModalResponse

  init(_ dialog: BrowserDialog, on window: NSWindow, give: @escaping PageDialogs.Give) {
    self.window = window
    self.give = give
    field = dialog.kind == .prompt ? NSTextField(string: dialog.filled) : nil
    let host = shortHost(dialog.host) { $0.count <= longestTitle }
    var shown = dialog
    shown.host = host
    alert.messageText = shown.title
    alert.informativeText = dialog.text
    accepts = dialog.kind == .unencrypted ? .alertSecondButtonReturn : .alertFirstButtonReturn
    if let reason = dialog.reason {
      let cancel = alert.addButton(withTitle: "Cancel")
      alert.addButton(withTitle: reason.action).keyEquivalent = ""
      alert.window.defaultButtonCell = cancel.cell as? NSButtonCell
    } else {
      alert.addButton(withTitle: dialog.kind == .leave ? "Leave" : "OK")
    }
    if dialog.kind != .alert, dialog.reason == nil {
      let title = dialog.kind == .leave ? "Stay" : "Cancel"
      alert.addButton(withTitle: title).keyEquivalent = "\u{1b}"
    }
    alert.showsSuppressionButton = dialog.again
    alert.suppressionButton?.title = silenceLabel
    alert.suppressionButton?.state = dialog.silence ? .on : .off
    if let field {
      field.frame = NSRect(x: 0, y: 0, width: 230, height: 24)
      field.cell?.isScrollable = true
      alert.accessoryView = field
      alert.window.initialFirstResponder = field
    }
    if window.isKeyWindow {
      present()
    } else {
      waiting = NotificationCenter.default.addObserver(
        forName: NSWindow.didBecomeKeyNotification, object: window, queue: nil
      ) { [weak self] _ in self?.present() }
    }
  }

  deinit { forget() }

  func end() {
    if waiting != nil {
      forget()
      give(answer(.abort))
    } else if let window, alert.window.sheetParent === window {
      window.endSheet(alert.window, returnCode: .abort)
    } else {
      give(answer(.abort))
    }
  }

  private func answer(_ response: NSApplication.ModalResponse) -> DialogAnswer {
    DialogAnswer(
      accept: response == accepts, text: field?.stringValue ?? "",
      silence: alert.suppressionButton?.state == .on, taken: response == .abort)
  }

  private func forget() {
    waiting.map(NotificationCenter.default.removeObserver)
    waiting = nil
  }

  private func present() {
    forget()
    guard let window else { return }
    alert.beginSheetModal(for: window) { self.give(self.answer($0)) }
  }
}

extension BrowserGuard {
  private func ask(
    _ kind: DialogKind, _ text: String, filled: String = "", in webView: WKWebView,
    by frame: WKFrameInfo, answer: @escaping PageDialogs.Give
  ) {
    let origin = frame.securityOrigin
    let host =
      hostName(scheme: origin.protocol, host: origin.host, port: origin.port)
      ?? (frame.isMainFrame ? popupTitle((webView as? BrowserView)?.address) : "Embedded page")
    let focus = webView.window?.firstResponder as? NSView
    dialogs.ask(
      BrowserDialog(
        kind: kind, host: host, text: shownText(text),
        filled: String(filled.prefix(longestFilled)),
        focused: webView.window?.isKeyWindow == true && focus?.isDescendant(of: webView) == true),
      answer: answer)
  }

  @objc(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:)
  func webView(
    _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void
  ) { ask(.alert, message, in: webView, by: frame) { _ in completionHandler() } }

  @objc(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:)
  func webView(
    _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void
  ) { ask(.confirm, message, in: webView, by: frame) { completionHandler($0.accept) } }

  @objc(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:)
  func webView(
    _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
    defaultText: String?, initiatedByFrame frame: WKFrameInfo,
    completionHandler: @escaping @MainActor (String?) -> Void
  ) {
    ask(.prompt, prompt, filled: defaultText ?? "", in: webView, by: frame) {
      completionHandler($0.accept ? $0.text : nil)
    }
  }

  @objc(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:)
  func webView(
    _ webView: WKWebView, asksBeforeLeaving message: String, by frame: WKFrameInfo,
    completionHandler: @escaping @MainActor (Bool) -> Void
  ) {
    if encryption.left { return completionHandler(true) }
    ask(.leave, leaveText, in: webView, by: frame) { [weak self] given in
      if given.accept { self?.encryption.leftPage() }
      completionHandler(given.accept)
      if !given.accept { (webView as? BrowserView)?.stop() }
    }
  }
}
