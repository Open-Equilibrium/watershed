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
import '../workspace/row_menu.dart';
import 'checkout_pull_request.dart';
import 'confirm_action.dart';
import 'failures.dart';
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
                        child: Text(
                          name,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: TextStyle(fontWeight: WsMetrics.fwRegular),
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

sealed class _Pick();

final class _Switch(final BridgeRef ref) extends _Pick;

final class _Create(final String name) extends _Pick;

final class _Checkout(final String reference) extends _Pick;

Future<void> showBranchMenu(BuildContext context, SessionState state) async {
  final thread = state.thread;
  final git = thread.git.value;
  final status = git.status.value;
  if (status == null) return;
  final picked = await showOwnedDialog<_Pick>(
    context: context,
    barrierColor: Colors.transparent,
    builder: (_) => _BranchPicker(
      state: state,
      thread: thread,
      git: git.backend,
      status: status,
    ),
  );
  if (!context.mounted || picked == null) return;
  if (refusedWhileRunning(state, thread)) return;
  switch (picked) {
    case _Switch(:final ref):
      await _switchTo(context, state, thread, git, ref);
    case _Create(:final name):
      await _create(context, state, thread, git, name);
    case _Checkout(:final reference):
      await showCheckoutPullRequestDialog(
        context,
        state,
        status,
        thread: thread,
        reference: reference,
      );
  }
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

class const _BranchPicker({
  required final SessionState state,
  required final ThreadSession thread,
  required final GitBackend git,
  required final BridgeGitStatus status,
}) extends StatefulWidget {
  @override
  State<_BranchPicker> createState() => _BranchPickerState();
}

class _BranchPickerState() extends State<_BranchPicker> {
  final _query = TextEditingController();
  BridgeRefs? _refs;
  String? _refsQuery;
  String _asked = '';

  int _attempt = 0;
  int _chosen = 0;

  @override
  void initState() {
    super.initState();
    _query.addListener(() => unawaited(_read()));
    unawaited(_read());
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  BridgeRefs? get _current => _refsQuery == _query.text.trim() ? _refs : null;

  Future<void> _read() async {
    final attempt = ++_attempt;
    final query = _query.text.trim();
    if (query != _asked) setState(() => _chosen = 0);
    _asked = query;
    try {
      final refs = await widget.git.refs(query);
      if (mounted && attempt == _attempt) {
        setState(() {
          _refs = refs;
          _refsQuery = query;
        });
      }
    } on Object catch (error) {
      if (!mounted || attempt != _attempt) return;
      widget.state.notify(.error, 'Could not list the refs: $error');
      Navigator.of(context).pop();
    }
  }

  String? _newName() {
    final name = _query.text.trim().replaceAll(RegExp(r'[ \t\n\r\f\v]+'), '-');
    final refs = _current;
    if (name.isEmpty ||
        refs == null ||
        refs.refs.any((ref) => ref.name == name)) {
      return null;
    }
    return name;
  }

  List<_Pick> get _picks => [
    if (pullRequestReference(_query.text) case final reference?)
      _Checkout(reference),
    for (final ref in _refs?.refs ?? const <BridgeRef>[]) _Switch(ref),
    if (_newName() case final name?) _Create(name),
  ];

  bool get _running => widget.thread.status.value != RunStatus.idle;

  void _take(_Pick pick) => Navigator.of(context).pop(switch (pick) {
    _Switch(:final ref) when ref.current => null,
    _ => pick,
  });

  Picker _picker(List<_Pick> picks, {MenuEntry? after}) => Picker(
    count: picks.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: (index) {
      final known = _current != null || picks[index] is _Checkout;
      if (known && !_running) _take(picks[index]);
    },
    before: {picks.length: ?after},
    field: _query,
  );

  MenuEntry? _after(List<_Pick> picks) => switch (_refs) {
    null => const MenuWidget(LoadingRow()),
    _ when picks.isEmpty => const MenuWidget(_Foot('No results')),
    BridgeRefs(:final refs, :final total, next: _?) => MenuWidget(
      _Foot('Showing ${refs.length} of $total refs'),
    ),
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Stack(
      children: [
        Positioned(
          top: 76,
          right: WsMetrics.space7,
          width: 360,
          child: FloatingPanel(
            child: Material(
              type: .transparency,
              child: Focus(
                onKeyEvent: (_, event) => _picker(_picks).key(event),
                child: Padding(
                  padding: const .all(WsMetrics.space2),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 420),
                    child: ValueListenableBuilder<RunStatus>(
                      valueListenable: widget.thread.status,
                      builder: (context, _, _) {
                        final picks = _picks;
                        return Column(
                          mainAxisSize: .min,
                          crossAxisAlignment: .stretch,
                          children: [
                            TextField(
                              key: const Key('branch-search'),
                              controller: _query,
                              autofocus: true,
                              style: compactStyle(ws.text),
                              decoration: InputDecoration(
                                isDense: true,
                                hintText: 'Search refs…',
                                prefixIcon: Icon(
                                  LucideIcons.search,
                                  size: 14,
                                  color: ws.textFaint,
                                ),
                              ),
                            ),
                            const SizedBox(height: WsMetrics.space1),
                            if (_running) const WarningNotice(stopFirstNotice),
                            Flexible(
                              child: _picker(
                                picks,
                                after: _after(picks),
                              ).menu((index, _) => _row(picks[index])),
                            ),
                          ],
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  MenuRow _row(_Pick pick) {
    final ws = context.ws;
    final (leading, name, detail) = switch (pick) {
      _Checkout(:final reference) => (
        Icon(LucideIcons.gitPullRequest, size: 14, color: ws.textMuted),
        'Checkout ${terminologyFor(widget.status).singular}',
        reference,
      ),
      _Create(:final name) => (
        Icon(LucideIcons.gitBranch, size: 14, color: ws.textMuted),
        'Create new ref “$name”',
        null,
      ),
      _Switch(:final ref) => (
        ref.current
            ? Icon(LucideIcons.check, size: 14, color: ws.accent)
            : null,
        ref.shown,
        switch ((ref.current, ref.worktree, ref.remote, ref.default_)) {
          (true, _, _, _) => 'current',
          (_, _?, _, _) => 'worktree',
          (_, _, _?, _) => 'remote',
          (_, _, _, true) => 'default',
          _ => null,
        },
      ),
    };
    return .custom(
      leading: SizedBox(width: 14, child: leading),
      trailing: detail == null
          ? null
          : Flexible(
              child: Text(
                detail,
                style: smallStyle(ws.textFaint),
                maxLines: 1,
                overflow: .ellipsis,
              ),
            ),
      onTap: _running ? null : () => _take(pick),
      child: GestureDetector(
        onSecondaryTapUp: switch (pick) {
          _Switch(:final ref) => (details) => unawaited(
            _copyName(context, widget.state, ref.name, details.globalPosition),
          ),
          _ => null,
        },
        child: Text(
          name,
          style: monoStyle(context, color: ws.text),
          maxLines: 1,
          overflow: .ellipsis,
        ),
      ),
    );
  }
}

class const _Foot(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(
      WsMetrics.space3,
      WsMetrics.space1,
      WsMetrics.space3,
      WsMetrics.space1,
    ),
    child: Text(text, style: smallStyle(context.ws.textFaint)),
  );
}
