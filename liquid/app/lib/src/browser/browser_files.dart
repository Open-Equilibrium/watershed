import '../file_types.dart';
import '../media_type.dart';
import '../rust/api/browser.dart';

abstract final class BrowserFiles() {
  static Future<List<String>> Function({
    required bool multiple,
    required String accept,
  })
  pick = ({required multiple, required accept}) async => [
    for (final file in await fileDialog(typesOf(accept), many: multiple))
      file.path,
  ];
}

List<BridgeBrowserUpload> uploadsOf(List<String> paths) => [
  for (final path in paths)
    BridgeBrowserUpload(path: path, mimeType: mediaTypeOf(path)),
];
