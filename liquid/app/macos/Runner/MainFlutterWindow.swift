import Carbon.HIToolbox
import Cocoa
import FlutterMacOS
import Network
import PDFKit
import ServiceManagement
import Vision
import WebKit
import webview_flutter_wkwebview

class MainFlutterWindow: NSWindow {
  private var notifications: ThreadNotifications?
  private var networkMonitor: NWPathMonitor?

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)
    self.contentMinSize = NSSize(width: 1050, height: 640)
    self.titlebarAppearsTransparent = true
    self.titleVisibility = .hidden
    self.styleMask.insert(.fullSizeContentView)

    RegisterGeneratedPlugins(registry: flutterViewController)
    FlutterMethodChannel(
      name: "liquid/liquid_key", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(liquidKey)
    FlutterMethodChannel(
      name: "liquid/clipboard", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(clipboardCall)
    pdfChannel = FlutterMethodChannel(
      name: "liquid/pdf", binaryMessenger: flutterViewController.engine.binaryMessenger)
    pdfChannel?.setMethodCallHandler(pdfPages)
    FlutterMethodChannel(
      name: "liquid/image", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(imageCall)
    FlutterMethodChannel(
      name: "liquid/open", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(openFilesOrFolders)
    FlutterMethodChannel(
      name: "liquid/fonts", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler { call, result in
      result(
        call.method == "families"
          ? NSFontManager.shared.availableFontFamilies : FlutterMethodNotImplemented)
    }
    FlutterMethodChannel(
      name: "liquid/ink", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(recognizeInk)
    browserChannel = FlutterMethodChannel(
      name: "liquid/browser", binaryMessenger: flutterViewController.engine.binaryMessenger)
    browserChannel?.setMethodCallHandler { [weak flutterViewController] call, result in
      guard let registry = flutterViewController else {
        return result(FlutterError(code: "gone", message: "The window closed.", details: nil))
      }
      browserCall(call, registry: registry, result: result)
    }
    watchAccessibility(
      FlutterMethodChannel(
        name: "liquid/accessibility",
        binaryMessenger: flutterViewController.engine.binaryMessenger))
    networkMonitor = watchNetwork(
      FlutterMethodChannel(
        name: "liquid/network", binaryMessenger: flutterViewController.engine.binaryMessenger))
    FlutterMethodChannel(
      name: "liquid/window", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler { [weak self] call, result in
      self?.titleBarCall(call)
      result(nil)
    }
    notifications = ThreadNotifications(
      messenger: flutterViewController.engine.binaryMessenger, window: self)
    incomingLinks.attach(flutterViewController.engine.binaryMessenger)
    logKeysIfAsked()

    super.awakeFromNib()
    placeWindowButtons()
    for name in [NSWindow.didResizeNotification, NSWindow.didExitFullScreenNotification] {
      NotificationCenter.default.addObserver(forName: name, object: self, queue: .main) {
        [weak self] _ in self?.placeWindowButtons()
      }
    }
  }

  @objc func windowShouldClose(_ sender: NSWindow) -> Bool {
    NSApp.terminate(sender)
    return false
  }

  private func titleBarCall(_ call: FlutterMethodCall) {
    switch call.method {
    case "drag":
      if let event = NSApp.currentEvent { performDrag(with: event) }
    case "doubleClick":
      switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
      case "Minimize": miniaturize(nil)
      case "None": break
      default: zoom(nil)
      }
    case "close": performClose(nil)
    default: break
    }
  }

  private func placeWindowButtons() {
    guard let close = standardWindowButton(.closeButton), let bar = close.superview,
      let container = bar.superview
    else { return }
    container.frame = NSRect(
      x: 0, y: frame.height - topRowHeight, width: frame.width, height: topRowHeight)
    bar.frame = container.bounds
    for (index, kind) in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
      .enumerated()
    {
      guard let button = standardWindowButton(kind) else { continue }
      button.setFrameOrigin(
        NSPoint(
          x: 24 + CGFloat(index) * 20 - button.frame.width / 2,
          y: (topRowHeight - button.frame.height) / 2))
    }
  }
}

private let topRowHeight: CGFloat = 44

private func watchAccessibility(_ channel: FlutterMethodChannel) {
  let workspace = NSWorkspace.shared
  channel.setMethodCallHandler { call, result in
    switch call.method {
    case "reduceTransparency": result(workspace.accessibilityDisplayShouldReduceTransparency)
    case "increaseContrast": result(workspace.accessibilityDisplayShouldIncreaseContrast)
    default: result(FlutterMethodNotImplemented)
    }
  }
  workspace.notificationCenter.addObserver(
    forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil,
    queue: .main
  ) { _ in
    channel.invokeMethod(
      "reduceTransparency", arguments: workspace.accessibilityDisplayShouldReduceTransparency)
    channel.invokeMethod(
      "increaseContrast", arguments: workspace.accessibilityDisplayShouldIncreaseContrast)
  }
}

private func watchNetwork(_ channel: FlutterMethodChannel) -> NWPathMonitor {
  NSWorkspace.shared.notificationCenter.addObserver(
    forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
  ) { _ in channel.invokeMethod("changed", arguments: nil) }
  let monitor = NWPathMonitor()
  var atStart = true
  monitor.pathUpdateHandler = { path in
    defer { atStart = false }
    if atStart || path.status != .satisfied { return }
    channel.invokeMethod("changed", arguments: nil)
  }
  monitor.start(queue: .main)
  return monitor
}

private func logKeysIfAsked() {
  guard ProcessInfo.processInfo.environment["LIQUID_KEY_LOG"] == "1" else { return }
  let f18 = UInt16(kVK_F18)
  var liquidKeyDown = false
  var loggedKeys = Set<UInt16>()
  NotificationCenter.default.addObserver(
    forName: NSApplication.didResignActiveNotification, object: nil, queue: .main
  ) { _ in liquidKeyDown = false }
  NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { event in
    if event.type != .flagsChanged && event.keyCode == f18 {
      liquidKeyDown = event.type == .keyDown
    }
    let code = event.keyCode
    let chord =
      !event.modifierFlags.intersection([.command, .control]).isEmpty
      && !event.modifierFlags.contains(.option)
    let logged: Bool
    switch event.type {
    case .flagsChanged:
      logged = liquidKeyDown || code == f18 || code == UInt16(kVK_CapsLock)
    case .keyDown where !event.isARepeat:
      logged = liquidKeyDown || code == f18 || chord
      if logged { loggedKeys.insert(code) } else { loggedKeys.remove(code) }
    case .keyDown:
      logged = code == f18 || loggedKeys.contains(code)
    default:
      logged = code == f18 || loggedKeys.remove(code) != nil
    }
    guard logged else { return event }
    let characters = event.type == .flagsChanged ? "-" : (event.characters ?? "-")
    let plain = event.type == .flagsChanged ? "-" : (event.charactersIgnoringModifiers ?? "-")
    FileHandle.standardError.write(
      Data(
        ("native key: \(event.type.rawValue) code \(event.keyCode) chars \"\(characters)\" "
          + "plain \"\(plain)\" flags 0x\(String(event.modifierFlags.rawValue, radix: 16)) "
          + "liquid \(liquidKeyDown) repeat \(event.type == .keyDown && event.isARepeat)\n").utf8))
    return event
  }
}

private func clipboardCall(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  switch call.method {
  case "read": result(readClipboard())
  case "write":
    guard writeClipboard(call.arguments as? [String: Any] ?? [:]) else {
      return result(
        FlutterError(
          code: "unwritten", message: "The clipboard did not take the copy.", details: nil))
    }
    result(nil)
  default: result(FlutterMethodNotImplemented)
  }
}

func writeClipboard(_ flavors: [String: Any], to board: NSPasteboard = .general) -> Bool {
  let item = NSPasteboardItem()
  if let text = flavors["text"] as? String { item.setString(text, forType: .string) }
  if let html = flavors["html"] as? String { item.setString(html, forType: .html) }
  if let image = flavors["image"] as? FlutterStandardTypedData {
    item.setData(image.data, forType: .png)
  }
  guard !item.types.isEmpty else { return false }
  board.clearContents()
  return board.writeObjects([item])
}

private func readClipboard() -> [String: Any] {
  let board = NSPasteboard.general
  var read: [String: Any] = [:]
  for _ in 0..<3 {
    let change = board.changeCount
    read = clipboardFlavors(board)
    if board.changeCount == change {
      read["change"] = change
      break
    }
  }
  return read
}

private func clipboardFlavors(_ board: NSPasteboard) -> [String: Any] {
  var read: [String: Any] = [:]
  let urls =
    board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
    as? [URL] ?? []
  if !urls.isEmpty { read["files"] = urls.map { $0.path } }
  if let png = board.data(forType: .png) {
    read["image"] = FlutterStandardTypedData(bytes: png)
  } else if let tiff = board.data(forType: .tiff),
    let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
  {
    read["image"] = FlutterStandardTypedData(bytes: png)
  }
  read["vscode"] = board.string(forType: NSPasteboard.PasteboardType("vscode-editor-data"))
  read["html"] = board.string(forType: .html)
  read["urlName"] = board.string(forType: NSPasteboard.PasteboardType("public.url-name"))
  read["text"] = board.string(forType: .string)
  return read
}

private var pdfDocuments: [Int: (document: PDFDocument, queue: DispatchQueue)] = [:]
private var rangedDocuments: [Int: (document: RangedPDF, queue: DispatchQueue)] = [:]
private var nextPDFId = 1
private var pdfChannel: FlutterMethodChannel?

private func pdfPages(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  let arguments = call.arguments as? [String: Any]
  switch call.method {
  case "open":
    let bytes = (arguments?["bytes"] as? FlutterStandardTypedData)?.data ?? Data()
    DispatchQueue.global(qos: .userInitiated).async {
      guard let document = PDFDocument(data: bytes), !document.isLocked, document.pageCount > 0
      else {
        DispatchQueue.main.async {
          result(FlutterError(code: "unreadable", message: "the PDF cannot be read", details: nil))
        }
        return
      }
      let sizes = (0..<document.pageCount).map { index -> [Double] in
        let size = document.page(at: index)?.displaySize ?? .zero
        return [Double(size.width), Double(size.height)]
      }
      let boxes = (0..<document.pageCount).map { index -> [Double] in
        guard let page = document.page(at: index) else { return [0, 0, 0, 0, 0] }
        let box = page.bounds(for: .cropBox)
        let turn = ((page.rotation % 360) + 360) % 360
        return [
          Double(box.minX), Double(box.minY), Double(box.width), Double(box.height), Double(turn),
        ]
      }
      DispatchQueue.main.async {
        let id = nextPDFId
        nextPDFId += 1
        pdfDocuments[id] = (document, DispatchQueue(label: "liquid.pdf.\(id)", qos: .userInitiated))
        result(["id": id, "sizes": sizes, "boxes": boxes])
      }
    }
  case "openRanged":
    guard let reader = arguments?["reader"] as? Int, let size = arguments?["size"] as? Int
    else {
      return result(FlutterError(code: "notFound", message: "no such PDF reader", details: nil))
    }
    DispatchQueue.global(qos: .userInitiated).async {
      guard let document = RangedPDF(size: Int64(size), read: { rangeFromDart(reader, $0, $1) })
      else {
        DispatchQueue.main.async {
          result(FlutterError(code: "unreadable", message: "the PDF cannot be read", details: nil))
        }
        return
      }
      DispatchQueue.main.async {
        let id = nextPDFId
        nextPDFId += 1
        rangedDocuments[id] = (
          document, DispatchQueue(label: "liquid.pdf.\(id)", qos: .userInitiated)
        )
        result(["id": id, "sizes": document.sizes, "boxes": document.boxes])
      }
    }
  case "render":
    guard let id = arguments?["id"] as? Int, let index = arguments?["page"] as? Int
    else {
      return result(FlutterError(code: "notFound", message: "no such PDF page", details: nil))
    }
    let width = min(max((arguments?["width"] as? Int) ?? 1, 1), 4096)
    if let (document, queue) = pdfDocuments[id], index >= 0, index < document.pageCount {
      queue.async {
        let drawn = document.page(at: index).flatMap { pdfPixels(of: $0, width: width) }
        DispatchQueue.main.async { answerPixels(drawn, result) }
      }
    } else if let (document, queue) = rangedDocuments[id], index >= 0,
      index < document.pageCount
    {
      queue.async {
        let drawn = document.render(index, width: width)
        DispatchQueue.main.async { answerPixels(drawn, result) }
      }
    } else {
      result(FlutterError(code: "notFound", message: "no such PDF page", details: nil))
    }
  case "find":
    guard let id = arguments?["id"] as? Int, let (document, queue) = pdfDocuments[id],
      let query = arguments?["query"] as? String, !query.isEmpty
    else {
      return result(FlutterError(code: "notFound", message: "no such PDF", details: nil))
    }
    queue.async {
      var matches: [[String: Any]] = []
      for selection in document.findString(query, withOptions: [.caseInsensitive]) {
        for line in selection.selectionsByLine() {
          for page in line.pages {
            let box = line.bounds(for: page)
            matches.append([
              "index": document.index(for: page),
              "rect": [Double(box.minX), Double(box.minY), Double(box.maxX), Double(box.maxY)],
            ])
          }
        }
      }
      DispatchQueue.main.async { result(matches) }
    }
  case "save":
    guard let id = arguments?["id"] as? Int, let (document, queue) = pdfDocuments[id],
      let path = arguments?["path"] as? String
    else {
      return result(FlutterError(code: "notFound", message: "no such PDF", details: nil))
    }
    let notes = arguments?["notes"] as? [[String: Any]] ?? []
    queue.async {
      let copy = annotatedCopy(of: document, notes: notes)
      let saved = copy?.write(to: URL(fileURLWithPath: path)) ?? false
      DispatchQueue.main.async {
        guard saved else {
          return result(FlutterError(code: "write", message: "the copy cannot be written", details: nil))
        }
        result(nil)
      }
    }
  case "select":
    guard let id = arguments?["id"] as? Int, let (document, queue) = pdfDocuments[id],
      let index = arguments?["page"] as? Int, index >= 0, index < document.pageCount,
      let from = point(arguments?["from"]), let to = point(arguments?["to"])
    else {
      return result(FlutterError(code: "notFound", message: "no such PDF", details: nil))
    }
    queue.async {
      let page = document.page(at: index)
      let selection = page?.selection(from: from, to: to)
      var rects: [[Double]] = []
      for line in selection?.selectionsByLine() ?? [] {
        guard let page else { break }
        let box = line.bounds(for: page)
        if !box.isEmpty {
          rects.append([
            Double(box.minX), Double(box.minY), Double(box.maxX), Double(box.maxY),
          ])
        }
      }
      let text = selection?.string ?? ""
      DispatchQueue.main.async { result(["rects": rects, "text": text]) }
    }
  case "close":
    if let id = arguments?["id"] as? Int {
      pdfDocuments[id] = nil
      rangedDocuments[id] = nil
    }
    result(nil)
  default:
    result(FlutterMethodNotImplemented)
  }
}

private func annotatedCopy(of document: PDFDocument, notes: [[String: Any]]) -> PDFDocument? {
  guard let data = document.dataRepresentation(), let copy = PDFDocument(data: data) else {
    return nil
  }
  for note in notes {
    guard let index = note["index"] as? Int, let page = copy.page(at: index) else { continue }
    for stroke in note["ink"] as? [[String: Any]] ?? [] {
      let values = stroke["points"] as? [Double] ?? []
      guard values.count >= 4 else { continue }
      let width = CGFloat(stroke["width"] as? Double ?? 1)
      let path = NSBezierPath()
      path.move(to: CGPoint(x: values[0], y: values[1]))
      for at in stride(from: 2, to: values.count - 1, by: 2) {
        path.line(to: CGPoint(x: values[at], y: values[at + 1]))
      }
      let bounds = path.bounds.insetBy(dx: -width, dy: -width)
      path.transform(using: AffineTransform(translationByX: -bounds.minX, byY: -bounds.minY))
      let ink = PDFAnnotation(bounds: bounds, forType: .ink, withProperties: nil)
      ink.add(path)
      ink.color = notesColor(stroke["color"], alpha: stroke["alpha"] as? Double ?? 1)
      let border = PDFBorder()
      border.lineWidth = width
      ink.border = border
      page.addAnnotation(ink)
    }
    for text in note["text"] as? [[String: Any]] ?? [] {
      let rect = text["rect"] as? [Double] ?? []
      guard rect.count == 4 else { continue }
      let annotation = PDFAnnotation(
        bounds: CGRect(
          x: rect[0], y: rect[1], width: rect[2] - rect[0], height: rect[3] - rect[1]),
        forType: .freeText, withProperties: nil)
      annotation.contents = text["text"] as? String
      annotation.font = NSFont.systemFont(ofSize: 12)
      annotation.fontColor = notesColor(text["color"], alpha: 1)
      page.addAnnotation(annotation)
    }
  }
  return copy
}

private func notesColor(_ value: Any?, alpha: Double) -> NSColor {
  let rgb = value as? [Double] ?? []
  guard rgb.count == 3 else { return NSColor(white: 0, alpha: CGFloat(alpha)) }
  return NSColor(
    red: CGFloat(rgb[0]), green: CGFloat(rgb[1]), blue: CGFloat(rgb[2]), alpha: CGFloat(alpha))
}

private extension PDFPage {
  var displaySize: CGSize {
    pageDisplaySize(of: bounds(for: .cropBox), rotation: rotation)
  }
}

private func point(_ value: Any?) -> CGPoint? {
  guard let values = value as? [Double], values.count == 2 else { return nil }
  return CGPoint(x: values[0], y: values[1])
}

private func answerPixels(_ drawn: (width: Int, height: Int, pixels: Data)?, _ result: FlutterResult) {
  guard let drawn else {
    return result(FlutterError(code: "render", message: "the page cannot be drawn", details: nil))
  }
  result([
    "width": drawn.width, "height": drawn.height,
    "pixels": FlutterStandardTypedData(bytes: drawn.pixels),
  ])
}

private func rangeFromDart(_ reader: Int, _ position: Int64, _ count: Int) -> Data? {
  let answer = RangeAnswer()
  let answered = DispatchSemaphore(value: 0)
  DispatchQueue.main.async {
    guard let channel = pdfChannel else {
      answered.signal()
      return
    }
    channel.invokeMethod(
      "range", arguments: ["reader": reader, "start": position, "length": count]
    ) { reply in
      answer.bytes = (reply as? FlutterStandardTypedData)?.data
      answered.signal()
    }
  }
  guard answered.wait(timeout: .now() + 60) == .success else { return nil }
  return answer.bytes
}

private final class RangeAnswer {
  var bytes: Data?
}

private func pdfPixels(of page: PDFPage, width asked: Int) -> (width: Int, height: Int, pixels: Data)? {
  drawnPixels(size: page.displaySize, width: asked) { page.draw(with: .cropBox, to: $0) }
}

private func recognizeInk(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  guard call.method == "recognize" else { return result(FlutterMethodNotImplemented) }
  guard
    let picture = (call.arguments as? [String: Any])?["image"] as? FlutterStandardTypedData
  else {
    return result(FlutterError(code: "image", message: "the ink has no picture", details: nil))
  }
  DispatchQueue.global(qos: .userInitiated).async {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    do {
      try VNImageRequestHandler(data: picture.data).perform([request])
      let lines = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
      DispatchQueue.main.async { result(lines.joined(separator: "\n")) }
    } catch {
      DispatchQueue.main.async {
        result(FlutterError(code: "recognize", message: error.localizedDescription, details: nil))
      }
    }
  }
}

private let liquidKeyQueue = DispatchQueue(label: "liquid.key")

private func liquidKey(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  guard call.method == "enable" || call.method == "disable" else {
    return result(FlutterMethodNotImplemented)
  }
  guard #available(macOS 13, *) else {
    return result(
      FlutterError(code: "unsupported", message: "the Liquid key needs macOS 13", details: nil))
  }
  let enable = call.method == "enable"
  liquidKeyQueue.async {
    let error = enable ? enableLiquidKey() : disableLiquidKey()
    DispatchQueue.main.async { result(error) }
  }
}

private let helperIdentifier = Bundle.main.bundleIdentifier! + ".key"

@available(macOS 13, *)
private var loginItem: SMAppService {
  SMAppService.loginItem(identifier: helperIdentifier)
}

private var helperRunning: Bool {
  !NSRunningApplication.runningApplications(withBundleIdentifier: helperIdentifier).isEmpty
}

@available(macOS 13, *)
private func enableLiquidKey() -> FlutterError? {
  let item = loginItem
  let approval = FlutterError(
    code: "approval", message: "allow Liquid Key in System Settings → General → Login Items",
    details: nil)
  do {
    if item.status == .requiresApproval { return approval }
    if item.status == .enabled && !helperRunning { try item.unregister() }
    if item.status != .enabled { try item.register() }
    return item.status == .requiresApproval ? approval : nil
  } catch {
    return FlutterError(code: "enable", message: error.localizedDescription, details: nil)
  }
}

@available(macOS 13, *)
private func disableLiquidKey() -> FlutterError? {
  let item = loginItem
  var failure: Error?
  if item.status == .enabled || item.status == .requiresApproval {
    do { try item.unregister() } catch { failure = error }
  }
  if failure != nil {
    for helper in NSRunningApplication.runningApplications(withBundleIdentifier: helperIdentifier) {
      kill(helper.processIdentifier, SIGTERM)
    }
  }
  do { try runHelper("--remove") } catch { failure = failure ?? error }
  return failure.map {
    FlutterError(code: "disable", message: $0.localizedDescription, details: nil)
  }
}

struct HelperFailed: LocalizedError {
  let errorDescription: String?
}

func helperRefusal(status: Int32, said: Data) -> HelperFailed {
  let message = String(decoding: said, as: UTF8.self).trimmingCharacters(
    in: .whitespacesAndNewlines)
  return HelperFailed(
    errorDescription: message.isEmpty
      ? "the Liquid key helper failed with status \(status)" : message)
}

func runHelper(
  _ argument: String,
  at helper: URL = Bundle.main.bundleURL.appendingPathComponent(
    "Contents/Library/LoginItems/LiquidKey.app/Contents/MacOS/LiquidKey")
) throws {
  let finished = DispatchSemaphore(value: 0)
  let run = Process()
  let said = Pipe()
  run.executableURL = helper
  run.arguments = [argument]
  run.standardError = said
  run.terminationHandler = { _ in finished.signal() }
  var diagnostic = Data()
  let drained = DispatchSemaphore(value: 0)
  try run.run()
  DispatchQueue.global(qos: .utility).async {
    let reading = said.fileHandleForReading
    while true {
      let chunk = reading.availableData
      if chunk.isEmpty { break }
      if diagnostic.count < 4096 { diagnostic.append(chunk.prefix(4096 - diagnostic.count)) }
    }
    drained.signal()
  }
  if finished.wait(timeout: .now() + 10) == .timedOut {
    run.terminate()
    throw HelperFailed(errorDescription: "the Liquid key helper did not finish")
  }
  drained.wait()
  if run.terminationStatus != 0 {
    throw helperRefusal(status: run.terminationStatus, said: diagnostic)
  }
}

private func openFilesOrFolders(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
  if call.method == "browse" {
    let address = (call.arguments as? [String: Any])?["url"] as? String
    guard let address, let url = URL(string: address),
      ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "")
    else { return result(false) }
    return result(NSWorkspace.shared.open(url))
  }
  guard call.method == "pick" else { return result(FlutterMethodNotImplemented) }
  let arguments = call.arguments as? [String: Any]
  let panel = NSOpenPanel()
  panel.canChooseFiles = true
  panel.canChooseDirectories = true
  panel.allowsMultipleSelection = arguments?["multiple"] as? Bool ?? false
  if let title = arguments?["title"] as? String { panel.message = title }
  panel.begin { response in
    result(response == .OK ? panel.urls.map { $0.path } : nil)
  }
}

private var browserChannel: FlutterMethodChannel?
private let separates = SeparatePreviews { id in
  browserChannel?.invokeMethod("separateClosed", arguments: ["id": id])
}

private func browserCall(
  _ call: FlutterMethodCall, registry: FlutterPluginRegistry, result: @escaping FlutterResult
) {
  guard let args = call.arguments as? [String: Any], let id = args["id"] as? Int64,
    let webView = FWFWebViewFlutterWKWebViewExternalAPI.webView(
      forIdentifier: id, withPluginRegistry: registry)
  else {
    return result(FlutterError(code: "no-view", message: "The page has no view.", details: nil))
  }
  switch call.method {
  case "guard":
    guardBrowser(webView) { request in
      browserChannel?.invokeMethod("request", arguments: request.arguments(id: id))
    }
    listenToPage(webView) { on in
      browserChannel?.invokeMethod("audible", arguments: ["id": id, "on": on])
    }
    result(nil)
  case "download":
    if let address = args["url"] as? String, let url = URL(string: address) {
      browserGuard(of: webView)?.start(url)
    }
    result(nil)
  case "focus":
    focusPage(webView)
    result(nil)
  case "appearance":
    switch args["scheme"] as? String {
    case "light": webView.appearance = NSAppearance(named: .aqua)
    case "dark": webView.appearance = NSAppearance(named: .darkAqua)
    default: webView.appearance = nil
    }
    result(nil)
  case "mute":
    guard mutePage(webView, args["on"] as? Bool == true) else {
      return result(
        FlutterError(code: "mute", message: "This macOS cannot mute a page.", details: nil))
    }
    result(nil)
  case "separate":
    if args["open"] as? Bool == true {
      separates.open(webView, id: id, title: args["title"] as? String) { failure in
        result(failure.map { FlutterError(code: "separate", message: $0, details: nil) })
      }
    } else {
      separates.close(id)
      result(nil)
    }
  case "snapshot":
    let configuration = WKSnapshotConfiguration()
    if let crop = args["rect"] as? [Double], crop.count == 4 {
      let visible = CGRect(x: crop[0], y: crop[1], width: crop[2], height: crop[3])
        .intersection(webView.bounds)
      if visible.isNull || visible.isEmpty {
        return result(
          FlutterError(
            code: "snapshot", message: "The marked area is not on screen.", details: nil))
      }
      configuration.rect = visible
    }
    webView.takeSnapshot(with: configuration) { image, error in
      guard let image, let png = pngOnWhite(image) else {
        return result(
          FlutterError(
            code: "snapshot",
            message: error?.localizedDescription ?? "WebKit returned no picture.",
            details: nil))
      }
      result(FlutterStandardTypedData(bytes: png))
    }
  default:
    result(FlutterMethodNotImplemented)
  }
}

private func pngOnWhite(_ image: NSImage) -> Data? {
  guard let picture = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
    let space = CGColorSpace(name: CGColorSpace.sRGB),
    let context = CGContext(
      data: nil, width: picture.width, height: picture.height, bitsPerComponent: 8,
      bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
  else { return nil }
  let frame = CGRect(x: 0, y: 0, width: picture.width, height: picture.height)
  context.setFillColor(.white)
  context.fill(frame)
  context.draw(picture, in: frame)
  guard let flat = context.makeImage() else { return nil }
  return NSBitmapImageRep(cgImage: flat).representation(using: .png, properties: [:])
}
