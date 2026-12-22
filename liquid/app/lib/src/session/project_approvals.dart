import '../rust/api/details.dart';
import 'session_state.dart';

bool offersProjectApproval(SessionState state) {
  final thread = state.thread;
  final ThreadSession(:host, :root) = thread;
  if (thread.draft || host == null || root == null) return false;
  if (state.main?.thread case final shown?) {
    final shownRoot = shown.draft ? shown.startRoot.value : shown.root;
    if (!identical(shown.viewHost, host) || shownRoot != root) return false;
  }
  final agent = state.agents.hostedOf(thread)?.agent;
  if (agent != null && agent.root != root) return false;
  final related = thread.lineage.value;
  return related != null &&
      related.rows
          .where(
            (row) =>
                row.relation == BridgeLineageRelation.parentAgent ||
                row.relation == BridgeLineageRelation.parentThread,
          )
          .every((row) => state.listedThread(row.threadId, host)?.root == root);
}
