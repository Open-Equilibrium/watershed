import 'dart:io';
import 'dart:typed_data';

import 'rust/api/browser.dart';

var moveToDownloads = (String file, String name) =>
    browserKeepDownload(file: file, name: name);

Future<String> bytesToDownloads(String name, Uint8List bytes) async {
  final folder = await Directory.systemTemp.createTemp('liquid-');
  final file = await File('${folder.path}/download').writeAsBytes(bytes);
  final kept = await moveToDownloads(file.path, name);
  await folder.delete(recursive: true);
  return kept;
}
