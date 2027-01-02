import Cocoa
import FlutterMacOS
import Network
import PDFKit
import Vision

class MainFlutterWindow: NSWindow {
  static let hostsTests = ProcessInfo.processInfo.environment["LIQUID_TESTS"] == "1"

  private var notifications: ThreadNotifications?
  private var networkMonitor: NWPathMonitor?

  override func accessibilityChildren() -> [Any]? {
    (super.accessibilityChildren() ?? []) + WebArea.pages(in: self)
  }

  override func awakeFromNib() {
    guard !Self.hostsTests else { return super.awakeFromNib() }
    if drawsOneApp { return drawHidden() }
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)
    self.contentMinSize = NSSize(width: 400, height: 360)
    self.titlebarAppearsTransparent = true
    self.titleVisibility = .hidden
    self.styleMask.insert(.fullSizeContentView)

    RegisterGeneratedPlugins(registry: flutterViewController)
    FlutterMethodChannel(
      name: "liquid/clipboard", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(clipboardCall)
    FlutterMethodChannel(
      name: "liquid/spelling", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(spellingCall)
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
    FlutterMethodChannel(
      name: "liquid/pages", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler(pagesCall(of: flutterViewController))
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
    WebEmbeds.attach(to: flutterViewController.registrar(forPlugin: "WebEmbeds"))
    notifications = ThreadNotifications(
      messenger: flutterViewController.engine.binaryMessenger, window: self)
    incomingLinks.attach(flutterViewController.engine.binaryMessenger)
    removeLiquidKey()
    Task { await removeOldBrowserData() }

    super.awakeFromNib()
    placeWindowButtons()
    for name in [NSWindow.didResizeNotification, NSWindow.didExitFullScreenNotification] {
      NotificationCenter.default.addObserver(forName: name, object: self, queue: .main) {
        [weak self] _ in self?.placeWindowButtons()
      }
    }
  }

  override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
    drawsOneApp ? frameRect : super.constrainFrameRect(frameRect, to: screen)
  }

  private func drawHidden() {
    contentViewController = FlutterViewController()
    alphaValue = 0
    ignoresMouseEvents = true
    isRestorable = false
    isExcludedFromWindowsMenu = true
    setFrame(NSRect(x: 0, y: 0, width: 2100, height: 1000), display: true)
    super.awakeFromNib()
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

let drawsOneApp = CommandLine.arguments.contains("--render-app")

private let topRowHeight: CGFloat = 44

private func watchAccessibility(_ channel: FlutterMethodChannel) {
  let workspace = NSWorkspace.shared
  channel.setMethodCallHandler { call, result in
    switch call.method {
    case "reduceMotion": result(workspace.accessibilityDisplayShouldReduceMotion)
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
      "reduceMotion", arguments: workspace.accessibilityDisplayShouldReduceMotion)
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

private let copyType = NSPasteboard.PasteboardType("org.openequilibrium.liquid.copy")
private let cellsType = NSPasteboard.PasteboardType("org.openequilibrium.liquid.cells")

func writeClipboard(_ flavors: [String: Any], to board: NSPasteboard = .general) -> Bool {
  let item = NSPasteboardItem()
  if let text = flavors["text"] as? String { item.setString(text, forType: .string) }
  if let html = flavors["html"] as? String { item.setString(html, forType: .html) }
  if let id = flavors["copyId"] as? String { item.setString(id, forType: copyType) }
  if let cells = flavors["cells"] as? String { item.setString(cells, forType: cellsType) }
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

func clipboardFlavors(_ board: NSPasteboard) -> [String: Any] {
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
  read["copyId"] = board.string(forType: copyType)
  read["cells"] = board.string(forType: cellsType)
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
      annotation.font = NSFont.systemFont(ofSize: CGFloat(text["size"] as? Double ?? 12))
      annotation.fontColor = notesColor(text["color"], alpha: 1)
      if let paper = text["paper"] { annotation.color = notesColor(paper, alpha: 1) }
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

private func openFilesOrFolders(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
  if call.method == "printPage" {
    guard let path = call.arguments as? String, path.hasSuffix(".html"),
      let web = URL(string: "https://example.invalid"),
      let browser = NSWorkspace.shared.urlForApplication(toOpen: web)
    else { return result(false) }
    NSWorkspace.shared.open(
      [URL(fileURLWithPath: path)], withApplicationAt: browser, configuration: .init()
    ) { app, _ in
      DispatchQueue.main.async { result(app != nil) }
    }
    return
  }
  if call.method == "browse" {
    let address = (call.arguments as? [String: Any])?["url"] as? String
    guard let address, let url = URL(string: address),
      ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "")
    else { return result(false) }
    return result(NSWorkspace.shared.open(url))
  }
  if call.method == "dial" {
    let address = (call.arguments as? [String: Any])?["url"] as? String
    guard let address, let url = URL(string: address),
      address.range(of: #"^tel:\+?[0-9]{3,15}\z"#, options: .regularExpression) != nil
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
