import 'dart:io';
import 'dart:typed_data';

import 'rust/api/browser.dart';

var moveToDownloads = (String file, String name) =>
    browserKeepDownload(file: file, name: name);

Future<String> bytesToDownloads(String name, Uint8List bytes) async {
  final folder = await Directory.systemTemp.createTemp('liquid-');
  try {
    final file = await File('${folder.path}/download').writeAsBytes(bytes);
    return await moveToDownloads(file.path, name);
  } finally {
    await folder.delete(recursive: true);
  }
}
