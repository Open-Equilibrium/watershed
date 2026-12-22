import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';
import 'pull_request_actions.dart';
import 'pull_request_checks.dart';
import 'pull_request_review.dart';

final class StackRead {
  const StackRead.checking() : stack = null, checking = true, failed = false;
  const StackRead.failed([this.stack]) : checking = false, failed = true;
  const StackRead.of(this.stack) : checking = false, failed = false;

  final BridgePullRequestStack? stack;
  final bool checking;
  final bool failed;

  StackRead again() => stack == null
      ? const StackRead.checking()
      : StackRead._(stack, checking: true);

  const StackRead._(this.stack, {required this.checking}) : failed = false;

  bool owns(BridgePullRequestDetail detail) =>
      detail.may.stackActions && stack != null;

  String? blocks(BridgePullRequestDetail detail) {
    if (!detail.may.stackActions || stack != null) return null;
    if (failed) return 'Couldn\'t check stack membership';
    return checking ? 'Checking stack membership…' : null;
  }
}

final class StackScope {
  StackScope(this.stack, this.number);

  final BridgePullRequestStack stack;
  final int number;

  late final int position =
      stack.layers.indexWhere((layer) => layer.number == number) + 1;

  late final BridgeStackLayer? selected = position == 0
      ? null
      : stack.layers[position - 1];

  late final unmerged = [
    for (final layer in stack.layers)
      if (layer.state != 'merged') layer,
  ];

  late final merging = [
    for (final layer in stack.layers.take(position))
      if (layer.state != 'merged') layer,
  ];

  bool get unready =>
      merging.any((layer) => layer.state != 'open' || layer.draft);

  bool get canMerge =>
      selected?.state == 'open' &&
      merging.isNotEmpty &&
      !unready &&
      merging.every((layer) => layer.headSha != null);

  bool get canRebase =>
      unmerged.isNotEmpty &&
      unmerged.every((layer) => layer.state == 'open' && layer.headSha != null);

  BridgeStackHeads headsOf(List<BridgeStackLayer> layers) => BridgeStackHeads(
    number: stack.number,
    heads: [
      for (final layer in layers)
        if (layer.headSha case final sha?)
          BridgeStackHead(number: layer.number, headSha: sha),
    ],
  );
}

enum _StackAction {
  merge(
    name: 'merge',
    button: 'Merge stack',
    done: 'Stack merge request completed',
    failure: 'Could not merge the stack',
  ),
  autoMerge(
    name: 'enable-auto-merge',
    button: 'Enable auto-merge',
    done: 'Stack auto-merge enabled',
    failure: 'Could not enable stack auto-merge',
  ),
  rebase(
    name: 'update-branch',
    button: 'Rebase stack',
    done: 'Stack rebased',
    failure: 'Could not rebase the stack',
  );

  const _StackAction({
    required this.name,
    required this.button,
    required this.done,
    required this.failure,
  });

  final String name;
  final String button;
  final String done;
  final String failure;
}

class PullRequestStackMenu extends StatefulWidget {
  const PullRequestStackMenu({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    required this.read,
    required this.head,
    required this.refresh,
    required this.onRetry,
    required this.onOpenLayer,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final StackRead read;
  final String? head;
  final Future<void> Function() refresh;
  final VoidCallback onRetry;
  final ValueChanged<int> onOpenLayer;

  @override
  State<PullRequestStackMenu> createState() => _PullRequestStackMenuState();
}

class _PullRequestStackMenuState extends State<PullRequestStackMenu> {
  bool _busy = false;

  Future<void> _run(_StackAction action, StackScope scope) async {
    if (_busy) return;
    final PullRequestStackMenu(:state, :git, :detail, :refresh, :head) = widget;
    final rebasing = action == _StackAction.rebase;
    final layers = rebasing ? scope.unmerged : scope.merging;
    final target = rebasing ? scope.stack.layers.last : scope.selected!;
    final method = mergeMethodPicks.of(detail);
    final host = hostName(detail.url);
    final pulls = plural(layers.length, 'pull request');
    final through =
        'Merge #${detail.number} and its unmerged layers below into '
        '${scope.stack.base} using $method';
    final sure = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: switch (action) {
          _StackAction.merge => 'Merge $pulls?',
          _StackAction.autoMerge => 'Auto-merge $pulls?',
          _StackAction.rebase => 'Rebase $pulls?',
        },
        actions: [
          PrimaryButton(
            label: action.button,
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: [
          Text(switch (action) {
            _StackAction.merge =>
              '$through. $host checks their rules before merging or queueing '
                  'them and rebases the remaining stack after merging.',
            _StackAction.autoMerge =>
              '$through once every one of them meets the requirements on '
                  '$host. This may happen immediately.',
            _StackAction.rebase =>
              'Rebase the remote branches from bottom to top onto '
                  '${scope.stack.base}. This rewrites branch history and may '
                  'restart checks. If a layer fails, earlier updates remain.',
          }, style: DangerDialog.text(context)),
          for (final layer in layers) _Layer(layer),
        ],
      ),
    );
    if (sure != true || !mounted) return;
    setState(() => _busy = true);
    await state.reported(action.failure, () async {
      await git.runPullRequestAction(
        target.number,
        action.name,
        mergeMethod: rebasing ? null : method,
        updateMethod: rebasing ? 'rebase' : null,
        expectedHeadSha: rebasing ? null : head ?? target.headSha,
        stack: scope.headsOf(layers),
      );
      state.notify(NoticeLevel.info, action.done);
    });
    if (mounted) setState(() => _busy = false);
    await refresh();
  }

  Future<void> _cancelAutoMerge(StackScope scope) async {
    if (_busy) return;
    final PullRequestStackMenu(:state, :git, :detail, :refresh) = widget;
    setState(() => _busy = true);
    await state.reported(
      'Could not cancel stack auto-merge',
      () => git.runPullRequestAction(
        detail.number,
        'disable-auto-merge',
        stack: BridgeStackHeads(number: scope.stack.number, heads: const []),
      ),
    );
    if (mounted) setState(() => _busy = false);
    await refresh();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = widget.detail;
    final may = detail.may;
    final read = widget.read;
    final stack = read.stack;
    if (stack == null) {
      return read.failed && may.stackActions
          ? GhostButton(label: 'Retry stack lookup', onPressed: widget.onRetry)
          : const SizedBox.shrink();
    }
    final scope = StackScope(stack, detail.number);
    bool can(String action) => detail.actions.contains(action);
    final methods = detail.mergeMethods.isNotEmpty;
    final fresh = !read.checking && !read.failed;
    final armed = may.stackAutoMerge && detail.autoMerge == true;
    final merges = may.stackActions && can('merge') && methods && !armed;
    final autoMerges =
        may.stackActions &&
        may.stackAutoMerge &&
        can('enable-auto-merge') &&
        methods &&
        !armed;
    final cancels = armed && can('disable-auto-merge');
    final rebases = may.stackActions && may.stackRebase;
    final mergeable = scope.canMerge && fresh && !_busy;
    final leading =
        autoMerges &&
        detail.checksState != 'none' &&
        detail.checksState != 'passing';
    final size = stack.layers.length;
    final label = 'stack #${stack.number}, layer ${scope.position} of $size';
    final count = scope.merging.length;
    MenuRow action(
      _StackAction action,
      String label,
      IconData icon,
      bool enabled,
      ValueChanged<VoidCallback> choose,
    ) => MenuRow(
      label: label,
      icon: icon,
      onTap: enabled
          ? () => choose(() => unawaited(_run(action, scope)))
          : null,
    );
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space2,
      children: [
        MenuButton<VoidCallback>(
          key: const Key('pull request stack'),
          width: 320,
          onSelected: (run) => run(),
          trigger: (open) => Tooltip(
            message: 'View $label',
            child: GhostButton(
              icon: LucideIcons.layers,
              label: '${scope.position}/$size',
              onPressed: () => open?.call(),
            ),
          ),
          entries: (choose) => [
            MenuHeading('Stack #${stack.number}'),
            if (read.failed)
              MenuRow(
                label: 'Retry stack refresh',
                icon: LucideIcons.refreshCw,
                onTap: () => choose(widget.onRetry),
              ),
            for (final layer in stack.layers.reversed)
              MenuRow.custom(
                key: Key('stack layer ${layer.number}'),
                checked: layer.number == detail.number,
                onTap: layer.number == detail.number
                    ? null
                    : () => choose(() => widget.onOpenLayer(layer.number)),
                child: _Layer(layer),
              ),
            MenuHeading('↳ ${stack.base}'),
            if (merges || autoMerges || cancels || rebases) const MenuDivider(),
            if (merges)
              action(
                _StackAction.merge,
                'Merge stack ($count)',
                LucideIcons.gitMerge,
                mergeable,
                choose,
              ),
            if (autoMerges)
              action(
                _StackAction.autoMerge,
                'Auto-merge stack ($count)',
                LucideIcons.clock,
                mergeable,
                choose,
              ),
            if (cancels)
              MenuRow(
                label: 'Cancel stack auto-merge',
                icon: LucideIcons.x,
                onTap: () => choose(() => unawaited(_cancelAutoMerge(scope))),
              ),
            if (rebases)
              action(
                _StackAction.rebase,
                'Rebase stack',
                LucideIcons.refreshCw,
                scope.canRebase && fresh && !_busy,
                choose,
              ),
            if ((merges || autoMerges) && scope.unready)
              MenuWidget(
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space2),
                  child: Text(
                    'Every layer being merged must be open and ready for '
                    'review.',
                    style: smallStyle(ws.textMuted),
                  ),
                ),
              ),
          ],
        ),
        if ((merges || leading) && scope.selected?.state == 'open')
          Tooltip(
            message:
                'Merge stack through #${detail.number} into ${stack.base} '
                '(${plural(count, 'pull request')})',
            child: SecondaryButton(
              icon: leading ? LucideIcons.clock : LucideIcons.gitMerge,
              label: leading ? 'Auto-merge stack' : 'Merge stack',
              onPressed: mergeable
                  ? () => unawaited(
                      _run(
                        leading ? _StackAction.autoMerge : _StackAction.merge,
                        scope,
                      ),
                    )
                  : null,
              disabledReason: read.checking
                  ? 'Checking the stack with the host…'
                  : read.failed
                  ? 'Couldn\'t check stack membership'
                  : 'Every layer being merged must be open and ready for '
                        'review.',
            ),
          ),
      ],
    );
  }
}

class _Layer extends StatelessWidget {
  const _Layer(this.layer);

  final BridgeStackLayer layer;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = pullRequestPresentation(layer.state, layer.draft, ws);
    final title = layer.title;
    return Row(
      spacing: WsMetrics.space2,
      children: [
        Icon(shown.icon, size: WsMetrics.iconMd, color: shown.tone),
        Expanded(
          child: Text(
            title == null || title.isEmpty ? layer.head : title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: uiStyle(ws.text),
          ),
        ),
        Text(
          '#${layer.number} · ${shown.label}',
          style: smallStyle(ws.textMuted),
        ),
      ],
    );
  }
}
