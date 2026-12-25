import 'dart:typed_data';

import '../downloads_folder.dart';
import 'browser_engine.dart';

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

Future<void> saveToDownloads(String name, Uint8List bytes) async =>
    BrowserDownloads.end(
      await _ended(name, () => bytesToDownloads(name, bytes)),
    );
