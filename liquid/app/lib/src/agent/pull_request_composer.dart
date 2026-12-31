import 'dart:async';

import 'package:flutter/material.dart';

import '../comment_field.dart';
import '../controls.dart';
import '../format.dart';
import '../owns.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../waits.dart';
import 'armed_action.dart';
import 'failures.dart';
import 'pull_request_actions.dart';
import 'pull_request_code.dart';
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
  required final List<BridgePullRequestFile>? files,
  required final VoidCallback onSent,
  required final Future<void> Function() refresh,
}) extends StatefulWidget {
  @override
  State<PullRequestComposer> createState() => _PullRequestComposerState();
}

class _PullRequestComposerState()
    extends State<PullRequestComposer>
    with Waits, Owns {
  var _chosen = ReviewVerdict.comment;

  late final _drafts = widget.state.reviewDrafts;

  @override
  void initState() {
    super.initState();
    _place();
    listen(_drafts, () => setState(_place));
  }

  @override
  void didUpdateWidget(PullRequestComposer old) {
    super.didUpdateWidget(old);
    if (!identical(old.files, widget.files)) _place();
  }

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.place] ?? const [];

  var _placed = const <({PendingLineComment entry, BridgeLineComment sent})>[];

  void _place() => _placed = [
    for (final entry in _pending)
      if (placedIn(entry, widget.files ?? const []) case final placed?)
        (entry: entry, sent: placed.sent),
  ];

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
    final placed = _placed;
    final review = placed.isNotEmpty || verdict != .comment;
    if (waiting || (widget.files == null && _pending.isNotEmpty)) return false;
    final PullRequestComposer(:state, :git, :number, :place, :text, :onSent) =
        widget;
    final head = widget.head;
    var sent = false;
    await waitFor(
      () async => sent = await state.reported(
        'Could not send this to #$number',
        () async {
          if (!review) {
            await git.commentOnPullRequest(number, body);
          } else {
            await git.submitPullRequestReview(
              number,
              verdict,
              body,
              comments: [for (final (entry: _, :sent) in placed) sent],
              expectedHeadSha: head,
            );
            state.reviewDrafts.set(place, [
              for (final entry in _drafts.value[place] ?? const [])
                if (!placed.any((sent) => identical(sent.entry, entry))) entry,
            ]);
          }
          onSent();
          state.notify(.info, review ? 'Review submitted.' : 'Comment added.');
        },
      ),
    );
    if (sent && mounted) {
      setState(() => _chosen = .comment);
    } else if (sent && text.text.trim() == body) {
      text.clear();
    }
    return sent;
  }

  Future<void> _commentAnd(
    BridgePullRequestDetail detail,
    String action,
  ) async {
    final body = widget.text.text.trim();
    if (body.isEmpty) return;
    final PullRequestComposer(:state, :git, :number, :text, :refresh) = widget;
    await waitFor(() async {
      final posted = await state.reported(
        'Could not post the comment',
        () => git.commentOnPullRequest(number, body),
      );
      if (!posted) return;
      if (text.text.trim() == body) text.clear();
      await runPullRequestActionFor(
        state,
        git,
        detail,
        action,
        refresh: refresh,
      );
    });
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
    final placed = _placed.length;
    final kept = pending.length - placed;
    final review = placed > 0 || verdict != .comment;
    return Container(
      padding: const .all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: CommentField(
        fieldKey: const Key('pull request composer'),
        text: widget.text,
        focusNode: widget.focus,
        hint: placed == 0
            ? 'Leave a comment…'
            : 'Summarize your review or add line comments',
        send: placed == 0 ? 'Send' : 'Submit review ($placed)',
        sendsEmpty: review,
        onSend: (body) => _send(verdict, body),
        layout: (text, field, send) => Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space2,
          children: [
            if (kept > 0)
              WarningNotice(
                widget.files == null
                    ? 'You can send once the diff of your line comments is read.'
                    : '${plural(kept, 'pending line comment')} will not be '
                          'sent: the line changed or is not on this diff. See '
                          'the end of Code.',
              ),
            field,
            Row(
              spacing: WsMetrics.space2,
              children: [
                Expanded(
                  child: offered.length < 2
                      ? const SizedBox.shrink()
                      : Segments<ReviewVerdict>(
                          dense: true,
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
