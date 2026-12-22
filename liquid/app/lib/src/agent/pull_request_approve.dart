import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'armed_action.dart';
import 'failures.dart';
import 'pull_request_review.dart';

class PullRequestApprove extends StatefulWidget {
  const PullRequestApprove({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    required this.activity,
    required this.head,
    required this.drafting,
    required this.onFinish,
    required this.refresh,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final BridgePullRequestActivity? activity;
  final String? head;
  final bool drafting;
  final VoidCallback onFinish;
  final Future<void> Function() refresh;

  @override
  State<PullRequestApprove> createState() => _PullRequestApproveState();
}

class _PullRequestApproveState extends State<PullRequestApprove> {
  ({String? head, BridgePullRequestActivity? read})? _approved;

  Future<void> _approve(String? head) async {
    final PullRequestApprove(:state, :git, :detail, :refresh) = widget;
    final sent = await state.reported(
      'The review could not be submitted',
      () async {
        await git.submitPullRequestReview(
          detail.number,
          BridgeReviewVerdict.approve,
          '',
          expectedHeadSha: head,
        );
        state.notify(NoticeLevel.info, 'Review submitted');
      },
    );
    if (sent && mounted) {
      setState(() => _approved = (head: head, read: widget.activity));
    }
    await refresh();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = widget.detail;
    final review = viewerReview(detail, widget.activity);
    if (review == null) return const SizedBox.shrink();
    if (widget.drafting) {
      return SecondaryButton(
        icon: LucideIcons.messagesSquare,
        label: 'Finish review',
        onPressed: widget.onFinish,
      );
    }
    final held = _approved;
    final approved =
        review == ViewerReview.approved ||
        held != null &&
            held.head == widget.head &&
            identical(held.read, widget.activity);
    final note = detail.may.approvalAdvisory ? approvalNote : null;
    if (approved) {
      final badge = Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        decoration: roundedBox(ws.subtle),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Icon(LucideIcons.check, size: 14, color: ws.success),
            Text('You approved', style: smallStyle(ws.text)),
          ],
        ),
      );
      return note == null ? badge : Tooltip(message: note, child: badge);
    }
    return ActionButton(
      key: const Key('approve'),
      icon: LucideIcons.check,
      label: 'Approve',
      confirm: 'Confirm approve?',
      busy: 'Approving...',
      tooltip: note,
      head: widget.head,
      run: _approve,
    );
  }
}
