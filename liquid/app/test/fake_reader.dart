import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/reader.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart' as requests;

BridgePart partOf({
  int at = 0,
  int removed = 0,
  bool more = false,
  List<BridgePage> pages = const [],
  List<BridgeParagraph> paragraphs = const [],
  List<BridgePending> pending = const [],
}) => BridgePart(
  at: at,
  removed: removed,
  more: more,
  pages: pages,
  paragraphs: paragraphs,
  pending: pending,
);

class FakeReader extends Fake implements BridgeReader {
  FakeReader(this._read);

  final Future<BridgePart> Function(int given) _read;
  var _given = 0;

  @override
  Future<BridgePart> read() async {
    final part = await _read(_given);
    _given +=
        part.pages.length +
        part.paragraphs.length +
        part.pending.length -
        part.removed;
    return part;
  }

  @override
  void dispose() {}
}

mixin WholeReaders implements LiquidWorkspace {
  @override
  BridgeReader pagesReader({required String area}) => FakeReader((given) async {
    final asked = requests.query(
      BridgeQueryKind.pages,
      area: area,
      limit: 1 << 30,
    );
    final answer = await query(query: asked);
    return partOf(removed: given, pages: answer.pages);
  });

  @override
  BridgeReader sectionReader({required String page, required String block}) =>
      FakeReader((given) async {
        final asked = requests.query(
          BridgeQueryKind.section,
          page: page,
          block: block,
        );
        final answer = await query(query: asked);
        return partOf(removed: given, paragraphs: answer.section);
      });

  @override
  BridgeReader pendingReader() => FakeReader(
    (given) async => partOf(removed: given, pending: await toReview()),
  );
}
