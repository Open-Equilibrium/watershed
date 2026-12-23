import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/reader.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/kept_read.dart';

BridgePage _page(String id) =>
    BridgePage(id: id, title: id, icon: '', template: false, protected: false);

class _Parts(final List<Future<BridgePart>> _parts)
    extends Fake
    implements BridgeReader {
  @override
  Future<BridgePart> read() => _parts.removeAt(0);
}

void main() {
  List<String> ids(List<BridgePage> pages) => [for (final p in pages) p.id];

  KeptRead<BridgePage> keep(List<Future<BridgePart>> parts) =>
      KeptRead(_Parts(parts), (part) => part.pages);

  BridgePart part(
    int at,
    int removed,
    List<String> pages, {
    bool more = false,
  }) => BridgePart(
    at: at,
    removed: removed,
    more: more,
    pages: [for (final id in pages) _page(id)],
    paragraphs: const [],
    pending: const [],
    versions: const [],
  );

  test('parts change the kept list in place, a long one in several', () async {
    final kept = keep([
      Future.value(part(0, 0, ['a', 'b'], more: true)),
      Future.value(part(2, 0, ['c'])),
      Future.value(part(1, 1, ['x', 'y'])),
      Future.value(part(0, 0, [])),
    ]);
    expect(ids(await kept()), ['a', 'b', 'c']);
    final changed = await kept();
    expect(ids(changed), ['a', 'x', 'y', 'c']);
    expect(await kept(), same(changed));
  });

  test('reads asked for together are applied in their order', () async {
    final first = Completer<BridgePart>();
    final kept = keep([
      first.future,
      Future.value(part(1, 0, ['b'])),
    ]);
    final both = [kept(), kept()];
    first.complete(part(0, 0, ['a']));
    expect(
      [for (final read in await Future.wait(both)) ids(read)],
      [
        ['a'],
        ['a', 'b'],
      ],
    );
  });

  test('a failed read leaves the list as it was for the next one', () async {
    final kept = keep([
      Future.value(part(0, 0, ['a'])),
      Future<BridgePart>.error('busy')..ignore(),
      Future.value(part(1, 0, ['b'])),
    ]);
    await kept();
    await expectLater(kept(), throwsA('busy'));
    expect(ids(await kept()), ['a', 'b']);
  });
}
