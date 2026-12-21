import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/issue_detail.dart';
import '../agent/pull_request_checks.dart';
import '../agent/pull_request_tab.dart';
import '../agent/session_menus.dart';
import '../controls.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_rows.dart';

RepositoryRow? peekRowOf(RepositoryRow row) => switch (row) {
  PullRequestRow() || IssueRow() => row,
  RemoteBranchRow(:final branch) => switch (branch.pullRequest) {
    final pr? => PullRequestRow(pr),
    null => null,
  },
};

typedef _Opened = ({RepositoryCheckout checkout, Object detail});

class RepositoryPeek extends StatefulWidget {
  const RepositoryPeek({
    super.key,
    required this.focusNode,
    required this.state,
    required this.row,
    required this.checkout,
    required this.expanded,
    required this.onExpand,
    required this.onClose,
  });

  final FocusNode focusNode;
  final SessionState state;
  final RepositoryRow row;
  final Future<RepositoryCheckout?> checkout;
  final bool expanded;
  final VoidCallback onExpand;
  final VoidCallback onClose;

  @override
  State<RepositoryPeek> createState() => _RepositoryPeekState();
}

class _RepositoryPeekState extends State<RepositoryPeek> {
  late Future<_Opened?> _opened = _open();
  var _reads = 0;
  var _asked = 0;

  Future<_Opened?> _open() async {
    final checkout = await widget.checkout;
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
      final what = widget.row is IssueRow ? 'issue' : 'pull request';
      widget.state.notify(
        NoticeLevel.error,
        'Could not read this $what. $error',
      );
      return;
    }
    if (!mounted || asked != _asked) return;
    setState(() {
      _opened = next;
      _reads++;
    });
  }

  KeyEventResult _key(KeyEvent event) {
    const close = SingleActivator(LogicalKeyboardKey.escape);
    final typing =
        FocusManager.instance.primaryFocus?.context
            ?.findAncestorWidgetOfExactType<EditableText>() !=
        null;
    if (typing || !close.accepts(event, HardwareKeyboard.instance)) {
      return KeyEventResult.ignored;
    }
    widget.onClose();
    return KeyEventResult.handled;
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
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _header(ws),
          Expanded(
            child: FutureBuilder<_Opened?>(
              future: _opened,
              builder: (context, snapshot) {
                if (snapshot.hasError) return _notice(ws, 'Could not read it.');
                if (!snapshot.hasData &&
                    snapshot.connectionState != ConnectionState.done) {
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
                      environment: widget.state.environmentOf(
                        opened.checkout.address,
                      ),
                      project: (
                        address: opened.checkout.address,
                        root: opened.checkout.root,
                      ),
                      pr: BridgeBranchPullRequest(
                        number: summary.number,
                        title: summary.title,
                        url: summary.url,
                        state: summary.state,
                        draft: summary.draft,
                        base: summary.base,
                      ),
                      detail: detail,
                      onRefresh: _refresh,
                    ),
                  (IssueRow(), BridgeIssueDetail detail) => IssueDetailView(
                    state: widget.state,
                    git: opened.checkout.git,
                    environment: widget.state.environmentOf(
                      opened.checkout.address,
                    ),
                    detail: detail,
                    reads: _reads,
                    onChanged: () => unawaited(_refresh()),
                  ),
                  _ => _notice(ws, 'Could not read it.'),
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
      padding: const EdgeInsets.only(
        left: WsMetrics.space4,
        right: WsMetrics.space2,
      ),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(icon, size: WsMetrics.iconSm, color: ws.textMuted),
          Text(
            label,
            style: TextStyle(
              color: ws.textMuted,
              fontSize: WsMetrics.fsCompact,
            ),
          ),
          _state(ws),
          const Spacer(),
          LiquidIconButton(
            icon: LucideIcons.externalLink,
            tooltip: 'Open on GitHub',
            onPressed: () =>
                unawaited(openInBrowser(widget.state, widget.row.url)),
          ),
          LiquidIconButton(
            icon: widget.expanded
                ? LucideIcons.minimize2
                : LucideIcons.maximize2,
            tooltip: widget.expanded ? 'Collapse' : 'Expand',
            onPressed: widget.onExpand,
          ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }

  Widget _state(WsPalette ws) {
    final row = widget.row;
    if (row case IssueRow(:final summary)) {
      return Text(
        summary.stateName,
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact),
      );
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
          Icon(
            presentation.icon,
            size: WsMetrics.iconSm,
            color: presentation.tone,
          ),
          Text(
            presentation.label,
            style: TextStyle(
              color: presentation.tone,
              fontSize: WsMetrics.fsCompact,
            ),
          ),
        ],
      );
    }
    return const SizedBox.shrink();
  }

  Widget _notice(WsPalette ws, String text) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: ws.textMuted)),
    ),
  );
}
