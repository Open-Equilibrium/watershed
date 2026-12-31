import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../confirm.dart';
import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../search_menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/row_menu.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import '../diff/found_refs.dart';
import 'session_card_rows.dart';
import 'pull_request_lookup.dart';

class const BranchRow({super.key, required final SessionState state})
    extends StatefulWidget {
  @override
  State<BranchRow> createState() => _BranchRowState();
}

class _BranchRowState() extends State<BranchRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: widget.state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: .merge([git.status, git.problem]),
      builder: (context, _) {
        final ws = context.ws;
        if (git.problem.value case final problem?) {
          return Tooltip(
            message: problem,
            child: const WarningNotice('Git unavailable', danger: true),
          );
        }
        final status = git.status.value;
        if (status == null || !status.repository) {
          return const SizedBox.shrink();
        }
        final name = status.branch ?? 'Select ref';
        void open() => unawaited(showBranchMenu(context, widget.state));
        return Semantics(
          key: const Key('branch-row'),
          button: true,
          onTap: open,
          label: 'Branch $name',
          excludeSemantics: true,
          child: HoverRegion(
            onHover: (hovered, _) {
              if (mounted) setState(() => _hovered = hovered);
            },
            child: CardRow(
              onTap: open,
              children: [
                Icon(LucideIcons.gitBranch, size: 16, color: ws.textFaint),
                Flexible(
                  child: GestureDetector(
                    onSecondaryTapUp: (details) => unawaited(
                      _copyName(
                        context,
                        widget.state,
                        name,
                        details.globalPosition,
                      ),
                    ),
                    child: Tooltip(
                      message: name,
                      child: InkWell(
                        key: const Key('branch-name'),
                        hoverColor: Colors.transparent,
                        highlightColor: Colors.transparent,
                        onTap: open,
                        child: OneLine(
                          name,
                          TextStyle(fontWeight: WsMetrics.fwRegular),
                        ),
                      ),
                    ),
                  ),
                ),
                Container(
                  key: const Key('branch-split'),
                  width: 1,
                  height: 16,
                  color: _hovered ? ws.border : Colors.transparent,
                ),
                InkWell(
                  key: const Key('branch-chevron'),
                  canRequestFocus: false,
                  hoverColor: ws.hover,
                  borderRadius: .circular(WsMetrics.radius),
                  onTap: open,
                  child: Icon(
                    LucideIcons.chevronDown,
                    size: 16,
                    color: ws.textFaint,
                  ),
                ),
              ],
            ),
          ),
        );
      },
    ),
  );
}

Future<void> _copyName(
  BuildContext context,
  SessionState state,
  String name,
  Offset at,
) async {
  final copy = await showContextMenu<bool>(
    context,
    at,
    (choose) => [MenuRow(label: 'Copy branch name', onTap: () => choose(true))],
  );
  if (copy == true) await _copy(state, name);
}

Future<void> _copy(SessionState state, String name) async {
  await state.reported('Failed to copy branch name', () async {
    await Clipboard.setData(ClipboardData(text: name));
    state.notify(.info, 'Branch name copied: $name');
  });
}

Future<void> showBranchMenu(BuildContext context, SessionState state) async {
  final thread = state.thread;
  final git = thread.git.value;
  final status = git.status.value;
  if (status == null) return;
  final run = await showOwnedDialog<AsyncCallback>(
    context: context,
    barrierColor: Colors.transparent,
    builder: (dialog) => Stack(
      children: [
        Positioned(
          top: 76,
          right: WsMetrics.space7,
          width: 360,
          child: FloatingPanel(
            constraints: const BoxConstraints(maxHeight: 420),
            child: ValueListenableBuilder(
              valueListenable: thread.status,
              builder: (_, running, _) => _refs(
                context,
                state,
                git,
                status,
                running: running != .idle,
                choose: Navigator.of(dialog).pop,
              ),
            ),
          ),
        ),
      ],
    ),
  );
  if (!context.mounted || run == null) return;
  if (!refusedWhileRunning(state, thread)) await run();
}

SearchMenu _refs(
  BuildContext context,
  SessionState state,
  GitState git,
  BridgeGitStatus status, {
  required bool running,
  required ValueChanged<AsyncCallback?> choose,
}) {
  final thread = state.thread;
  final ws = context.ws;
  MenuRow row(
    String name,
    AsyncCallback? run, {
    IconData? icon,
    String? detail,
    BridgeRef? ref,
  }) => .custom(
    label: name,
    leading: icon == null ? null : SmallIcon(icon, ws.textMuted),
    trailing: detail == null
        ? null
        : Flexible(child: OneLine(detail, smallStyle(ws.textFaint))),
    checked: ref?.current ?? false,
    onTap: running ? null : () => choose(run),
    onMenu: ref == null
        ? null
        : (at) => unawaited(_copyName(context, state, ref.name, at)),
    child: OneLine(name, monoStyle(context, color: ws.text)),
  );
  MenuRow known(BridgeRef ref) => row(
    ref.shown,
    ref.current ? null : () => _switchTo(context, state, thread, git, ref),
    detail: switch ((ref.current, ref.worktree, ref.remote, ref.default_)) {
      (true, _, _, _) => 'current',
      (_, _?, _, _) => 'worktree',
      (_, _, _?, _) => 'remote',
      (_, _, _, true) => 'default',
      _ => null,
    },
    ref: ref,
  );
  Found found(String typed) {
    final warning = [
      if (running) const MenuWidget(WarningNotice(stopFirstNotice)),
    ];
    final checkout = [
      if (pullRequestReference(typed) case final reference?)
        row(
          'Checkout ${terminologyFor(status).singular}',
          () => showCheckoutPullRequestDialog(
            context,
            state,
            status,
            thread: thread,
            reference: reference,
          ),
          icon: LucideIcons.gitPullRequest,
          detail: reference,
        ),
    ];
    final name = typed.trim().replaceAll(RegExp(r'[ \t\n\r\f\v]+'), '-');
    return Found(
      checkout.isEmpty ? null : checkout,
      first: warning,
      then: () => foundRefs(
        git.backend.refs,
        typed,
        (all, more) => Found(
          [...checkout, ...all.refs.map(known)],
          first: warning,
          last: [
            if (name.isNotEmpty && all.refs.every((ref) => ref.name != name))
              row(
                'Create new ref “$name”',
                () => _create(context, state, thread, git, name),
                icon: LucideIcons.gitBranch,
              ),
          ],
          note: more == null
              ? null
              : 'Showing ${all.refs.length} of ${all.total} refs',
          more: more,
        ),
      ),
    );
  }

  return SearchMenu(
    searchKey: const Key('branch-search'),
    hint: 'Search refs…',
    failed: (error) => 'Could not list the refs: $error',
    again: running,
    find: found,
  );
}

Future<void> _switchTo(
  BuildContext context,
  SessionState state,
  ThreadSession thread,
  GitState git,
  BridgeRef ref,
) async {
  await state.reported('Failed to switch ref', () async {
    if (ref.worktree case final worktree?) {
      await thread.setBranch(ref.name, worktree: worktree);
      return;
    }
    final branch = ref.remote == null
        ? ref.name
        : ref.name.substring(ref.name.indexOf('/') + 1);
    if (!await _carryChanges(context, git, branch)) return;
    if (refusedWhileRunning(state, thread)) return;
    await git.backend.switchTo(branch);
  });
}

Future<void> _create(
  BuildContext context,
  SessionState state,
  ThreadSession thread,
  GitState git,
  String name,
) async {
  await state.reported('Failed to create and switch ref', () async {
    if (!await _carryChanges(context, git, name)) return;
    if (refusedWhileRunning(state, thread)) return;
    await git.backend.createBranch(name);
  });
}

Future<bool> _carryChanges(
  BuildContext context,
  GitState git,
  String branch,
) async {
  if (git.status.value?.changes.isEmpty ?? true) return true;
  return confirmAction(
    context,
    title: 'Switch to $branch?',
    action: 'Switch branch',
    text: 'You have uncommitted changes. They’ll carry over to the other branch, or block the switch if they conflict.',
  );
}
