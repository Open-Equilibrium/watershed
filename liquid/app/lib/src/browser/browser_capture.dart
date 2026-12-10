import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

String? browserArtifactsDir;

String browserCaptureName(Uri url, DateTime at, Random random) {
  final site = url.host
      .toLowerCase()
      .replaceAll(RegExp('[^a-z0-9.-]+'), '-')
      .replaceAll(RegExp('^-+|-+\$'), '');
  final id = [for (var i = 0; i < 8; i++) random.nextInt(16).toRadixString(16)]
      .join();
  return 'browser-screenshot-${site.isEmpty ? 'page' : site}-'
      '${at.millisecondsSinceEpoch.toRadixString(36)}-$id.png';
}

Future<String> saveBrowserCapture(Uint8List png, Uri url) async {
  final dir = browserArtifactsDir;
  if (dir == null) throw StateError('Liquid has no folder for captures.');
  await Directory(dir).create(recursive: true);
  final file = File(
    '$dir/${browserCaptureName(url, DateTime.now(), Random.secure())}',
  );
  await file.writeAsBytes(png, flush: true);
  return file.path;
}
