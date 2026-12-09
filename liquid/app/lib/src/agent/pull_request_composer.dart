import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class PullRequestComposer extends StatefulWidget {
  const PullRequestComposer({
    super.key,
    required this.state,
    required this.number,
    required this.onSent,
  });

  final SessionState state;
  final int number;
  final VoidCallback onSent;

  @override
  State<PullRequestComposer> createState() => _PullRequestComposerState();
}

class _PullRequestComposerState extends State<PullRequestComposer> {
  final _text = TextEditingController();
  var _verdict = BridgeReviewVerdict.comment;
  var _busy = false;

  late final _drafts = widget.state.git.value.reviewDrafts;

  @override
  void initState() {
    super.initState();
    _drafts.addListener(_redraw);
  }

  void _redraw() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _drafts.removeListener(_redraw);
    _text.dispose();
    super.dispose();
  }

  List<PendingLineComment> get _pending =>
      widget.state.git.value.reviewDrafts.value[widget.number] ?? const [];

  Future<void> _send() async {
    final body = _text.text.trim();
    final pending = _pending;
    final review =
        pending.isNotEmpty || _verdict != BridgeReviewVerdict.comment;
    if (_busy || (body.isEmpty && !review)) return;
    final git = widget.state.git.value;
    setState(() => _busy = true);
    try {
      if (!review) {
        await git.backend.commentOnPullRequest(widget.number, body);
      } else {
        await git.backend.submitPullRequestReview(
          widget.number,
          _verdict,
          body,
          comments: [for (final entry in pending) entry.sent],
        );
        git.setReviewDrafts(widget.number, const []);
      }
      _text.clear();
      widget.onSent();
      widget.state.notify(
        NoticeLevel.info,
        review ? 'Review submitted.' : 'Comment added.',
      );
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not send this to #${widget.number}. $error',
      );
    }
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
            style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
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
                  onPressed: () => widget.state.git.value.setReviewDrafts(
                    widget.number,
                    const [],
                  ),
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
