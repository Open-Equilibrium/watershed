import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

Future<String?> chooseSaveLocation(String name) async {
  if (defaultTargetPlatform == .linux) {
    return const MethodChannel('liquid/window')
        .invokeMethod<String>('saveLocation', name);
  }
  return (await getSaveLocation(suggestedName: name))?.path;
}
