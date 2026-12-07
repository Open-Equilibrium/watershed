import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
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

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final body = _text.text.trim();
    if (_busy || (body.isEmpty && _verdict == BridgeReviewVerdict.comment)) {
      return;
    }
    final backend = widget.state.git.value.backend;
    setState(() => _busy = true);
    try {
      if (_verdict == BridgeReviewVerdict.comment) {
        await backend.commentOnPullRequest(widget.number, body);
      } else {
        await backend.submitPullRequestReview(widget.number, _verdict, body);
      }
      _text.clear();
      widget.onSent();
      widget.state.notify(
        NoticeLevel.info,
        _verdict == BridgeReviewVerdict.comment
            ? 'Comment added.'
            : 'Review submitted.',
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
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(color: ws.subtle),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          TextField(
            controller: _text,
            minLines: 1,
            maxLines: 4,
            style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
            decoration: InputDecoration.collapsed(
              hintText: 'Leave a comment…',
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
              PrimaryButton(label: 'Send', onPressed: _send),
            ],
          ),
        ],
      ),
    );
  }
}
