import 'package:flutter/material.dart';

import '../controls.dart';
import '../listening.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'armed_action.dart';
import 'failures.dart';
import 'pull_request_actions.dart';
import 'pull_request_review.dart';

const _verdicts = [
  (BridgeReviewVerdict.comment, 'Comment', 'comment'),
  (BridgeReviewVerdict.approve, 'Approve', 'approve'),
  (BridgeReviewVerdict.requestChanges, 'Request changes', 'request-changes'),
];

class PullRequestComposer extends StatefulWidget {
  const PullRequestComposer({
    super.key,
    required this.state,
    required this.git,
    required this.number,
    required this.place,
    required this.text,
    required this.focus,
    required this.detail,
    required this.head,
    required this.onSent,
    required this.refresh,
  });

  final SessionState state;
  final GitBackend git;
  final int number;
  final PullRequestPlace place;
  final TextEditingController text;
  final FocusNode focus;
  final BridgePullRequestDetail? detail;
  final String? head;
  final VoidCallback onSent;
  final Future<void> Function() refresh;

  @override
  State<PullRequestComposer> createState() => _PullRequestComposerState();
}

class _PullRequestComposerState extends State<PullRequestComposer>
    with Listening {
  var _chosen = BridgeReviewVerdict.comment;
  var _busy = false;

  late final _drafts = widget.state.reviewDrafts;

  @override
  void initState() {
    super.initState();
    listen(_drafts, () => setState(() {}));
    listen(widget.text, () => setState(() {}));
  }

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.place] ?? const [];

  List<(BridgeReviewVerdict, String)> get _offered {
    final may = widget.detail?.may;
    return [
      for (final (verdict, label, name) in _verdicts)
        if (may == null ||
            (verdict == BridgeReviewVerdict.comment
                ? may.comment
                : may.verdicts.contains(name)))
          (verdict, label),
    ];
  }

  Future<void> _send(BridgeReviewVerdict verdict) async {
    final body = widget.text.text.trim();
    final pending = _pending;
    final review = pending.isNotEmpty || verdict != BridgeReviewVerdict.comment;
    if (_busy || (body.isEmpty && !review)) return;
    final PullRequestComposer(:state, :git, :number, :place, :onSent) = widget;
    final head = widget.head;
    setState(() => _busy = true);
    await state.reported('Could not send this to #$number', () async {
      if (!review) {
        await git.commentOnPullRequest(number, body);
      } else {
        await git.submitPullRequestReview(
          number,
          verdict,
          body,
          comments: [for (final entry in pending) entry.sent],
          expectedHeadSha: head,
        );
        state.reviewDrafts.set(place, [
          for (final entry in _drafts.value[place] ?? const [])
            if (!pending.any((sent) => identical(sent, entry))) entry,
        ]);
      }
      _sent(body);
      onSent();
      state.notify(
        NoticeLevel.info,
        review ? 'Review submitted.' : 'Comment added.',
      );
    });
    if (mounted) setState(() => _busy = false);
  }

  void _sent(String body) {
    if (mounted && widget.text.text.trim() == body) widget.text.clear();
  }

  Future<void> _commentAnd(
    BridgePullRequestDetail detail,
    String action,
  ) async {
    final body = widget.text.text.trim();
    if (_busy || body.isEmpty) return;
    final PullRequestComposer(:state, :git, :number, :refresh) = widget;
    setState(() => _busy = true);
    final posted = await state.reported(
      'Could not post the comment',
      () => git.commentOnPullRequest(number, body),
    );
    if (posted) {
      _sent(body);
      await runPullRequestActionFor(
        state,
        git,
        detail,
        action,
        refresh: refresh,
      );
    }
    if (mounted) setState(() => _busy = false);
  }

  Widget? _withComment(BridgePullRequestDetail? detail) {
    if (detail == null) return null;
    final open = detail.state == 'open';
    final action = open ? 'close' : 'reopen';
    if ((!open && detail.state != 'closed') ||
        !detail.actions.contains(action)) {
      return null;
    }
    return ActionButton(
      key: ValueKey('$action with comment'),
      label: open ? 'Close with comment' : 'Reopen with comment',
      confirm: open ? 'Confirm close?' : null,
      busy: open ? 'Closing...' : 'Reopening...',
      color: open ? context.ws.danger : null,
      run: (_) => _commentAnd(detail, action),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final pending = _pending;
    final offered = _offered;
    if (offered.isEmpty) return const SizedBox.shrink();
    final verdict = offered.any((option) => option.$1 == _chosen)
        ? _chosen
        : offered.first.$1;
    final plain =
        pending.isEmpty &&
        verdict == BridgeReviewVerdict.comment &&
        widget.text.text.trim().isNotEmpty;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          TextField(
            key: const Key('pull request composer'),
            controller: widget.text,
            focusNode: widget.focus,
            minLines: 1,
            maxLines: 4,
            style: compactStyle(ws.text),
            decoration: InputDecoration.collapsed(
              hintText: pending.isEmpty
                  ? 'Leave a comment…'
                  : 'Summarize your review or add line comments',
              hintStyle: TextStyle(color: ws.textMuted),
            ),
          ),
          Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: offered.length < 2
                    ? const SizedBox.shrink()
                    : Segments<BridgeReviewVerdict>(
                        dense: true,
                        wrap: true,
                        options: offered,
                        selected: verdict,
                        onSelect: (verdict) =>
                            setState(() => _chosen = verdict),
                      ),
              ),
              if (pending.isNotEmpty)
                LiquidIconButton(
                  icon: LucideIcons.trash,
                  tooltip: 'Discard pending line comments',
                  onPressed: () =>
                      widget.state.reviewDrafts.set(widget.place, const []),
                ),
              if (plain) ?_withComment(widget.detail),
              PrimaryButton(
                label: pending.isEmpty
                    ? 'Send'
                    : 'Submit review (${pending.length})',
                onPressed: () => _send(verdict),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
