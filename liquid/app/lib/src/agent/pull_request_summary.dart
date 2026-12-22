import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'armed_action.dart';
import 'pull_request_actions.dart';
import 'pull_request_checks.dart';
import 'pull_request_edit.dart';
import 'pull_request_people.dart';
import 'pull_request_review.dart';
import 'reactions.dart';

class PullRequestSummary extends StatelessWidget {
  const PullRequestSummary({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    required this.edit,
    required this.activity,
    required this.onChanged,
    required this.onReacted,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final PullRequestEdit edit;
  final BridgePullRequestActivity? activity;
  final Future<void> Function() onChanged;
  final Future<void> Function() onReacted;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final may = detail.may;
    return SingleChildScrollView(
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          PullRequestPeople(
            state: state,
            git: git,
            detail: detail,
            activity: activity,
            onChanged: onChanged,
          ),
          PullRequestText(
            state: state,
            edit: edit,
            text: detail.rawBody ?? detail.body,
            canEdit: may.edit,
            multiline: true,
            fieldLabel: 'Pull request description',
            failure: 'Could not save the description',
            write: (text) => git.updatePullRequest(
              detail.number,
              BridgePullRequestEdit(body: text),
            ),
            onSaved: onChanged,
            shown: detail.body.trim().isEmpty
                ? Text(
                    'No description provided.',
                    style: muted.copyWith(fontStyle: FontStyle.italic),
                  )
                : MarkdownView(text: detail.body, chat: true),
          ),
          ReactionBar(
            reactions: activity?.reactions ?? const [],
            canReact: may.react && activity != null,
            onReact: (content, reacted) => reactToPullRequest(
              state,
              git,
              detail.number,
              null,
              content,
              reacted,
              onReacted,
            ),
          ),
          if (detail.checksState != 'none')
            Text(
              rollupLabel(detail.checksState),
              style: compactStyle(ws.text, WsMetrics.fwMedium),
            ),
          if (detail.checksSummary.isNotEmpty)
            Text(detail.checksSummary, style: muted),
          if (detail.state == 'open' &&
              may.workflowApprovals > 0 &&
              detail.actions.contains('approve-workflows'))
            Align(
              alignment: Alignment.centerLeft,
              child: ActionButton(
                key: const Key('approve workflows'),
                icon: LucideIcons.play,
                label: 'Approve workflows to run',
                confirm: 'Confirm approve?',
                busy: 'Approving...',
                run: (_) => runPullRequestActionFor(
                  state,
                  git,
                  detail,
                  'approve-workflows',
                  refresh: onChanged,
                ),
              ),
            ),
          for (final check in detail.checks)
            PullRequestCheckRow(state: state, check: check),
        ],
      ),
    );
  }
}
