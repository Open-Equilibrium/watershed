import '../rust/api/git.dart';
import '../search_menu.dart';

typedef ReadRefs = Future<BridgeRefs> Function(String typed, {int cursor});

Future<Found> foundRefs(
  ReadRefs read,
  String typed,
  Found Function(BridgeRefs all, Future<Found> Function()? more) show, {
  List<BridgeRef> before = const [],
  int cursor = 0,
}) async {
  final page = await read(typed.trim(), cursor: cursor);
  final refs = [...before, ...page.refs];
  final next = page.next;
  return show(
    BridgeRefs(refs: refs, next: next, total: page.total),
    next == null
        ? null
        : () =>
              foundRefs(read, typed, show, before: refs, cursor: next.toInt()),
  );
}
