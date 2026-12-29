import 'dart:async';

import 'package:flutter/material.dart';

import '../comment_field.dart';
import '../controls.dart';
import '../listening.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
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
  (ReviewVerdict.comment, 'Comment', 'comment'),
  (ReviewVerdict.approve, 'Approve', 'approve'),
  (ReviewVerdict.requestChanges, 'Request changes', 'request-changes'),
];

class const PullRequestComposer({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  required final int number,
  required final PullRequestPlace place,
  required final TextEditingController text,
  required final FocusNode focus,
  required final BridgePullRequestDetail? detail,
  required final String? head,
  required final VoidCallback onSent,
  required final Future<void> Function() refresh,
}) extends StatefulWidget {
  @override
  State<PullRequestComposer> createState() => _PullRequestComposerState();
}

class _PullRequestComposerState()
    extends State<PullRequestComposer>
    with Listening {
  var _chosen = ReviewVerdict.comment;
  var _busy = false;

  late final _drafts = widget.state.reviewDrafts;

  @override
  void initState() {
    super.initState();
    listen(_drafts, () => setState(() {}));
  }

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.place] ?? const [];

  List<(ReviewVerdict, String)> get _offered {
    final may = widget.detail?.may;
    return [
      for (final (verdict, label, name) in _verdicts)
        if (may == null ||
            (verdict == ReviewVerdict.comment
                ? may.comment
                : may.verdicts.contains(name)))
          (verdict, label),
    ];
  }

  Future<bool> _send(ReviewVerdict verdict, String body) async {
    final pending = _pending;
    final review = pending.isNotEmpty || verdict != .comment;
    if (_busy) return false;
    final PullRequestComposer(:state, :git, :number, :place, :onSent) = widget;
    final head = widget.head;
    setState(() => _busy = true);
    final sent = await state.reported(
      'Could not send this to #$number',
      () async {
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
        onSent();
        state.notify(.info, review ? 'Review submitted.' : 'Comment added.');
      },
    );
    if (mounted) setState(() => _busy = false);
    return sent;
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
      if (mounted && widget.text.text.trim() == body) widget.text.clear();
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
    final review = pending.isNotEmpty || verdict != .comment;
    return Container(
      padding: const .all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: CommentField(
        fieldKey: const Key('pull request composer'),
        text: widget.text,
        focusNode: widget.focus,
        hint: pending.isEmpty
            ? 'Leave a comment…'
            : 'Summarize your review or add line comments',
        send: pending.isEmpty ? 'Send' : 'Submit review (${pending.length})',
        sendsEmpty: review,
        onSend: (body) => _send(verdict, body),
        layout: (text, field, send) => Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space2,
          children: [
            field,
            Row(
              spacing: WsMetrics.space2,
              children: [
                Expanded(
                  child: offered.length < 2
                      ? const SizedBox.shrink()
                      : Segments<ReviewVerdict>(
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
                if (!review && text.text.trim().isNotEmpty)
                  ?_withComment(widget.detail),
                send,
              ],
            ),
          ],
        ),
      ),
    );
  }
}
