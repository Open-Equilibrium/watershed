import 'dart:io';
import 'dart:typed_data';

import '../rust/api/browser.dart';
import 'browser_engine.dart';

var moveToDownloads = (String file, String name) =>
    browserKeepDownload(file: file, name: name);

Future<BrowserDownloadEnd> keepDownload(String file, String name) async {
  try {
    return BrowserSaved(await moveToDownloads(file, name));
  } on Object catch (error) {
    return BrowserSaveFailed(name, '$error');
  }
}

Future<void> saveToDownloads(String name, Uint8List bytes) async {
  final folder = await Directory.systemTemp.createTemp('liquid-');
  try {
    final file = await File('${folder.path}/$name').writeAsBytes(bytes);
    BrowserDownloads.end(await keepDownload(file.path, name));
  } finally {
    await folder.delete(recursive: true);
  }
}
