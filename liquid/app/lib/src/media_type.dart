const pictureTypes = {'image/png', 'image/jpeg', 'image/gif', 'image/webp'};

const _mediaTypes = {
  'png': 'image/png',
  'jpg': 'image/jpeg',
  'jpeg': 'image/jpeg',
  'gif': 'image/gif',
  'webp': 'image/webp',
  'bmp': 'image/bmp',
  'heic': 'image/heic',
  'pdf': 'application/pdf',
  'txt': 'text/plain',
  'csv': 'text/csv',
  'tsv': 'text/tab-separated-values',
  'md': 'text/markdown',
  'eml': 'message/rfc822',
  'zip': 'application/zip',
  'mov': 'video/quicktime',
  'mp4': 'video/mp4',
  'mp3': 'audio/mpeg',
};

String fileExtension(String name) {
  final dot = name.lastIndexOf('.');
  return dot <= 0 ? '' : name.substring(dot + 1).toLowerCase();
}

String mediaTypeOf(String name) => _mediaTypes[fileExtension(name)] ?? '';
