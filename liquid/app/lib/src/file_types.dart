import 'package:file_selector/file_selector.dart';

typedef FileDialog = Future<List<XFile>> Function(
  List<XTypeGroup> types, {
  required bool many,
});

FileDialog fileDialog = (types, {required many}) async => many
    ? openFiles(acceptedTypeGroups: types)
    : [?await openFile(acceptedTypeGroups: types)];

const _families = {
  'image/*': 'public.image',
  'audio/*': 'public.audio',
  'video/*': 'public.movie',
  'text/*': 'public.text',
};
final _ending = RegExp(r'^\.[^\s./]+$');
final _type = RegExp(r'^\w[\w.+-]*/[\w.+-]+$');

List<XTypeGroup> typesOf(String accept) {
  final (endings, types, families) = (<String>[], <String>[], <String>[]);
  for (final part in accept.split(',').take(100)) {
    final word = part.trim().toLowerCase();
    if (_families[word] case final family?) {
      families.add(family);
      types.add(word);
    } else if (_ending.hasMatch(word)) {
      endings.addAll([word.substring(1), word.substring(1).toUpperCase()]);
    } else if (_type.hasMatch(word)) {
      types.add(word);
    } else if (word.startsWith('.') || word.contains('/')) {
      return const [];
    }
  }
  if (endings.isEmpty && types.isEmpty) return const [];
  return [
    XTypeGroup(
      extensions: endings,
      mimeTypes: types,
      uniformTypeIdentifiers: families,
    ),
  ];
}

const _office = 'application/vnd.openxmlformats-officedocument';
const _known = {
  'aac': 'audio/aac',
  'avif': 'image/avif',
  'bmp': 'image/bmp',
  'css': 'text/css',
  'csv': 'text/csv',
  'doc': 'application/msword',
  'docx': '$_office.wordprocessingml.document',
  'eml': 'message/rfc822',
  'epub': 'application/epub+zip',
  'flac': 'audio/flac',
  'gif': 'image/gif',
  'gz': 'application/x-gzip',
  'heic': 'image/heic',
  'heif': 'image/heif',
  'htm': 'text/html',
  'html': 'text/html',
  'ico': 'image/x-icon',
  'ics': 'text/calendar',
  'jpeg': 'image/jpeg',
  'jpg': 'image/jpeg',
  'js': 'text/javascript',
  'json': 'application/json',
  'm4a': 'audio/x-m4a',
  'm4v': 'video/x-m4v',
  'md': 'text/markdown',
  'mjs': 'text/javascript',
  'mov': 'video/quicktime',
  'mp3': 'audio/mpeg',
  'mp4': 'video/mp4',
  'mpeg': 'video/mpeg',
  'mpg': 'video/mpeg',
  'oga': 'audio/ogg',
  'ogg': 'audio/ogg',
  'ogv': 'video/ogg',
  'opus': 'audio/ogg',
  'otf': 'font/otf',
  'pdf': 'application/pdf',
  'png': 'image/png',
  'ppt': 'application/vnd.ms-powerpoint',
  'pptx': '$_office.presentationml.presentation',
  'rtf': 'text/rtf',
  'svg': 'image/svg+xml',
  'tar': 'application/x-tar',
  'text': 'text/plain',
  'tif': 'image/tiff',
  'tiff': 'image/tiff',
  'ttf': 'font/ttf',
  'txt': 'text/plain',
  'vcf': 'text/x-vcard',
  'wav': 'audio/wav',
  'webm': 'video/webm',
  'webp': 'image/webp',
  'woff': 'font/woff',
  'woff2': 'font/woff2',
  'xhtml': 'application/xhtml+xml',
  'xls': 'application/vnd.ms-excel',
  'xlsx': '$_office.spreadsheetml.sheet',
  'xml': 'text/xml',
  'zip': 'application/zip',
};

const _texts = {'application/json', 'application/xhtml+xml', 'image/svg+xml'};

String typeOf(String name) {
  final dot = name.lastIndexOf('.');
  return dot < 0 ? '' : _known[name.substring(dot + 1).toLowerCase()] ?? '';
}

bool takes(List<XTypeGroup> types, String name) {
  if (types.isEmpty) return true;
  final type = typeOf(name);
  final ending = name.toLowerCase();
  return types.any(
    (group) =>
        group.extensions!.any(
          (it) =>
              ending.endsWith('.$it') || type != '' && typeOf('.$it') == type,
        ) ||
        group.mimeTypes!.any(
          (it) =>
              it == type ||
              it.endsWith('/*') && type.startsWith(it.replaceFirst('*', '')) ||
              it == 'text/*' && _texts.contains(type),
        ),
  );
}
