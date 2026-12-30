import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/reader.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/kept_read.dart';

class _Parts(final List<Future<BridgePart>> _parts)
    extends Fake
    implements BridgeReader {
  @override
  Future<BridgePart> read() => _parts.removeAt(0);
}

void main() {
  test('reads asked for together are applied in their order', () async {
    final first = Completer<BridgePart>();
    final kept = KeptRead(
      _Parts([first.future, Future.value(_part(1, 'b'))]),
      (part) => part.pages,
    );
    final both = [kept(), kept()];
    first.complete(_part(0, 'a'));
    final last = (await Future.wait(both)).last;
    expect(last.map((page) => page.id), ['a', 'b']);
  });

  test('a long change is read in all its parts, and a failed read leaves '
      'the list', () async {
    final kept = KeptRead(
      _Parts([
        Future.value(_part(0, 'a', more: true)),
        Future.value(_part(1, 'b')),
        Future<BridgePart>.error('busy')..ignore(),
        Future.value(_part(2, 'c')),
      ]),
      (part) => part.pages,
    );
    List<String> ids(List<BridgePage> pages) => [for (final p in pages) p.id];

    expect(ids(await kept()), ['a', 'b']);
    await expectLater(kept(), throwsA('busy'));
    expect(ids(await kept()), ['a', 'b', 'c']);
  });
}

BridgePart _part(int at, String id, {bool more = false}) => BridgePart(
  at: at,
  removed: 0,
  more: more,
  pages: [
    BridgePage(id: id, title: id, icon: '', template: false, protected: false),
  ],
  paragraphs: const [],
  pending: const [],
  versions: const [],
);
