import CoreGraphics
import FlutterMacOS
import Foundation
import ImageIO
import UniformTypeIdentifiers

enum ImageFitFailure: String, Error {
  case tooLarge
  case unreadable
}

struct FittedImage {
  let data: Data
  let type: UTType
}

private let maxPixels = 64_000_000
private let maxJpegPixels = 200_000_000
private let qualitySteps = [0.92, 0.85, 0.78, 0.68]
private let edgeSteps = [1, 0.75, 0.55]

func fitImage(_ data: Data, resize: Bool, maxEdge: Int, maxBytes: Int) throws -> FittedImage? {
  guard var source = CGImageSourceCreateWithData(data as CFData, nil),
    let type = CGImageSourceGetType(source).flatMap({ UTType($0 as String) })
  else { throw ImageFitFailure.unreadable }
  var index = CGImageSourceGetPrimaryImageIndex(source)
  guard
    let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any],
    let width = properties[kCGImagePropertyPixelWidth] as? Int,
    let height = properties[kCGImagePropertyPixelHeight] as? Int, width > 0, height > 0
  else { throw ImageFitFailure.unreadable }
  let longest = max(width, height)
  let heic = type.conforms(to: .heic) || type.conforms(to: .heif)
  let shrinks = resize && longest > maxEdge && (heic || type == .png || type == .jpeg)
  if !heic, !shrinks, data.count <= maxBytes { return nil }
  if width > (type == .jpeg ? maxJpegPixels : maxPixels) / height { throw ImageFitFailure.tooLarge }
  if heic, CGImageSourceGetCount(source) > 1 {
    source = try alone(source, at: index, turned: properties[kCGImagePropertyOrientation])
    index = 0
  }

  let decoded = min(1, (Double(maxPixels) / Double(width * height)).squareRoot())
  let full = min(Int(Double(longest) * decoded), resize ? maxEdge : longest)
  var first: CGImage?
  if heic || shrinks {
    let kept: UTType = heic ? .jpeg : type
    let image = try scaled(source, at: index, to: full)
    let encoded = try encode(image, as: kept, quality: qualitySteps[0])
    if encoded.count <= maxBytes { return FittedImage(data: encoded, type: kept) }
    if kept == .jpeg { first = image }
  }

  if let first, let fitted = try recompressed(first, qualitySteps.dropFirst(), maxBytes) {
    return fitted
  }
  var edges = edgeSteps.dropFirst(first == nil ? 0 : 1).map { Double(full) * $0 }
  if !resize, longest > maxEdge {
    for edge in edgeSteps.map({ Double(maxEdge) * $0 }) where edge < edges.last! {
      edges.append(edge)
    }
  }
  for edge in edges {
    let image = try scaled(source, at: index, to: max(1, Int(edge.rounded())))
    if let fitted = try recompressed(image, qualitySteps[...], maxBytes) { return fitted }
  }
  throw ImageFitFailure.tooLarge
}

private func recompressed(
  _ image: CGImage, _ qualities: ArraySlice<Double>, _ maxBytes: Int
) throws -> FittedImage? {
  for quality in qualities {
    let encoded = try encode(image, as: .jpeg, quality: quality)
    if encoded.count <= maxBytes { return FittedImage(data: encoded, type: .jpeg) }
  }
  return nil
}

private func alone(
  _ source: CGImageSource, at index: Int, turned orientation: Any?
) throws -> CGImageSource {
  let single = NSMutableData()
  guard let image = CGImageSourceCreateImageAtIndex(source, index, nil),
    let destination = CGImageDestinationCreateWithData(
      single, UTType.tiff.identifier as CFString, 1, nil)
  else { throw ImageFitFailure.unreadable }
  CGImageDestinationAddImage(
    destination, image, [kCGImagePropertyOrientation: orientation ?? 1] as CFDictionary)
  guard CGImageDestinationFinalize(destination),
    let kept = CGImageSourceCreateWithData(single, nil)
  else { throw ImageFitFailure.unreadable }
  return kept
}

private func scaled(_ source: CGImageSource, at index: Int, to edge: Int) throws -> CGImage {
  let options: [CFString: Any] = [
    kCGImageSourceCreateThumbnailFromImageAlways: true,
    kCGImageSourceCreateThumbnailWithTransform: true,
    kCGImageSourceThumbnailMaxPixelSize: edge,
  ]
  guard let image = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary)
  else { throw ImageFitFailure.unreadable }
  return image
}

private func encode(_ image: CGImage, as type: UTType, quality: Double) throws -> Data {
  let encoded = NSMutableData()
  guard
    let destination = CGImageDestinationCreateWithData(
      encoded, type.identifier as CFString, 1, nil)
  else { throw ImageFitFailure.unreadable }
  let opaque = type == .jpeg ? try onWhite(image) : image
  CGImageDestinationAddImage(
    destination, opaque, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
  guard CGImageDestinationFinalize(destination) else { throw ImageFitFailure.unreadable }
  return encoded as Data
}

private func onWhite(_ image: CGImage) throws -> CGImage {
  switch image.alphaInfo {
  case .none, .noneSkipFirst, .noneSkipLast: return image
  default: break
  }
  let space =
    image.colorSpace.flatMap { $0.model == .rgb && $0.supportsOutput ? $0 : nil }
    ?? CGColorSpace(name: CGColorSpace.sRGB)!
  guard
    let context = CGContext(
      data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
      space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
  else { throw ImageFitFailure.unreadable }
  let whole = CGRect(x: 0, y: 0, width: image.width, height: image.height)
  context.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
  context.fill(whole)
  context.draw(image, in: whole)
  guard let flat = context.makeImage() else { throw ImageFitFailure.unreadable }
  return flat
}

func printJpeg(_ bytes: Data, width: Int, height: Int) throws -> Data {
  guard (1...4000).contains(width), (1...4000).contains(height),
    bytes.count == width * height * 4,
    let source = CGDataProvider(data: bytes as CFData),
    let image = CGImage(
      width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
      provider: source, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
  else { throw ImageFitFailure.unreadable }
  return try encode(image, as: .jpeg, quality: 0.88)
}

private let imageQueue = DispatchQueue(label: "liquid.image", qos: .userInitiated)

func imageCall(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
  if call.method == "printJpeg", let args = call.arguments as? [String: Any],
    let bytes = (args["bytes"] as? FlutterStandardTypedData)?.data,
    let width = args["width"] as? Int, let height = args["height"] as? Int
  {
    imageQueue.async {
      let jpeg = try? printJpeg(bytes, width: width, height: height)
      DispatchQueue.main.async { result(jpeg.map { FlutterStandardTypedData(bytes: $0) }) }
    }
    return
  }
  guard call.method == "fit" else { return result(FlutterMethodNotImplemented) }
  guard let arguments = call.arguments as? [String: Any],
    let bytes = (arguments["bytes"] as? FlutterStandardTypedData)?.data,
    let resize = arguments["resize"] as? Bool,
    let maxEdge = arguments["maxEdge"] as? Int,
    let maxBytes = arguments["maxBytes"] as? Int
  else {
    return result(FlutterError(code: "arguments", message: "wrong arguments", details: nil))
  }
  imageQueue.async {
    let answer: Any?
    do {
      let fitted = try autoreleasepool {
        try fitImage(bytes, resize: resize, maxEdge: maxEdge, maxBytes: maxBytes)
      }
      answer = fitted.map {
        ["bytes": FlutterStandardTypedData(bytes: $0.data), "jpeg": $0.type == .jpeg]
      }
    } catch {
      answer = FlutterError(
        code: (error as? ImageFitFailure ?? .unreadable).rawValue, message: nil, details: nil)
    }
    DispatchQueue.main.async { result(answer) }
  }
}
