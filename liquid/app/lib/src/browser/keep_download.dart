import 'dart:io';
import 'dart:typed_data';

import '../rust/api/browser.dart';
import 'browser_engine.dart';

var moveToDownloads = (String file, String name) =>
    browserKeepDownload(file: file, name: name);

Future<BrowserDownloadEnd> keepDownload(String file, String name) =>
    _ended(name, () => moveToDownloads(file, name));

Future<BrowserDownloadEnd> _ended(
  String name,
  Future<String> Function() keep,
) async {
  try {
    return BrowserSaved(await keep());
  } on Object catch (error) {
    return BrowserSaveFailed(name, '$error');
  }
}

Future<String> bytesToDownloads(String name, Uint8List bytes) async {
  final folder = await Directory.systemTemp.createTemp('liquid-');
  final file = await File('${folder.path}/download').writeAsBytes(bytes);
  final kept = await moveToDownloads(file.path, name);
  await folder.delete(recursive: true);
  return kept;
}

Future<void> saveToDownloads(String name, Uint8List bytes) async =>
    BrowserDownloads.end(
      await _ended(name, () => bytesToDownloads(name, bytes)),
    );
