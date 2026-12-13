import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_menus.dart';

const closeConfirmWindow = Duration(seconds: 3);

String _capital(String text) =>
    text.isEmpty ? text : '${text[0].toUpperCase()}${text.substring(1)}';

String pullRequestActionDone(String action, String singular) =>
    switch (action) {
      'merge' => 'Merge requested',
      'ready' => 'Marked ready for review',
      'draft' => 'Converted to draft',
      'close' => '${_capital(singular)} closed',
      'reopen' => '${_capital(singular)} reopened',
      'update-branch' => 'Branch updated with the base branch',
      'delete-branch' => 'Branch deleted',
      _ => 'Done',
    };

String pullRequestActionFailed(String action, String singular) =>
    switch (action) {
      'merge' => 'Could not merge this $singular',
      'ready' => 'Could not mark this ready for review',
      'draft' => 'Could not convert this to a draft',
      'close' => 'Could not close this $singular',
      'reopen' => 'Could not reopen this $singular',
      'update-branch' => 'Could not update this branch',
      'delete-branch' => 'Could not delete this branch',
      _ => 'Could not do this',
    };

Terminology _terms(SessionState state) {
  final status = state.git.value.status.value;
  return status == null
      ? (singular: 'pull request', short: 'PR')
      : terminologyFor(status);
}

Future<void> runPullRequestActionFor(
  SessionState state,
  BridgePullRequestDetail detail,
  String action, {
  required Future<void> Function() refresh,
  String? mergeMethod,
  String? updateMethod,
}) async {
  final git = state.git.value;
  final singular = _terms(state).singular;
  try {
    await git.backend.runPullRequestAction(
      detail.number,
      action,
      mergeMethod: mergeMethod,
      updateMethod: updateMethod,
    );
    state.notify(NoticeLevel.info, pullRequestActionDone(action, singular));
  } on Object catch (error) {
    state.notify(
      NoticeLevel.error,
      '${pullRequestActionFailed(action, singular)}. $error',
    );
  }
  await refresh();
}

String _host(String url) {
  final host = Uri.tryParse(url)?.host ?? '';
  if (host == 'github.com') return 'Open on GitHub';
  if (host.contains('gitlab')) return 'Open on GitLab';
  return 'Open in browser';
}

String _repository(String url) {
  final segments = Uri.tryParse(url)?.pathSegments ?? const [];
  return segments.length >= 2 ? '${segments[0]}/${segments[1]}' : url;
}

class PullRequestMoreMenu extends StatefulWidget {
  const PullRequestMoreMenu({
    super.key,
    required this.state,
    required this.detail,
    required this.refresh,
  });

  final SessionState state;
  final BridgePullRequestDetail detail;
  final Future<void> Function() refresh;

  @override
  State<PullRequestMoreMenu> createState() => _PullRequestMoreMenuState();
}

class _PullRequestMoreMenuState extends State<PullRequestMoreMenu> {
  final _closeArmed = ValueNotifier(false);
  Timer? _disarm;

  @override
  void dispose() {
    _disarm?.cancel();
    _closeArmed.dispose();
    super.dispose();
  }

  void _arm() {
    _closeArmed.value = true;
    _disarm?.cancel();
    _disarm = Timer(closeConfirmWindow, _release);
  }

  void _release() {
    _disarm?.cancel();
    if (mounted) _closeArmed.value = false;
  }

  bool _can(String action) => widget.detail.actions.contains(action);

  Future<void> _run(String action) => runPullRequestActionFor(
    widget.state,
    widget.detail,
    action,
    refresh: widget.refresh,
  );

  Future<void> _copy(String text, String what) async {
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } on Object catch (error) {
      widget.state.notify(NoticeLevel.error, 'Failed to copy $what. $error');
    }
  }

  Future<void> _deleteBranch() async {
    final detail = widget.detail;
    final delete = await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Delete branch ${detail.head}?',
        action: 'Delete branch',
        children: [
          Text(
            'This deletes ${detail.head} from ${_repository(detail.url)}. '
            'Local branches and worktrees are not changed.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (delete == true && mounted) await _run('delete-branch');
  }

  @override
  Widget build(BuildContext context) {
    final detail = widget.detail;
    final terms = _terms(widget.state);
    final open = detail.state == 'open';
    final draftToggle =
        open &&
        _can(detail.draft ? 'ready' : 'draft') &&
        !(detail.draft && detail.action == 'ready');
    return MenuButton<VoidCallback>(
      key: const Key('pull request menu'),
      icon: LucideIcons.ellipsis,
      tooltip: 'More',
      semanticsLabel: 'More ${terms.singular} actions',
      end: true,
      width: 240,
      listenable: _closeArmed,
      onClose: _release,
      onSelected: (run) => run(),
      entries: (choose) => [
        MenuRow(
          label: 'Refresh',
          icon: LucideIcons.refreshCw,
          onTap: () => choose(() => unawaited(widget.refresh())),
        ),
        if (draftToggle) ...[
          MenuRow(
            label: detail.draft ? 'Ready for review' : 'Convert to draft',
            icon: detail.draft
                ? LucideIcons.gitPullRequest
                : LucideIcons.gitPullRequestDraft,
            onTap: () =>
                choose(() => unawaited(_run(detail.draft ? 'ready' : 'draft'))),
          ),
        ],
        const MenuDivider(),
        MenuRow(
          label: _host(detail.url),
          icon: LucideIcons.arrowUpRight,
          onTap: () =>
              choose(() => unawaited(openInBrowser(widget.state, detail.url))),
        ),
        MenuRow(
          label: 'Copy link',
          icon: LucideIcons.link,
          onTap: () =>
              choose(() => unawaited(_copy(detail.url, '${terms.short} link'))),
        ),
        MenuRow(
          label: 'Copy ${terms.short} number',
          icon: LucideIcons.copy,
          onTap: () => choose(
            () =>
                unawaited(_copy('#${detail.number}', '${terms.short} number')),
          ),
        ),
        if (open && _can('close')) ...[
          const MenuDivider(),
          MenuRow(
            label: _closeArmed.value
                ? 'Confirm close?'
                : 'Close ${terms.singular}',
            icon: LucideIcons.gitPullRequestClosed,
            danger: _closeArmed.value,
            onTap: () {
              if (!_closeArmed.value) {
                _arm();
                return;
              }
              choose(() => unawaited(_run('close')));
            },
          ),
        ] else if (detail.state == 'closed' && _can('reopen')) ...[
          const MenuDivider(),
          MenuRow(
            label: 'Reopen ${terms.singular}',
            icon: LucideIcons.gitPullRequest,
            onTap: () => choose(() => unawaited(_run('reopen'))),
          ),
        ],
        if (!open && _can('delete-branch')) ...[
          const MenuDivider(),
          MenuRow(
            label: 'Delete branch',
            detail: detail.head,
            icon: LucideIcons.trash,
            danger: true,
            onTap: () => choose(() => unawaited(_deleteBranch())),
          ),
        ],
      ],
    );
  }
}

class PullRequestBehind extends StatelessWidget {
  const PullRequestBehind({
    super.key,
    required this.state,
    required this.detail,
    required this.refresh,
  });

  final SessionState state;
  final BridgePullRequestDetail detail;
  final Future<void> Function() refresh;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final behind = detail.behindBy;
    final commits = behind == null
        ? ''
        : ' by $behind ${behind == 1 ? 'commit' : 'commits'}';
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return MenuButton<String>(
      key: const Key('pull request behind'),
      icon: LucideIcons.triangleAlert,
      tooltip: 'This branch is out-of-date with ${detail.base}',
      width: 280,
      onSelected: (method) => unawaited(
        runPullRequestActionFor(
          state,
          detail,
          'update-branch',
          updateMethod: method,
          refresh: refresh,
        ),
      ),
      entries: (choose) => [
        MenuWidget(
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space2,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space1,
              children: [
                Text(
                  'This branch is out-of-date with ${detail.base}$commits.',
                  style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.text),
                ),
                Text('Changes can be cleanly merged.', style: muted),
              ],
            ),
          ),
        ),
        for (final method in detail.updateMethods)
          MenuRow(
            label: method == 'rebase' ? 'Update with rebase' : 'Update branch',
            onTap: () => choose(method),
          ),
      ],
    );
  }
}
