import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../listening.dart';
import '../pasted_keys/key_pastes.dart';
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
    final review = pending.isNotEmpty || verdict != .comment;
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
      state.notify(.info, review ? 'Review submitted.' : 'Comment added.');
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
    final empty =
        pending.isEmpty &&
        verdict == BridgeReviewVerdict.comment &&
        widget.text.text.trim().isEmpty;
    void send() => unawaited(_send(verdict));
    return Container(
      padding: const .all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          CallbackShortcuts(
            bindings: {
              const SingleActivator(.enter, meta: true): send,
              const SingleActivator(.enter, control: true): send,
            },
            child: WithoutKeys(
              builder: (keys) => TextField(
                key: const Key('pull request composer'),
                inputFormatters: [keys],
                contextMenuBuilder: keys.menu,
                controller: widget.text,
                focusNode: widget.focus,
                minLines: 1,
                maxLines: 4,
                style: compactStyle(ws.text),
                decoration: .collapsed(
                  hintText: pending.isEmpty
                      ? 'Leave a comment…'
                      : 'Summarize your review or add line comments',
                  hintStyle: TextStyle(color: ws.textMuted),
                ),
              ),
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
                onPressed: empty ? null : send,
                disabledReason: 'Write something first',
              ),
            ],
          ),
        ],
      ),
    );
  }
}
