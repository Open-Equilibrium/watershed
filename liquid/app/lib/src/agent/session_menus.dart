import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../browser/browser_address.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../system_open.dart';
import '../theme/icons.dart';
import '../workspace/confirm_danger.dart';
import '../workspace/section/section_links.dart' show Links;
import 'deleted_agents.dart';

class RowAction {
  const RowAction(
    this.label,
    this.onSelected, {
    this.danger = false,
    this.enabled = true,
    this.disabledReason,
    this.detail,
    this.checked = false,
    this.icon,
  }) : children = null;

  const RowAction.submenu(this.label, List<RowAction?> this.children)
    : onSelected = _noAction,
      danger = false,
      enabled = true,
      disabledReason = null,
      detail = null,
      checked = false,
      icon = null;

  final String label;
  final IconData? icon;
  final VoidCallback onSelected;
  final bool danger;

  final bool checked;

  final bool enabled;

  final String? disabledReason;

  final String? detail;

  final List<RowAction?>? children;
}

void _noAction() {}

List<MenuEntry> menuEntries(
  List<RowAction?> actions,
  ValueChanged<RowAction> choose,
) => [
  for (final action in actions)
    if (action == null)
      const MenuDivider()
    else if (action.children case final children?)
      MenuRow.submenu(
        label: action.label,
        submenu: menuEntries(children, choose),
      )
    else
      MenuRow(
        label: action.label,
        icon: action.icon,
        danger: action.danger,
        detail: action.detail,
        checked: action.checked,
        disabledReason: action.disabledReason,
        onTap: action.enabled ? () => choose(action) : null,
      ),
];

class const RowMenu({
  super.key,
  required final List<RowAction?> actions,
  final List<Widget> tools = const [],
  required final Widget Function(BuildContext context, Widget menu, bool shown)
  builder,
  final bool marked = false,
}) extends StatefulWidget {
  @override
  State<RowMenu> createState() => RowMenuState();
}

class RowMenuState() extends State<RowMenu> {
  bool _hovered = false;
  bool _focused = false;

  List<MenuEntry> _entries(ValueChanged<RowAction> choose) =>
      menuEntries(widget.actions, choose);

  Future<void> _open(Offset at) async {
    final chosen = await showContextMenu<RowAction>(context, at, _entries);
    chosen?.onSelected();
  }

  void openBelow() {
    final box = context.findRenderObject()! as RenderBox;
    unawaited(_open(box.localToGlobal(box.size.bottomLeft(Offset.zero))));
  }

  @override
  Widget build(BuildContext context) {
    final shown = _hovered || _focused || widget.marked;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(.contextMenu): openBelow,
        const SingleActivator(.f10, shift: true): openBelow,
      },
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          excludeFromSemantics: true,
          onSecondaryTapUp: (details) => _open(details.globalPosition),
          child: widget.builder(context, _menu(shown), shown),
        ),
      ),
    );
  }

  Widget _menu(bool shown) => Opacity(
    opacity: shown ? 1 : 0,
    alwaysIncludeSemantics: true,
    child: Focus(
      canRequestFocus: false,
      onFocusChange: (focused) => setState(() => _focused = focused),
      child: Row(
        mainAxisSize: .min,
        children: [
          ...widget.tools,
          MenuButton<RowAction>(
            icon: LucideIcons.ellipsis,
            tooltip: 'More actions',
            entries: _entries,
            onSelected: (action) => action.onSelected(),
          ),
        ],
      ),
    ),
  );
}

Future<void> confirmArchiveSession(
  BuildContext context,
  SessionState state,
  HostThread listed,
) async {
  if ((state.chatSettings?.value.confirmArchive ?? false) &&
      !await confirmAction(
        context,
        title: 'Archive thread “${listed.thread.title}”?',
        action: 'Archive thread',
      )) {
    return;
  }
  await state.archive(listed, archived: true);
}

bool asksBeforeDelete(SessionState state, Iterable<HostThread> threads) =>
    (state.chatSettings?.value.confirmDelete ?? true) ||
    threads.any((listed) => state.agents.agentOf(listed) != null);

Future<void> confirmDeleteSession(
  BuildContext context,
  SessionState state,
  HostThread listed,
) async {
  final (:confirmed, answer: worktree, unread: _) = await _askToDelete<bool>(
    context,
    state,
    [listed],
    unasked: false,
    unreadable: (failures) => state.notify(
      .error,
      'Could not delete the thread: ${failures[listed]}',
    ),
    ask: (context, threads, agents) => showOwnedDialog<bool>(
      context: context,
      builder: (context) => _DeleteThreadDialog(
        state: state,
        listed: listed,
        warnings: deleteWarnings(agents, several: false),
      ),
    ),
  );
  if (confirmed.isEmpty) return;
  await state.delete(listed, worktree: worktree ?? false);
}

Future<List<HostThread>?> confirmDeleteThreads(
  BuildContext context,
  SessionState state,
  List<HostThread> threads,
) async {
  final (:confirmed, answer: _, :unread) = await _askToDelete<bool>(
    context,
    state,
    threads,
    unasked: true,
    unreadable: (failures) => state.tellFailed(threads, 'delete', failures),
    ask: (context, threads, agents) async {
      final answer = await showOwnedDialog<bool>(
        context: context,
        builder: (context) => DangerDialog(
          title: 'Delete ${plural(threads.length, 'thread')}?',
          action: 'Delete',
          irreversible: true,
          children: [
            Text(
              'This permanently clears conversation history for these threads.',
              style: DangerDialog.text(context),
            ),
            for (final warning in deleteWarnings(agents, several: true))
              Text(warning, style: DangerDialog.text(context)),
          ],
        ),
      );
      return answer ?? false ? true : null;
    },
  );
  if (confirmed.isEmpty) return null;
  return [...unread, ...await state.deleteThreads(confirmed)];
}

typedef _Confirmed<T> = ({
  List<HostThread> confirmed,
  T? answer,
  List<HostThread> unread,
});

Future<_Confirmed<T>> _askToDelete<T extends Object>(
  BuildContext context,
  SessionState state,
  List<HostThread> threads, {
  required T unasked,
  required void Function(Map<HostThread, Object> failures) unreadable,
  required Future<T?> Function(
    BuildContext context,
    List<HostThread> threads,
    DeletedAgents agents,
  )
  ask,
}) async {
  final page = Navigator.of(context).context;
  final unread = <HostThread>[];
  var left = threads;
  _Confirmed<T> done(T? answer) => (
    confirmed: answer == null ? const [] : left,
    answer: answer,
    unread: unread,
  );
  T? answer;
  DeletedAgents? told;
  while (true) {
    final failures = await state.reread(left);
    if (failures.isNotEmpty) {
      unreadable(failures);
      unread.addAll(failures.keys);
      left = [
        for (final listed in left)
          if (!failures.containsKey(listed)) listed,
      ];
    }
    final shown = context.mounted ? context : page;
    if (left.isEmpty || !shown.mounted) return done(null);
    final agents = deletedAgents(state, left);
    if (told != null && coversDeleted(told, agents)) return done(answer);
    if (told == null && !asksBeforeDelete(state, left)) return done(unasked);
    answer = await ask(shown, left, agents);
    if (answer == null) return done(null);
    told = agents;
  }
}

class const _DeleteThreadDialog({
  required final SessionState state,
  required final HostThread listed,
  required final List<String> warnings,
}) extends StatefulWidget {
  @override
  State<_DeleteThreadDialog> createState() => _DeleteThreadDialogState();
}

class _DeleteThreadDialogState() extends State<_DeleteThreadDialog> {
  late bool? _onlyInWorktree = widget.listed.thread.worktree == null
      ? false
      : null;
  var _deleteWorktree = false;

  @override
  void initState() {
    super.initState();
    if (widget.listed.thread.worktree != null) unawaited(_askWorktree());
  }

  Future<void> _askWorktree() async {
    final listed = widget.listed;
    try {
      final only = await widget.state.onlySessionInWorktree(listed);
      if (mounted) setState(() => _onlyInWorktree = only);
    } on Object catch (error) {
      if (!mounted) return;
      widget.state.notify(.error, 'Could not delete the thread: $error');
      Navigator.of(context).pop();
    }
  }

  @override
  Widget build(BuildContext context) {
    final thread = widget.listed.thread;
    final only = _onlyInWorktree;
    return ActionDialog(
      title: 'Delete thread “${thread.title}”?',
      irreversible: true,
      actions: [
        DangerButton(
          label: 'Delete thread',
          disabledReason: only == null ? 'Loading…' : null,
          onPressed: only == null
              ? null
              : () => Navigator.of(context).pop(_deleteWorktree),
        ),
      ],
      children: [
        Text(
          'This permanently clears conversation history for this thread.',
          style: DangerDialog.text(context),
        ),
        for (final warning in widget.warnings)
          Text(warning, style: DangerDialog.text(context)),
        if (only == null) const LoadingRow(),
        if (only ?? false)
          CheckboxListTile(
            contentPadding: .zero,
            controlAffinity: .leading,
            value: _deleteWorktree,
            onChanged: (value) =>
                setState(() => _deleteWorktree = value ?? false),
            title: const Text('Also delete the worktree'),
            subtitle: Text(
              'This thread is the only one linked to this worktree:\n'
              '${thread.worktree}',
              style: DangerDialog.text(context),
            ),
          ),
      ],
    );
  }
}

Future<void> exportSessionRecord(
  SessionState state,
  ThreadSession thread,
) async {
  final folder = await thread.exportRecord(
    host: Platform.localHostname,
    day: _localDay(.now()),
  );
  if (folder != null) await openInFileManager(state, folder);
}

String _localDay(DateTime now) =>
    '${now.year.toString().padLeft(4, '0')}-'
    '${now.month.toString().padLeft(2, '0')}-'
    '${now.day.toString().padLeft(2, '0')}';

Future<void> openInFileManager(SessionState state, String path) =>
    _openWithSystem(state, path);

bool canOpenInBrowser(String url) => switch (Uri.tryParse(url)) {
  final uri? => browserIsWeb(uri),
  null => false,
};

Future<void> openInBrowser(SessionState state, String url) async {
  if (!canOpenInBrowser(url)) {
    state.notify(.error, 'Could not open $url: not a web page.');
    return;
  }
  await _openWithSystem(state, url);
}

VoidCallback? openerOf(SessionState state, Uri url) {
  final address = '$url';
  final elsewhere = state.thread.address != null && browserIsLoopback(url);
  return elsewhere || !canOpenInBrowser(address)
      ? null
      : () => unawaited(openInBrowser(state, address));
}

Future<void> openLink(SessionState state, String url) async {
  if (!Links.openedInApp(url)) await openInBrowser(state, url);
}

Future<void> _openWithSystem(SessionState state, String target) async {
  try {
    final result = await systemOpen(target);
    if (result.exitCode != 0) {
      state.notify(.error, 'Could not open $target: ${result.stderr}');
    }
  } on ProcessException catch (error) {
    state.notify(.error, 'Could not open $target: ${error.message}');
  }
}
