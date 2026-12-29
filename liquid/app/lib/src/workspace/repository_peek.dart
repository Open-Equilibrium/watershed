import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/failures.dart';
import '../agent/issue_detail.dart';
import '../agent/issue_links.dart';
import '../agent/pull_request_actions.dart' show openLabel;
import '../agent/pull_request_checks.dart';
import '../agent/pull_request_tab.dart';
import '../agent/session_menus.dart';
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../editing/line_field.dart' show textFieldFocused;
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'list_place.dart' show OpenCheckout;
import 'repository_reads.dart';
import 'repository_rows.dart';

RepositoryRow? peekRowOf(RepositoryRow row) => switch (row) {
  PullRequestRow() || IssueRow() => row,
  RemoteBranchRow(:final branch) => switch (branch.pullRequest) {
    final pr? => PullRequestRow(
      pr,
      environment: row.target.environment,
      project: row.target.project,
    ),
    null => null,
  },
};

typedef _Opened = ({RepositoryCheckout checkout, Object detail});

class const RepositoryPeek({
  super.key,
  required final FocusNode focusNode,
  required final SessionState state,
  required final RepositoryRow row,
  required final OpenCheckout checkout,
  final bool expanded = false,
  final VoidCallback? onExpand,
  final String closeLabel = 'Close',
  final bool over = false,
  final DiffSettingsController? diffSettings,
  final VoidCallback? onChanged,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<RepositoryPeek> createState() => _RepositoryPeekState();
}

class _RepositoryPeekState() extends State<RepositoryPeek> {
  late Future<_Opened?> _opened = _open();
  var _reads = 0;
  var _asked = 0;

  String get _what => widget.row is IssueRow ? 'issue' : 'pull request';

  @override
  void initState() {
    super.initState();
    unawaited(widget.state.tryRead(_opened, 'Could not read this $_what'));
  }

  Future<_Opened?> _open() async {
    final checkout = await widget.checkout();
    if (checkout == null) return null;
    final Object detail = switch (widget.row) {
      PullRequestRow(:final summary) => await checkout.git.pullRequest(
        summary.number,
      ),
      IssueRow(:final summary) => await checkout.git.issue(summary.reference),
      RemoteBranchRow() => throw StateError('A branch has no peek.'),
    };
    return (checkout: checkout, detail: detail);
  }

  Future<void> _refresh() async {
    final asked = ++_asked;
    final next = _open();
    try {
      await next;
    } on Object catch (error) {
      if (!mounted || asked != _asked) return;
      widget.state.failed('Could not read this $_what', error);
      return;
    }
    if (!mounted || asked != _asked) return;
    setState(() {
      _opened = next;
      _reads++;
    });
  }

  Future<void> _changed() {
    widget.onChanged?.call();
    return _refresh();
  }

  KeyEventResult _key(KeyEvent event) {
    const close = SingleActivator(.escape);
    if (textFieldFocused || !close.accepts(event, .instance)) {
      return .ignored;
    }
    widget.onClose();
    return .handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: widget.focusNode,
    onKeyEvent: (_, event) => _key(event),
    child: _panel(context),
  );

  Widget _panel(BuildContext context) {
    final ws = context.ws;
    return Container(
      key: const Key('repository peek'),
      decoration: BoxDecoration(
        color: ws.card,
        border: Border(left: BorderSide(color: ws.border)),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          _header(ws),
          Expanded(
            child: FutureBuilder<_Opened?>(
              future: _opened,
              builder: (context, snapshot) {
                if (snapshot.hasError) {
                  return _notice(ws, 'Could not read this $_what.');
                }
                if (!snapshot.hasData && snapshot.connectionState != .done) {
                  return _notice(ws, 'Loading…');
                }
                final opened = snapshot.data;
                if (opened == null) {
                  return _notice(ws, 'No checkout of this repository here.');
                }
                return switch ((widget.row, opened.detail)) {
                  (
                    PullRequestRow(:final summary),
                    BridgePullRequestDetail detail,
                  ) =>
                    PullRequestView(
                      state: widget.state,
                      git: opened.checkout.git,
                      environment: opened.checkout.environment,
                      project: placeOf(opened.checkout),
                      pr: BranchPullRequest(
                        number: summary.number,
                        title: summary.title,
                        url: summary.url,
                        state: summary.state,
                        draft: summary.draft,
                        base: summary.base,
                      ),
                      detail: detail,
                      onRefresh: _changed,
                      diffSettings: widget.diffSettings,
                    ),
                  (IssueRow(), BridgeIssueDetail detail) => IssueDetailView(
                    state: widget.state,
                    git: opened.checkout.git,
                    environment: opened.checkout.environment,
                    detail: detail,
                    reads: _reads,
                    onChanged: () => unawaited(_changed()),
                  ),
                  _ => _notice(ws, 'Could not read this $_what.'),
                };
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _header(WsPalette ws) {
    final (icon, label) = switch (widget.row) {
      PullRequestRow(:final summary) => (
        LucideIcons.gitPullRequest,
        '#${summary.number}',
      ),
      IssueRow(:final summary) => (LucideIcons.circleDot, summary.displayKey),
      RemoteBranchRow() => (LucideIcons.gitBranch, ''),
    };
    return Container(
      key: const Key('peek header'),
      height: 44,
      padding: const .only(left: WsMetrics.space4, right: WsMetrics.space2),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          if (widget.over)
            LiquidIconButton(
              icon: LucideIcons.arrowLeft,
              tooltip: 'Back to the list',
              onPressed: widget.onClose,
            ),
          SmallIcon(icon, ws.textMuted),
          Text(label, style: compactStyle(ws.textMuted)),
          _state(ws),
          const Spacer(),
          if (widget.row is IssueRow) ...[
            FutureBuilder<_Opened?>(
              future: _opened,
              builder: (context, snapshot) => switch (snapshot.data) {
                (:final checkout, detail: final BridgeIssueDetail detail) =>
                  IssueThreadLinks(
                    key: ValueKey((checkout.git, detail.summary.reference)),
                    state: widget.state,
                    git: checkout.git,
                    address: checkout.address,
                    environment: checkout.environment,
                    detail: detail,
                  ),
                _ => const SizedBox.shrink(),
              },
            ),
            LiquidIconButton(
              icon: LucideIcons.refreshCw,
              tooltip: 'Refresh issue',
              onPressed: () => unawaited(_refresh()),
            ),
          ],
          LiquidIconButton(
            icon: LucideIcons.externalLink,
            tooltip: openLabel(widget.row.url),
            onPressed: () => unawaited(openLink(widget.state, widget.row.url)),
          ),
          if (widget.onExpand case final onExpand?)
            LiquidIconButton(
              icon: widget.expanded
                  ? LucideIcons.minimize2
                  : LucideIcons.maximize2,
              tooltip: widget.expanded ? 'Collapse' : 'Expand',
              onPressed: onExpand,
            ),
          if (!widget.over)
            LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: widget.closeLabel,
              onPressed: widget.onClose,
            ),
        ],
      ),
    );
  }

  Widget _state(WsPalette ws) {
    final row = widget.row;
    if (row case IssueRow(:final summary)) {
      return Text(summary.stateName, style: compactStyle(ws.textMuted));
    }
    if (row case PullRequestRow(:final summary)) {
      final presentation = pullRequestPresentation(
        summary.state,
        summary.draft,
        ws,
      );
      return Row(
        spacing: WsMetrics.space1,
        children: [
          SmallIcon(presentation.icon, presentation.tone),
          Text(presentation.label, style: compactStyle(presentation.tone)),
        ],
      );
    }
    return const SizedBox.shrink();
  }

  Widget _notice(WsPalette ws, String text) => Center(
    child: Padding(
      padding: const .all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: ws.textMuted)),
    ),
  );
}
