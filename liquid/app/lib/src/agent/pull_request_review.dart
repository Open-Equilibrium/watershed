import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';

const _unknownAbilities = PullRequestAbilities(
  actions: [],
  denied: [],
  artifacts: false,
  editComment: false,
  inlineComment: false,
  rangeComment: false,
  reply: false,
  resolve: false,
  updateMethods: [],
  edit: false,
  searchReviewers: false,
  react: false,
  comment: true,
  verdicts: ['comment', 'approve', 'request-changes'],
  approvalAdvisory: false,
  workflowApprovals: 0,
  stacks: false,
  stackActions: false,
  stackAutoMerge: false,
  stackRebase: false,
);

const approvalNote =
    'Without write access, your approval is visible but doesn\'t count toward '
    'required reviews.';

extension PullRequestReviews on BridgePullRequestDetail {
  PullRequestAbilities get may => can ?? _unknownAbilities;
}

enum ReviewOutcome() {
  approved,
  changesRequested,
  dismissed,
}

typedef ReviewerOutcome = ({
  String key,
  String? login,
  ReviewOutcome outcome,
  String at,
  bool stale,
});

ReviewOutcome? reviewOutcome(String? state) =>
    switch (state?.trim().toLowerCase().replaceAll('_', '-')) {
      'approved' || 'approve' => .approved,
      'changes-requested' || 'request-changes' => .changesRequested,
      'dismissed' => .dismissed,
      _ => null,
    };

DateTime? _instant(String at) => DateTime.tryParse(at);

bool _after(String a, String b) => switch ((_instant(a), _instant(b))) {
  (final a?, final b?) => a.isAfter(b),
  _ => false,
};

List<ReviewerOutcome> latestReviewOutcomes(List<TimelineEvent> events) {
  String? newest;
  for (final event in events) {
    if (event.kind != 'commit') continue;
    if (newest == null || _after(event.at, newest)) newest = event.at;
  }
  final latest = <String, ReviewerOutcome>{};
  for (final event in events) {
    final outcome = event.kind == 'review' ? reviewOutcome(event.state) : null;
    if (outcome == null) continue;
    final key = event.author ?? 'ghost:${event.id ?? event.at}';
    final held = latest[key];
    if (held != null && _after(held.at, event.at)) continue;
    latest[key] = (
      key: key,
      login: event.author,
      outcome: outcome,
      at: event.at,
      stale: newest != null && _after(newest, event.at),
    );
  }
  return [
    for (final entry in latest.values)
      if (entry.outcome != .dismissed) entry,
  ];
}

enum ViewerReview() {
  approve,
  approved,
}

ViewerReview? viewerReview(
  BridgePullRequestDetail detail,
  PullRequestActivity? activity,
) {
  final viewer = detail.viewer?.toLowerCase();
  if (activity == null ||
      activity.truncated ||
      detail.state != 'open' ||
      detail.draft ||
      viewer == null ||
      detail.author?.toLowerCase() == viewer ||
      !detail.may.verdicts.contains('approve')) {
    return null;
  }
  final own = latestReviewOutcomes(activity.events)
      .where((entry) => entry.login?.toLowerCase() == viewer)
      .firstOrNull;
  return own?.outcome == .approved && !own!.stale ? .approved : .approve;
}
