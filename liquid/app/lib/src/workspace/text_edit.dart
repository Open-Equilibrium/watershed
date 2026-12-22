import '../editing/text_change.dart';
import '../rust/api/workspace.dart';
import 'workspace_state.dart';

int rebased(int at, String from, String to) {
  final (:start, :removed, :inserted) = changeBetween(from, to);
  if (at <= start) return at;
  if (at >= start + removed.length) {
    return at + inserted.length - removed.length;
  }
  return start;
}

BridgeMutation textEdit(String page, String block, String from, String to) {
  final (:start, :removed, :inserted) = changeBetween(from, to);
  return mutation(
    BridgeMutationKind.editText,
    page: page,
    block: block,
    at: start,
    delete: removed.length,
    text: inserted,
  );
}
