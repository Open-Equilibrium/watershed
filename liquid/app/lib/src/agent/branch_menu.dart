import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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
                  child: MenuGesture(
                    key: ValueKey(name),
                    onSecondaryTapUp: (details) => unawaited(
                      _copyName(
                        context,
                        widget.state,
                        name,
                        details.globalPosition,
                      ),
                    ),
                    child: Tooltip(
                      triggerMode: TooltipTriggerMode.manual,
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
  (String, AsyncCallback)? carry;
  var checking = false;
  String? failure;
  final run = await showOwnedDialog<AsyncCallback>(
    context: context,
    barrierColor: Colors.transparent,
    builder: (dialog) => StatefulBuilder(
      builder: (dialog, update) {
        Future<void> choose(AsyncCallback? action, String? branch) async {
          if (checking) return;
          if (action == null) return Navigator.of(dialog).pop();
          update(() => checking = true);
          try {
            final now = await checkCheckout(
              git.backend,
              status,
              checkFiles: false,
            );
            if (!dialog.mounted || ModalRoute.isCurrentOf(dialog) != true) {
              return;
            }
            if (branch != null && now.changes.isNotEmpty && carry == null) {
              update(() {
                checking = false;
                carry = (branch, action);
                failure = null;
              });
              return;
            }
            Navigator.of(dialog).pop(action);
          } on Object catch (error) {
            if (!dialog.mounted) return;
            update(() {
              checking = false;
              failure = '$error';
            });
          }
        }

        if (carry case (final name, final action)) {
          return ActionDialog(
            title: 'Switch to $name?',
            dismissible: !checking,
            dismissReason: 'Checking the checkout…',
            actions: [
              PrimaryButton(
                label: 'Switch branch',
                onPressed: checking ? null : () => choose(action, null),
                disabledReason: 'Checking the checkout…',
              ),
            ],
            children: [
              if (failure case final error?) WarningNotice(error, danger: true),
              Text(
                'You have uncommitted changes. They’ll carry over to the other branch, or block the switch if they conflict.',
                style: DangerDialog.text(dialog),
              ),
            ],
          );
        }
        return Stack(
          children: [
            Positioned(
              top: 76,
              right: WsMetrics.space7,
              width: 360,
              child: FloatingPanel(
                constraints: const BoxConstraints(maxHeight: 420),
                child: ValueListenableBuilder(
                  valueListenable: thread.status,
                  builder: (menu, running, _) => _refs(
                    menu,
                    state,
                    thread,
                    git,
                    status,
                    running: running != .idle,
                    choose: choose,
                    owner: context,
                    failure: failure,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    ),
  );
  if (!context.mounted ||
      run == null ||
      state.thread != thread ||
      thread.git.value != git) {
    return;
  }
  if (!refusedWhileRunning(state, thread)) await run();
}

SearchMenu _refs(
  BuildContext context,
  SessionState state,
  ThreadSession thread,
  GitState git,
  BridgeGitStatus status, {
  required BuildContext owner,
  required bool running,
  required void Function(AsyncCallback?, String?) choose,
  String? failure,
}) {
  final ws = context.ws;
  MenuRow row(
    String name,
    AsyncCallback? run, {
    IconData? icon,
    String? detail,
    BridgeRef? ref,
    String? branch,
  }) => .custom(
    key: ref == null ? null : ValueKey(ref.name),
    label: name,
    leading: icon == null ? null : SmallIcon(icon, ws.textMuted),
    trailing: detail == null
        ? null
        : Flexible(child: OneLine(detail, smallStyle(ws.textFaint))),
    checked: ref?.current ?? false,
    onTap: running ? null : () => choose(run, branch),
    onMenu: ref == null
        ? null
        : (at) => unawaited(_copyName(context, state, ref.name, at)),
    child: OneLine(name, monoStyle(context, color: ws.text)),
  );
  MenuRow known(BridgeRef ref) => row(
    ref.shown,
    ref.current ? null : () => _switchTo(state, thread, git, ref),
    branch: ref.worktree == null ? _branch(ref) : null,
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
      if (failure != null) MenuWidget(WarningNotice(failure, danger: true)),
      if (running) const MenuWidget(WarningNotice(stopFirstNotice)),
    ];
    final checkout = [
      if (pullRequestReference(typed) case final reference?)
        row(
          'Checkout ${terminologyFor(status).singular}',
          () => showCheckoutPullRequestDialog(
            owner,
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
                () => state.reported(
                  'Failed to create and switch ref',
                  () => _checkout(
                    thread,
                    name,
                    () => git.backend.createBranch(name),
                  ),
                ),
                branch: name,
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
    again: (running, failure),
    find: found,
  );
}

String? _branch(BridgeRef ref) => switch (ref.remote) {
  null => ref.name,
  'origin' => ref.name.substring(ref.name.indexOf('/') + 1),
  _ => null,
};

Future<void> _switchTo(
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
    final branch = _branch(ref);
    if (branch == null) {
      state.notify(
        .warning,
        'Switching to ${ref.name} would leave HEAD detached. '
        'Create a local branch that tracks ${ref.name} first.',
      );
      return;
    }
    await _checkout(thread, branch, () => git.backend.switchTo(branch));
  });
}

Future<void> _checkout(
  ThreadSession thread,
  String branch,
  AsyncCallback run,
) async {
  final session = thread.session;
  await run();
  if (session == null || !identical(thread.session, session)) return;
  await session.setBranch(branch, worktree: await session.worktree());
}
