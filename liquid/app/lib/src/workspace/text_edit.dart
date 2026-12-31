import '../editing/text_change.dart';
import '../rust/api/workspace.dart';
import 'workspace_state.dart';

BridgeMutation textEdit(
  String page,
  String block,
  String from,
  String to, {
  int version = 0,
}) {
  final (:start, :removed, :inserted) = changeBetween(from, to);
  return mutation(
    .editText,
    page: page,
    block: block,
    version: version,
    at: start,
    delete: removed.length,
    text: inserted,
  );
}
