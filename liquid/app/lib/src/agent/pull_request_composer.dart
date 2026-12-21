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
import 'failures.dart';

class PullRequestComposer extends StatefulWidget {
  const PullRequestComposer({
    super.key,
    required this.state,
    required this.git,
    required this.number,
    required this.place,
    required this.onSent,
  });

  final SessionState state;
  final GitBackend git;
  final int number;
  final PullRequestPlace place;
  final VoidCallback onSent;

  @override
  State<PullRequestComposer> createState() => _PullRequestComposerState();
}

class _PullRequestComposerState extends State<PullRequestComposer>
    with Listening {
  final _text = TextEditingController();
  var _verdict = BridgeReviewVerdict.comment;
  var _busy = false;

  late final _drafts = widget.state.reviewDrafts;

  @override
  void initState() {
    super.initState();
    listen(_drafts, () => setState(() {}));
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.place] ?? const [];

  Future<void> _send() async {
    final body = _text.text.trim();
    final pending = _pending;
    final review =
        pending.isNotEmpty || _verdict != BridgeReviewVerdict.comment;
    if (_busy || (body.isEmpty && !review)) return;
    final PullRequestComposer(:state, :git, :number, :place, :onSent) = widget;
    setState(() => _busy = true);
    await state.reported('Could not send this to #$number', () async {
      if (!review) {
        await git.commentOnPullRequest(number, body);
      } else {
        await git.submitPullRequestReview(
          number,
          _verdict,
          body,
          comments: [for (final entry in pending) entry.sent],
        );
        state.reviewDrafts.set(place, [
          for (final entry in _drafts.value[place] ?? const [])
            if (!pending.any((sent) => identical(sent, entry))) entry,
        ]);
      }
      if (mounted && _text.text.trim() == body) _text.clear();
      onSent();
      state.notify(
        NoticeLevel.info,
        review ? 'Review submitted.' : 'Comment added.',
      );
    });
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final pending = _pending;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          TextField(
            key: const Key('pull request composer'),
            controller: _text,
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
                child: Segments<BridgeReviewVerdict>(
                  dense: true,
                  options: const [
                    (BridgeReviewVerdict.comment, 'Comment'),
                    (BridgeReviewVerdict.approve, 'Approve'),
                    (BridgeReviewVerdict.requestChanges, 'Request changes'),
                  ],
                  selected: _verdict,
                  onSelect: (verdict) => setState(() => _verdict = verdict),
                ),
              ),
              if (pending.isNotEmpty)
                LiquidIconButton(
                  icon: LucideIcons.trash,
                  tooltip: 'Discard pending line comments',
                  onPressed: () =>
                      widget.state.reviewDrafts.set(widget.place, const []),
                ),
              PrimaryButton(
                label: pending.isEmpty
                    ? 'Send'
                    : 'Submit review (${pending.length})',
                onPressed: _send,
              ),
            ],
          ),
        ],
      ),
    );
  }
}
