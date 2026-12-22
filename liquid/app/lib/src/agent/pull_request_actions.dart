import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'armed_action.dart';
import 'chat_settings.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import 'pull_request_prompts.dart';
import 'pull_request_review.dart';
import 'session_menus.dart';

const mergeMethodLabels = {
  'merge': 'Merge',
  'squash': 'Squash and merge',
  'rebase': 'Rebase and merge',
  'fast-forward': 'Fast-forward merge',
};

String autoMergeLabel(String? method) => switch (mergeMethodLabels[method]) {
  final label? => 'Auto-merge (${label.toLowerCase()})',
  null => 'Auto-merge',
};

String? pullRequestPrimary(BridgePullRequestDetail detail) {
  bool can(String action) => detail.actions.contains(action);
  if (detail.state != 'open') return null;
  if (detail.conflicting) return 'resolve';
  if (detail.draft) return can('ready') ? 'ready' : null;
  if (detail.autoMerge == true) return 'auto-merge-armed';
  if (detail.mergeMethods.isEmpty) return null;
  final checks = detail.checksState;
  if (detail.autoMerge == false &&
      checks != 'none' &&
      checks != 'passing' &&
      can('enable-auto-merge')) {
    return 'enable-auto-merge';
  }
  return can('merge') ? 'merge' : null;
}

class MergeMethodPicks extends ValueNotifier<Map<String, String>> {
  MergeMethodPicks() : super(const {});

  ChatSettingsController? kept;

  String? _last;

  String of(BridgePullRequestDetail detail) {
    final allowed = detail.mergeMethods;
    for (final method in [
      value[detail.url],
      detail.defaultMergeMethod,
      kept?.value.lastMergeMethod ?? _last,
    ]) {
      if (method != null && allowed.contains(method)) return method;
    }
    return allowed.firstOrNull ?? detail.mergeMethod;
  }

  void pick(String url, String method) {
    _last = method;
    if (kept case final settings?) {
      settings.change(settings.value.copyWith(lastMergeMethod: method));
    }
    value = {...value, url: method};
  }
}

final mergeMethodPicks = MergeMethodPicks();

String _capital(String text) =>
    text.isEmpty ? text : '${text[0].toUpperCase()}${text.substring(1)}';

String pullRequestActionDone(String action, String singular) =>
    switch (action) {
      'merge' => 'Merge requested',
      'enable-auto-merge' => 'Auto-merge enabled',
      'disable-auto-merge' => 'Auto-merge disabled',
      'revert' => 'Revert $singular opened',
      'ready' => 'Marked ready for review',
      'draft' => 'Converted to draft',
      'close' => '${_capital(singular)} closed',
      'reopen' => '${_capital(singular)} reopened',
      'update-branch' => 'Branch updated with the base branch',
      'delete-branch' => 'Branch deleted',
      'approve-workflows' => 'Workflows approved',
      _ => 'Done',
    };

String pullRequestActionFailed(String action, String singular) =>
    switch (action) {
      'merge' => 'Could not merge this $singular',
      'enable-auto-merge' => 'Could not turn on auto-merge',
      'disable-auto-merge' => 'Could not turn off auto-merge',
      'revert' => 'Could not open a revert $singular',
      'ready' => 'Could not mark this ready for review',
      'draft' => 'Could not convert this to a draft',
      'close' => 'Could not close this $singular',
      'reopen' => 'Could not reopen this $singular',
      'update-branch' => 'Could not update this branch',
      'delete-branch' => 'Could not delete this branch',
      'approve-workflows' => 'Could not approve workflows',
      _ => 'Could not do this',
    };

Future<bool> reactToPullRequest(
  SessionState state,
  GitBackend git,
  int number,
  String? subject,
  String content,
  bool reacted,
  Future<void> Function() refresh,
) async {
  final saved = await state.reported(
    'The reaction could not be saved',
    () => git.reactToPullRequest(
      number,
      subject: subject,
      content: content,
      reacted: reacted,
    ),
  );
  if (saved) await refresh();
  return saved;
}

Terminology pullRequestTerms(SessionState state, String url) {
  final status = state.thread.git.value.status.value;
  return status == null || Uri.tryParse(url)?.host == 'github.com'
      ? (singular: 'pull request', short: 'PR')
      : terminologyFor(status);
}

Future<void> runPullRequestActionFor(
  SessionState state,
  GitBackend git,
  BridgePullRequestDetail detail,
  String action, {
  required Future<void> Function() refresh,
  String? mergeMethod,
  String? updateMethod,
  String? shownHead,
}) async {
  final singular = pullRequestTerms(state, detail.url).singular;
  final pinned = action == 'merge' || action == 'enable-auto-merge';
  await state.reported(pullRequestActionFailed(action, singular), () async {
    await git.runPullRequestAction(
      detail.number,
      action,
      mergeMethod: mergeMethod,
      updateMethod: updateMethod,
      expectedHeadSha: pinned ? shownHead ?? detail.headSha : null,
    );
    state.notify(NoticeLevel.info, pullRequestActionDone(action, singular));
  });
  await refresh();
}

String hostName(String url) {
  final host = Uri.tryParse(url)?.host ?? '';
  if (host == 'github.com') return 'GitHub';
  return host.contains('gitlab') ? 'GitLab' : host;
}

String openLabel(String url) {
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
    required this.git,
    this.project,
    required this.detail,
    this.head,
    this.stacked = false,
    required this.refresh,
    this.onReload,
    this.threads = const [],
    this.timeline = const [],
    this.guide,
    this.onWriteGuide,
  });

  final SessionState state;
  final GitBackend git;
  final StartPlace? project;
  final BridgePullRequestDetail detail;
  final String? head;
  final bool stacked;
  final Future<void> Function() refresh;
  final Future<void> Function()? onReload;
  final List<BridgeReviewThread> threads;
  final List<BridgeTimelineEvent> timeline;
  final BridgeReviewGuide? guide;
  final VoidCallback? onWriteGuide;

  @override
  State<PullRequestMoreMenu> createState() => _PullRequestMoreMenuState();
}

class _PullRequestMoreMenuState extends State<PullRequestMoreMenu> {
  final _armed = ArmedAction();
  final _maintainers = ValueNotifier<({bool allowed, bool saving})?>(null);

  @override
  void didUpdateWidget(PullRequestMoreMenu old) {
    super.didUpdateWidget(old);
    if (!identical(old.detail, widget.detail) &&
        _maintainers.value?.saving == false) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _maintainers.value = null;
      });
    }
  }

  @override
  void dispose() {
    _armed.dispose();
    _maintainers.dispose();
    super.dispose();
  }

  Future<void> _allowMaintainers(bool allowed) async {
    final PullRequestMoreMenu(:state, :git, :detail, :refresh) = widget;
    _maintainers.value = (allowed: allowed, saving: true);
    final saved = await state.reported(
      'Could not save maintainer access',
      () => git.updatePullRequest(
        detail.number,
        BridgePullRequestEdit(maintainerEdits: allowed),
      ),
    );
    if (mounted) {
      _maintainers.value = saved ? (allowed: allowed, saving: false) : null;
    }
    if (saved) await refresh();
  }

  List<MenuEntry> _maintainerAccess() {
    final held = widget.detail.may.maintainerEdits;
    if (held == null) return const [];
    final pending = _maintainers.value;
    final allowed = pending?.allowed ?? held;
    final saving = pending?.saving ?? false;
    return [
      const MenuDivider(),
      MenuRow(
        label: 'Allow edits from maintainers',
        description: saving
            ? 'Saving…'
            : 'Maintainers can push to this branch. If your fork has '
                  'workflows, this can also give access to its secrets.',
        icon: LucideIcons.users,
        checked: allowed,
        wrap: true,
        onTap: saving ? null : () => unawaited(_allowMaintainers(!allowed)),
      ),
    ];
  }

  bool _can(String action) => widget.detail.actions.contains(action);

  Future<void> _run(String action, {String? mergeMethod}) =>
      runPullRequestActionFor(
        widget.state,
        widget.git,
        widget.detail,
        action,
        mergeMethod: mergeMethod,
        shownHead: _armed.head,
        refresh: widget.refresh,
      );

  MenuRow _confirmed(
    ValueChanged<VoidCallback> choose,
    String action, {
    required String label,
    required String confirm,
    required IconData icon,
    bool danger = false,
    String? mergeMethod,
  }) {
    final armed = _armed.armed(action);
    return MenuRow(
      label: armed ? confirm : label,
      icon: icon,
      danger: danger && armed,
      onTap: () {
        if (!armed) {
          return _armed.arm(action, widget.head ?? widget.detail.headSha);
        }
        choose(() => unawaited(_run(action, mergeMethod: mergeMethod)));
      },
    );
  }

  Future<void> _copy(String text, String what) async {
    await widget.state.reported('Failed to copy $what', () async {
      await Clipboard.setData(ClipboardData(text: text));
    });
  }

  Future<void> _deleteBranch() async {
    final PullRequestMoreMenu(:state, :git, :detail, :refresh) = widget;
    final delete = await showOwnedDialog<bool>(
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
    if (delete != true) return;
    await runPullRequestActionFor(
      state,
      git,
      detail,
      'delete-branch',
      refresh: refresh,
    );
  }

  @override
  Widget build(BuildContext context) {
    final detail = widget.detail;
    final terms = pullRequestTerms(widget.state, detail.url);
    final open = detail.state == 'open';
    final primary = pullRequestPrimary(detail);
    final draftToggle =
        open &&
        _can(detail.draft ? 'ready' : 'draft') &&
        !(detail.draft && primary == 'ready');
    final mergeable =
        open &&
        !detail.draft &&
        !detail.conflicting &&
        detail.mergeMethods.isNotEmpty;
    final alone = !widget.stacked;
    final method = mergeMethodPicks.of(detail);
    final mergeNow =
        alone &&
        mergeable &&
        _can('merge') &&
        (primary == 'enable-auto-merge' || primary == 'auto-merge-armed');
    final autoMergeOn = open && detail.autoMerge == true;
    final disableAutoMerge = alone && autoMergeOn && _can('disable-auto-merge');
    final enableAutoMerge =
        alone &&
        !autoMergeOn &&
        mergeable &&
        primary != 'enable-auto-merge' &&
        _can('enable-auto-merge');
    final methods =
        mergeable && _can('merge') && detail.mergeMethods.length > 1;
    final inThread = !widget.state.thread.draft;
    final findings =
        openFindings(widget.threads).isNotEmpty ||
        failingChecks(detail).isNotEmpty ||
        reviewRemarks(widget.timeline).isNotEmpty;
    final guide = widget.guide;
    final writing = guide?.run?.failed == false;
    final writeGuide = widget.onWriteGuide;
    return MenuButton<VoidCallback>(
      key: const Key('pull request menu'),
      icon: LucideIcons.ellipsis,
      tooltip: 'More',
      semanticsLabel: 'More ${terms.singular} actions',
      end: true,
      width: 240,
      listenable: Listenable.merge([_armed, _maintainers]),
      onClose: _armed.release,
      onSelected: (run) => run(),
      entries: (choose) => [
        MenuRow(
          label: 'Refresh',
          icon: LucideIcons.refreshCw,
          onTap: () =>
              choose(() => unawaited((widget.onReload ?? widget.refresh)())),
        ),
        MenuRow(
          label: 'Ask a question',
          detail: inThread
              ? 'Adds the ${terms.singular} to this thread\'s composer.'
              : 'Opens a thread that knows which ${terms.singular} you mean.',
          icon: LucideIcons.messagesSquare,
          onTap: () =>
              choose(() => askIn(widget.state, askPullRequest(detail, terms))),
        ),
        MenuRow(
          label: 'Explain this ${terms.short}',
          detail: 'A walk through the diff and what to read closely.',
          icon: LucideIcons.sparkles,
          onTap: () => choose(
            () => askIn(widget.state, explainPullRequest(detail, terms)),
          ),
        ),
        MenuRow(
          label: fixesIn(widget.state.thread, widget.state, widget.project)
              ? 'Fix findings in this thread'
              : 'Fix findings in a thread',
          icon: LucideIcons.wrench,
          onTap: findings
              ? () => choose(
                  () => unawaited(
                    fillOrCheckOut(
                      widget.state,
                      widget.git,
                      detail.url,
                      (inThisThread) => fixFindings(
                        detail,
                        terms,
                        widget.threads,
                        widget.timeline,
                        inThisThread: inThisThread,
                      ),
                      project: widget.project,
                    ),
                  ),
                )
              : null,
        ),
        if (writeGuide != null)
          MenuRow(
            label: writing
                ? 'Writing guide...'
                : (guide?.guide == null ? 'Write guide' : 'Rewrite guide'),
            icon: LucideIcons.listTodo,
            onTap: writing ? null : () => choose(writeGuide),
          ),
        const MenuDivider(),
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
        if (mergeNow)
          _confirmed(
            choose,
            'merge',
            label: 'Merge now',
            confirm: 'Confirm merge?',
            icon: LucideIcons.gitMerge,
            mergeMethod: method,
          ),
        if (disableAutoMerge)
          MenuRow(
            label: 'Disable auto-merge',
            icon: LucideIcons.gitMerge,
            onTap: () => choose(() => unawaited(_run('disable-auto-merge'))),
          )
        else if (enableAutoMerge)
          _confirmed(
            choose,
            'enable-auto-merge',
            label: 'Enable auto-merge',
            confirm: 'Confirm auto-merge?',
            icon: LucideIcons.gitMerge,
            mergeMethod: method,
          ),
        if (methods) ...[
          if (draftToggle || mergeNow || enableAutoMerge) const MenuDivider(),
          for (final allowed in detail.mergeMethods)
            MenuRow(
              label: mergeMethodLabels[allowed] ?? allowed,
              icon: LucideIcons.gitMerge,
              checked: allowed == method,
              onTap: () =>
                  choose(() => mergeMethodPicks.pick(detail.url, allowed)),
            ),
        ],
        const MenuDivider(),
        MenuRow(
          label: openLabel(detail.url),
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
        ..._maintainerAccess(),
        if (open && _can('close')) ...[
          const MenuDivider(),
          _confirmed(
            choose,
            'close',
            label: 'Close ${terms.singular}',
            confirm: 'Confirm close?',
            icon: LucideIcons.gitPullRequestClosed,
            danger: true,
          ),
        ] else if (detail.state == 'closed' && _can('reopen')) ...[
          const MenuDivider(),
          MenuRow(
            label: 'Reopen ${terms.singular}',
            icon: LucideIcons.gitPullRequest,
            onTap: () => choose(() => unawaited(_run('reopen'))),
          ),
        ] else if (detail.state == 'merged' && _can('revert')) ...[
          const MenuDivider(),
          _confirmed(
            choose,
            'revert',
            label: 'Revert changes',
            confirm: 'Confirm revert?',
            icon: LucideIcons.undo2,
            danger: true,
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
    required this.git,
    required this.detail,
    required this.refresh,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final Future<void> Function() refresh;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final behind = detail.behindBy;
    final commits = behind == null
        ? ''
        : ' by $behind ${behind == 1 ? 'commit' : 'commits'}';
    final muted = smallStyle(ws.textMuted);
    return MenuButton<String>(
      key: const Key('pull request behind'),
      icon: LucideIcons.triangleAlert,
      tooltip: 'This branch is out-of-date with ${detail.base}',
      width: 280,
      onSelected: (method) => unawaited(
        runPullRequestActionFor(
          state,
          git,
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
                  style: smallStyle(ws.text),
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

class PullRequestPrimary extends StatelessWidget {
  const PullRequestPrimary({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    this.head,
    required this.refresh,
    this.onResolve,
    this.stacked = false,
    this.blocked,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final String? head;
  final Future<void> Function() refresh;
  final Future<void> Function()? onResolve;
  final bool stacked;
  final String? blocked;

  ActionButton _action(
    String action, {
    required String label,
    String? confirm,
    required String busy,
    IconData? icon,
    String? method,
  }) => ActionButton(
    key: ValueKey(action),
    icon: icon,
    label: label,
    confirm: confirm,
    busy: busy,
    disabledReason: confirm == null ? null : blocked,
    head: head ?? detail.headSha,
    run: (head) => runPullRequestActionFor(
      state,
      git,
      detail,
      action,
      mergeMethod: method,
      shownHead: head,
      refresh: refresh,
    ),
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: mergeMethodPicks,
    builder: (context, _) {
      final primary = pullRequestPrimary(detail);
      final method = mergeMethodPicks.of(detail);
      return Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          if (detail.state == 'open' && detail.autoMerge == true)
            _AutoMergeBadge(autoMergeLabel(detail.autoMergeMethod)),
          if (onResolve case final resolve? when primary == 'resolve')
            ActionButton(
              key: const ValueKey('resolve'),
              icon: LucideIcons.triangleAlert,
              color: context.ws.danger,
              label: 'Resolve conflicts',
              busy: 'Preparing...',
              run: (_) => resolve(),
            ),
          if (primary == 'ready')
            _action('ready', label: 'Ready for review', busy: 'Marking...'),
          if (primary == 'merge' && !stacked)
            _action(
              'merge',
              icon: LucideIcons.gitMerge,
              label: mergeMethodLabels[method] ?? method,
              confirm: 'Confirm merge?',
              busy: 'Merging...',
              method: method,
            ),
          if (primary == 'enable-auto-merge' && !stacked)
            _action(
              'enable-auto-merge',
              icon: LucideIcons.gitMerge,
              label: autoMergeLabel(method),
              confirm: 'Confirm auto-merge?',
              busy: 'Enabling...',
              method: method,
            ),
        ],
      );
    },
  );
}

class _AutoMergeBadge extends StatelessWidget {
  const _AutoMergeBadge(this.label);

  final String label;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Tooltip(
      message:
          '$label: the host will merge this on its own once its requirements '
          'are met',
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        decoration: roundedBox(ws.accentSubtle),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Icon(LucideIcons.gitMerge, size: 14, color: ws.accent),
            Text(label, style: smallStyle(ws.accent)),
          ],
        ),
      ),
    );
  }
}
