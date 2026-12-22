import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../terminal/thread_terminal.dart';
import '../theme/icons.dart';
import '../workspace/confirm_danger.dart';
import '../workspace/section/section_links.dart' show Links;
import 'chat_settings.dart';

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

class RowMenu extends StatefulWidget {
  const RowMenu({
    super.key,
    required this.actions,
    this.tools = const [],
    required this.builder,
  });

  final List<RowAction?> actions;

  final List<Widget> tools;

  final Widget Function(BuildContext context, Widget menu, bool shown) builder;

  @override
  State<RowMenu> createState() => _RowMenuState();
}

class _RowMenuState extends State<RowMenu> {
  bool _hovered = false;
  bool _focused = false;

  List<MenuEntry> _entries(ValueChanged<RowAction> choose) =>
      menuEntries(widget.actions, choose);

  Future<void> _open(Offset at) async {
    final chosen = await showContextMenu<RowAction>(context, at, _entries);
    chosen?.onSelected();
  }

  @override
  Widget build(BuildContext context) {
    final shown = _hovered || _focused;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onSecondaryTapUp: (details) => _open(details.globalPosition),
        child: widget.builder(context, _menu(shown), shown),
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
        mainAxisSize: MainAxisSize.min,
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
  if (state.chatSettings?.value.confirmArchive ?? false) {
    final confirmed = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'Archive thread “${listed.thread.title}”?',
        actions: [
          PrimaryButton(
            label: 'Archive thread',
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: const [],
      ),
    );
    if (confirmed != true) return;
  }
  await state.archive(listed, archived: true);
}

Future<bool> confirmCloseTerminal(
  BuildContext context,
  ChatSettingsController? settings,
  ThreadTerminal terminal,
) async =>
    !(settings?.value.confirmTerminalClose ?? true) ||
    await confirmDanger(
      context,
      title: 'Close terminal “${terminal.label}”?',
      action: 'Close terminal',
      text: 'This stops the running process and clears its history.',
    );

bool asksBeforeDelete(SessionState state) =>
    state.chatSettings?.value.confirmDelete ?? true;

Future<void> confirmDeleteSession(
  BuildContext context,
  SessionState state,
  HostThread listed,
) async {
  if (!asksBeforeDelete(state)) {
    await state.delete(listed, worktree: false);
    return;
  }
  final deleteWorktree = await showOwnedDialog<bool>(
    context: context,
    builder: (context) => _DeleteThreadDialog(state: state, listed: listed),
  );
  if (deleteWorktree == null || !context.mounted) return;
  await state.delete(listed, worktree: deleteWorktree);
}

class _DeleteThreadDialog extends StatefulWidget {
  const _DeleteThreadDialog({required this.state, required this.listed});

  final SessionState state;
  final HostThread listed;

  @override
  State<_DeleteThreadDialog> createState() => _DeleteThreadDialogState();
}

class _DeleteThreadDialogState extends State<_DeleteThreadDialog> {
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
      widget.state.notify(
        NoticeLevel.error,
        'Could not delete the thread: $error',
      );
      Navigator.of(context).pop();
    }
  }

  @override
  Widget build(BuildContext context) {
    final thread = widget.listed.thread;
    final only = _onlyInWorktree;
    return ActionDialog(
      title: 'Delete thread “${thread.title}”?',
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
        if (only == null) const LoadingRow(),
        if (only ?? false)
          CheckboxListTile(
            contentPadding: EdgeInsets.zero,
            controlAffinity: ListTileControlAffinity.leading,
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
    day: _localDay(DateTime.now()),
  );
  if (folder != null) await openInFileManager(state, folder);
}

String _localDay(DateTime now) =>
    '${now.year.toString().padLeft(4, '0')}-'
    '${now.month.toString().padLeft(2, '0')}-'
    '${now.day.toString().padLeft(2, '0')}';

@visibleForTesting
Future<ProcessResult> Function(String program, List<String> arguments)
runOpener = Process.run;

Future<void> openInFileManager(SessionState state, String path) =>
    _openWithSystem(state, path);

bool canOpenInBrowser(String url) =>
    url.startsWith('https://') || _isLoopbackHttp(url);

Future<void> openInBrowser(SessionState state, String url) async {
  if (!canOpenInBrowser(url)) {
    state.notify(NoticeLevel.error, 'Could not open $url: not an HTTPS page.');
    return;
  }
  await _openWithSystem(state, url);
}

Future<void> openLink(SessionState state, String url) async {
  if (!Links.openedInApp(url)) await openInBrowser(state, url);
}

bool _isLoopbackHttp(String url) {
  final uri = Uri.tryParse(url);
  return uri != null &&
      uri.scheme == 'http' &&
      const {'localhost', '127.0.0.1', '::1'}.contains(uri.host);
}

Future<ProcessResult> systemOpen(String target) =>
    runOpener(Platform.isMacOS ? 'open' : 'xdg-open', [target]);

Future<void> _openWithSystem(SessionState state, String target) async {
  try {
    final result = await systemOpen(target);
    if (result.exitCode != 0) {
      state.notify(
        NoticeLevel.error,
        'Could not open $target: ${result.stderr}',
      );
    }
  } on ProcessException catch (error) {
    state.notify(NoticeLevel.error, 'Could not open $target: ${error.message}');
  }
}
