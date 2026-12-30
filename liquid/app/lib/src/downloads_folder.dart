import 'dart:async';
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

typedef DownloadEnd = ({String? path, String? failure});

abstract final class Downloads() {
  static final _ended = StreamController<DownloadEnd>.broadcast();

  static Stream<DownloadEnd> get ended => _ended.stream;

  static Future<void> save(String name, Uint8List bytes) async {
    try {
      final path = await bytesToDownloads(name, bytes);
      _ended.add((path: path, failure: null));
    } on Object catch (error) {
      _ended.add((path: null, failure: 'Could not save $name: $error'));
    }
  }
}
