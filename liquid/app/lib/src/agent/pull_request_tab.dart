import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'pull_request_checks.dart';
import 'session_menus.dart';

class PullRequestTab extends StatelessWidget {
  const PullRequestTab({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.git,
    builder: (context, git, _) => ValueListenableBuilder<BridgeGitStatus?>(
      valueListenable: git.status,
      builder: (context, status, _) {
        final pr = status?.pullRequest;
        if (pr == null) {
          return const _Notice('This thread’s branch has no pull request yet.');
        }
        return ValueListenableBuilder<BridgePullRequestDetail?>(
          valueListenable: git.pullRequest,
          builder: (context, detail, _) =>
              PullRequestView(state: state, pr: pr, detail: detail),
        );
      },
    ),
  );
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

class PullRequestView extends StatelessWidget {
  const PullRequestView({
    super.key,
    required this.state,
    required this.pr,
    required this.detail,
  });

  final SessionState state;
  final BridgeBranchPullRequest pr;
  final BridgePullRequestDetail? detail;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = this.detail;
    final presentation = pullRequestPresentation(
      detail?.state ?? pr.state,
      detail?.draft ?? pr.draft,
      ws,
    );
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final numbers = monoStyle(context)
        .copyWith(fontSize: WsMetrics.fsSmall, fontWeight: WsMetrics.fwRegular);
    return SingleChildScrollView(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: WsMetrics.space2,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Icon(
                  presentation.icon,
                  size: 16,
                  color: presentation.tone,
                ),
              ),
              Expanded(
                child: Text(
                  detail?.title ?? pr.title,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
              ),
              LiquidIconButton(
                icon: LucideIcons.externalLink,
                tooltip: 'Open in browser',
                onPressed: () => unawaited(openInBrowser(state, pr.url)),
              ),
            ],
          ),
          Row(
            spacing: WsMetrics.space2,
            children: [
              Text('#${pr.number}', style: muted),
              Text(presentation.label, style: muted),
              if (detail case final detail?) ...[
                Text(detail.base, style: numbers),
                Icon(LucideIcons.arrowLeft, size: 14, color: ws.textMuted),
                Text(detail.head, style: numbers),
              ],
            ],
          ),
          if (detail case final detail?) ...[
            Row(
              spacing: WsMetrics.space2,
              children: [
                Text(
                  '${detail.files} '
                  '${detail.files == 1 ? 'changed file' : 'changed files'}',
                  style: muted,
                ),
                Text(
                  '+${detail.added}',
                  style: numbers.copyWith(
                    color: detail.added > 0 ? ws.success : ws.textMuted,
                  ),
                ),
                Text(
                  '−${detail.removed}',
                  style: numbers.copyWith(
                    color: detail.removed > 0 ? ws.danger : ws.textMuted,
                  ),
                ),
              ],
            ),
            if (detail.body.trim().isEmpty)
              Text(
                'No description provided.',
                style: muted.copyWith(fontStyle: FontStyle.italic),
              )
            else
              MarkdownView(text: detail.body, chat: true),
            if (detail.checksState != 'none')
              Text(
                rollupLabel(detail.checksState),
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
            if (detail.checksSummary.isNotEmpty)
              Text(detail.checksSummary, style: muted),
            for (final check in detail.checks)
              PullRequestCheckRow(state: state, check: check),
          ] else
            Text('Loading…', style: muted),
        ],
      ),
    );
  }
}
