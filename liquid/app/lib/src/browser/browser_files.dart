import 'package:file_selector/file_selector.dart';

import '../rust/api/browser.dart';
import '../workspace/media_block.dart' show mediaTypeOf;

const _families = {
  'image/*': 'public.image',
  'video/*': 'public.movie',
  'audio/*': 'public.audio',
};

XTypeGroup? acceptedFiles(String accept) {
  final extensions = <String>[];
  final mimeTypes = <String>[];
  final families = <String>[];
  for (final part in accept.toLowerCase().split(',')) {
    final kind = part.trim();
    if (kind.isEmpty) continue;
    if (_families[kind] case final family?) {
      families.add(family);
      mimeTypes.add(kind);
    } else if (kind.length > 1 && kind.startsWith('.')) {
      extensions.add(kind.substring(1));
    } else if (kind.contains('/') && !kind.contains('*')) {
      mimeTypes.add(kind);
    } else {
      return null;
    }
  }
  if (extensions.isEmpty && mimeTypes.isEmpty) return null;
  return XTypeGroup(
    extensions: extensions,
    mimeTypes: [
      for (final type in mimeTypes)
        if (!type.endsWith('/*')) type,
    ],
    uniformTypeIdentifiers: families,
  );
}

abstract final class BrowserFiles {
  static Future<List<String>> Function({
    required bool multiple,
    required String accept,
  })
  pick = ({required multiple, required accept}) async {
    final groups = [?acceptedFiles(accept)];
    if (multiple) {
      return [
        for (final file in await openFiles(acceptedTypeGroups: groups))
          file.path,
      ];
    }
    return [?(await openFile(acceptedTypeGroups: groups))?.path];
  };
}

List<BridgeBrowserUpload> uploadsOf(List<String> paths) => [
  for (final path in paths)
    BridgeBrowserUpload(path: path, mimeType: mediaTypeOf(path)),
];
