import 'dart:math' as math;
import 'dart:typed_data';

const attachmentPart = 1 << 20;

const _kept = 8;

typedef AttachmentRead = Future<Uint8List> Function(int start, int length);

class AttachmentParts {
  AttachmentParts({required this.size, required this.read});

  final int size;

  final AttachmentRead read;

  final _parts = <int, Uint8List>{};

  Future<Uint8List> bytes(int start, int length) async {
    final end = math.min(start + length, size);
    if (start < 0 || end <= start) return Uint8List(0);
    final out = Uint8List(end - start);
    for (
      var index = start ~/ attachmentPart;
      index * attachmentPart < end;
      index++
    ) {
      final first = index * attachmentPart;
      final part = await _part(index);
      final from = math.max(start, first);
      final to = math.min(end, first + part.length);
      out.setRange(from - start, to - start, part, from - first);
    }
    return out;
  }

  Future<Uint8List> _part(int index) async {
    final known = _parts.remove(index);
    if (known != null) return _parts[index] = known;
    final first = index * attachmentPart;
    final expected = math.min(attachmentPart, size - first);
    final part = await read(first, expected);
    if (part.length != expected) {
      throw StateError('the file changed while it was read');
    }
    _parts[index] = part;
    while (_parts.length > _kept) {
      _parts.remove(_parts.keys.first);
    }
    return part;
  }
}
