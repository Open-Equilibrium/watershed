import Cocoa
import FlutterMacOS
import ImageIO
import UniformTypeIdentifiers
import WebKit
import XCTest

@testable import Liquid

class RunnerTests: XCTestCase {
  func testThreadNotificationTellsTheThreadAndStaysSilent() throws {
    let thread = [
      "environment": "env-1", "thread": "one", "title": "Thread completed", "body": "Fix login",
    ]
    let content = try XCTUnwrap(threadNotificationContent(thread))
    XCTAssertEqual(content.title, "Thread completed")
    XCTAssertEqual(content.body, "Fix login")
    XCTAssertNil(content.sound)
    XCTAssertEqual(
      content.userInfo as? [String: String], ["environment": "env-1", "thread": "one"])
    XCTAssertNil(threadNotificationContent(["thread": "one"]))
    let elsewhere = thread.merging(["environment": "env-2"]) { $1 }
    XCTAssertNotEqual(
      threadNotificationIdentifier(thread), threadNotificationIdentifier(elsewhere))
  }

  func testRefusedHelperShowsItsOwnMessage() {
    let refusal = helperRefusal(status: 1, said: Data("  Caps Lock is still held by Liquid\n".utf8))
    XCTAssertEqual(refusal.localizedDescription, "Caps Lock is still held by Liquid")

    let silent = helperRefusal(status: 3, said: Data())
    XCTAssertEqual(silent.localizedDescription, "the Liquid key helper failed with status 3")
  }

  func testHelperWritingMoreThanAPipeHoldsIsReportedNotTimedOut() throws {
    let directory = FileManager.default.temporaryDirectory
      .appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    let helper = directory.appendingPathComponent("helper")
    try """
    #!/bin/sh
    echo 'Caps Lock is still held by Liquid' >&2
    yes e | head -c 1048576 >&2
    exit 1

    """.write(to: helper, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: helper.path)

    let started = Date()
    XCTAssertThrowsError(try runHelper("--remove", at: helper)) { error in
      XCTAssertTrue(
        error.localizedDescription.hasPrefix("Caps Lock is still held by Liquid"),
        error.localizedDescription)
    }
    XCTAssertLessThan(Date().timeIntervalSince(started), 5)
  }

  func testSeparatePreviewHoldsThePageScaledAtItsShapeAndGivesItBack() {
    let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 1000, height: 500))
    webView.autoresizingMask = [.minXMargin, .maxYMargin]
    let resizing = webView.autoresizingMask
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: " Docs ") { closed += 1 }
    let panel = preview.panel
    XCTAssertEqual(panel.title, "Preview · Docs")
    XCTAssertEqual(panel.level, .floating)
    XCTAssertTrue(webView.superview === panel.contentView)
    let content = panel.contentView!.bounds.size
    XCTAssertEqual(content.width / content.height, 2, accuracy: 0.01)
    XCTAssertEqual(webView.pageZoom, content.width / 1000, accuracy: 0.001)

    panel.setContentSize(NSSize(width: 600, height: 300))
    XCTAssertEqual(webView.pageZoom, 0.6, accuracy: 0.001)

    panel.performClose(nil)
    XCTAssertEqual(closed, 1)
    XCTAssertNil(webView.superview)
    XCTAssertEqual(webView.pageZoom, 1)
    XCTAssertEqual(webView.autoresizingMask, resizing)
  }

  func testSeparatePreviewClosedByLiquidDoesNotReportItself() {
    let webView = WKWebView(frame: .zero)
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: nil) { closed += 1 }
    XCTAssertEqual(preview.panel.title, "Browser preview")
    preview.close()
    XCTAssertEqual(closed, 0)
    XCTAssertNil(webView.superview)
  }

  func testSeparateSizeKeepsTheAreaAndNeverShrinksBelowTheMinimum() {
    let wide = separateFittedSize(NSSize(width: 480, height: 320), aspect: 2)
    XCTAssertEqual(wide.width / wide.height, 2, accuracy: 0.01)
    XCTAssertEqual(wide.width * wide.height, 480 * 320, accuracy: 2000)
    XCTAssertEqual(separateFittedSize(.zero, aspect: 2), NSSize(width: 320, height: 160))
    XCTAssertEqual(
      separateFittedSize(NSSize(width: 100, height: 50), aspect: 2), NSSize(width: 320, height: 160))
  }

  func testClosingASeparatePreviewCancelsAnOpenStillWaitingForThePage() {
    let webView = WKWebView(frame: .zero)
    let browser = NSView()
    browser.addSubview(webView)
    let previews = SeparatePreviews { _ in }
    let answered = expectation(description: "the open answers")
    previews.open(webView, id: 1, title: nil) { failure in
      XCTAssertNil(failure)
      answered.fulfill()
    }
    previews.close(1)
    webView.removeFromSuperview()
    wait(for: [answered], timeout: 2)
    XCTAssertNil(previews.shown[1])
    XCTAssertNil(webView.superview)
  }

  private func picture(_ width: Int, _ height: Int, as type: UTType, noise: Bool = false) -> Data {
    var generator = SystemRandomNumberGenerator()
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    if noise {
      for index in pixels.indices { pixels[index] = UInt8.random(in: 0...255, using: &generator) }
    }
    let context = CGContext(
      data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
      space: CGColorSpace(name: CGColorSpace.sRGB)!,
      bitmapInfo: (noise ? CGImageAlphaInfo.noneSkipLast : .premultipliedLast).rawValue)!
    let encoded = NSMutableData()
    let destination = CGImageDestinationCreateWithData(
      encoded, type.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, context.makeImage()!, nil)
    CGImageDestinationFinalize(destination)
    return encoded as Data
  }

  private func size(of data: Data) -> [Int] {
    let image = CGImageSourceCreateWithData(data as CFData, nil)
      .flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
    return [image?.width ?? 0, image?.height ?? 0]
  }

  func testLargeImagesAreFittedAndSmallOnesKept() throws {
    let limit = 10 * 1024 * 1024
    for type in [UTType.png, .jpeg] {
      let large = picture(3000, 1500, as: type)
      let fitted = try XCTUnwrap(
        try fitImage(large, resize: true, maxEdge: 2000, maxBytes: limit))
      XCTAssertEqual(fitted.type, type)
      XCTAssertEqual(size(of: fitted.data), [2000, 1000])
      XCTAssertNil(try fitImage(large, resize: false, maxEdge: 2000, maxBytes: limit))
      XCTAssertNil(
        try fitImage(
          picture(800, 400, as: type), resize: true, maxEdge: 2000, maxBytes: limit))
    }
  }

  func testAnImageOverTheByteLimitIsRecompressedOrRefused() throws {
    let noisy = picture(1200, 1200, as: .png, noise: true)
    let fitted = try XCTUnwrap(
      try fitImage(noisy, resize: false, maxEdge: 2000, maxBytes: 1_500_000))
    XCTAssertEqual(fitted.type, .jpeg)
    XCTAssertLessThanOrEqual(fitted.data.count, 1_500_000)
    XCTAssertThrowsError(try fitImage(noisy, resize: true, maxEdge: 2000, maxBytes: 100)) {
      XCTAssertEqual($0 as? ImageFitFailure, .tooLarge)
    }
    XCTAssertThrowsError(
      try fitImage(Data([1, 2, 3]), resize: true, maxEdge: 2000, maxBytes: 100)
    ) { XCTAssertEqual($0 as? ImageFitFailure, .unreadable) }
  }

  func testHeicPhotosBecomeJpeg() throws {
    let photo = picture(2400, 1200, as: .heic)
    try XCTSkipIf(photo.isEmpty, "This Mac cannot write HEIC")
    let fitted = try XCTUnwrap(
      try fitImage(photo, resize: true, maxEdge: 2000, maxBytes: 10 * 1024 * 1024))
    XCTAssertEqual(fitted.type, .jpeg)
    XCTAssertEqual(size(of: fitted.data), [2000, 1000])
  }
}
