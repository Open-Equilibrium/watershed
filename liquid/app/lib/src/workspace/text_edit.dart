import '../rust/api/workspace.dart';
import 'workspace_state.dart';

(int, int, String) difference(String from, String to) {
  final shorter = to.length < from.length ? to.length : from.length;
  var start = 0;
  while (start < shorter && to.codeUnitAt(start) == from.codeUnitAt(start)) {
    start++;
  }
  var end = 0;
  while (end < shorter - start &&
      to.codeUnitAt(to.length - 1 - end) ==
          from.codeUnitAt(from.length - 1 - end)) {
    end++;
  }
  bool trail(int at) =>
      at < from.length && (from.codeUnitAt(at) & 0xFC00) == 0xDC00;
  if (start > 0 && trail(start)) start--;
  if (end > 0 && trail(from.length - end)) end--;
  return (
    start,
    from.length - start - end,
    to.substring(start, to.length - end),
  );
}

int rebased(int at, String from, String to) {
  final (start, delete, insert) = difference(from, to);
  if (at <= start) return at;
  if (at >= start + delete) return at + insert.length - delete;
  return start;
}

BridgeMutation textEdit(String page, String block, String from, String to) {
  final (at, delete, insert) = difference(from, to);
  return mutation(
    BridgeMutationKind.editText,
    page: page,
    block: block,
    at: at,
    delete: delete,
    text: insert,
  );
}
