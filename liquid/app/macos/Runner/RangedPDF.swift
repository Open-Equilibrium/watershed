import CoreGraphics
import Foundation

final class RangedPDF {
  private let document: CGPDFDocument
  let sizes: [[Double]]
  let boxes: [[Double]]

  var pageCount: Int { sizes.count }

  init?(size: Int64, read: @escaping (Int64, Int) -> Data?) {
    let info = Unmanaged.passRetained(RangeSource(size: size, read: read)).toOpaque()
    guard let provider = CGDataProvider(directInfo: info, size: size, callbacks: &rangedCallbacks)
    else {
      Unmanaged<RangeSource>.fromOpaque(info).release()
      return nil
    }
    guard let document = CGPDFDocument(provider),
      document.isUnlocked || document.unlockWithPassword(""),
      document.numberOfPages > 0
    else { return nil }
    var sizes: [[Double]] = []
    var boxes: [[Double]] = []
    for number in 1...document.numberOfPages {
      guard let page = document.page(at: number) else { return nil }
      let box = page.getBoxRect(.cropBox)
      let size = pageDisplaySize(of: box, rotation: Int(page.rotationAngle))
      sizes.append([Double(size.width), Double(size.height)])
      let turn = ((Int(page.rotationAngle) % 360) + 360) % 360
      boxes.append([
        Double(box.minX), Double(box.minY), Double(box.width), Double(box.height), Double(turn),
      ])
    }
    self.document = document
    self.sizes = sizes
    self.boxes = boxes
  }

  func render(_ index: Int, width: Int) -> (width: Int, height: Int, pixels: Data)? {
    guard index >= 0, index < pageCount, let page = document.page(at: index + 1) else {
      return nil
    }
    let box = page.getBoxRect(.cropBox)
    let size = pageDisplaySize(of: box, rotation: Int(page.rotationAngle))
    return drawnPixels(size: size, width: width) { context in
      context.concatenate(
        page.getDrawingTransform(
          .cropBox, rect: CGRect(origin: .zero, size: size), rotate: 0,
          preserveAspectRatio: true))
      context.drawPDFPage(page)
    }
  }
}

func pageDisplaySize(of box: CGRect, rotation: Int) -> CGSize {
  rotation % 180 == 0 ? box.size : CGSize(width: box.height, height: box.width)
}

func drawnPixels(
  size: CGSize, width asked: Int, draw: (CGContext) -> Void
) -> (width: Int, height: Int, pixels: Data)? {
  guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0
  else { return nil }
  let ratio = Double(size.height) / Double(size.width)
  let width = Int(min(Double(asked), max(1, (4096 / ratio).rounded(.down))))
  let height = Int(min(4096, max(1, (Double(width) * ratio).rounded())))
  guard
    let context = CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
  else { return nil }
  context.setFillColor(CGColor(gray: 1, alpha: 1))
  context.fill(CGRect(x: 0, y: 0, width: width, height: height))
  context.scaleBy(x: CGFloat(width) / size.width, y: CGFloat(height) / size.height)
  draw(context)
  return withExtendedLifetime(context) { () -> (width: Int, height: Int, pixels: Data)? in
    guard let pixels = context.data else { return nil }
    return (width, height, Data(bytes: pixels, count: width * height * 4))
  }
}

private final class RangeSource {
  let size: Int64
  let read: (Int64, Int) -> Data?

  init(size: Int64, read: @escaping (Int64, Int) -> Data?) {
    self.size = size
    self.read = read
  }
}

private var rangedCallbacks = CGDataProviderDirectCallbacks(
  version: 0,
  getBytePointer: nil,
  releaseBytePointer: nil,
  getBytesAtPosition: { info, buffer, position, count in
    guard let info else { return 0 }
    let source = Unmanaged<RangeSource>.fromOpaque(info).takeUnretainedValue()
    guard let bytes = source.read(position, count), !bytes.isEmpty else { return 0 }
    let copied = min(bytes.count, count)
    bytes.withUnsafeBytes { buffer.copyMemory(from: $0.baseAddress!, byteCount: copied) }
    return copied
  },
  releaseInfo: { info in
    guard let info else { return }
    Unmanaged<RangeSource>.fromOpaque(info).release()
  })
