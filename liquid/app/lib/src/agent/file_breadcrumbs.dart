import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef FolderReader = Future<List<BridgePathEntry>> Function(String folder);

String _name(String path, String project) =>
    path.isEmpty ? project : path.substring(path.lastIndexOf('/') + 1);

String _parent(String path) =>
    path.contains('/') ? path.substring(0, path.lastIndexOf('/')) : '';

List<String> foldersOf(String path) => [
  '',
  for (var at = path.indexOf('/'); at >= 0; at = path.indexOf('/', at + 1))
    path.substring(0, at),
];

class FileBreadcrumbs extends StatelessWidget {
  const FileBreadcrumbs({
    super.key,
    required this.project,
    required this.path,
    required this.read,
    required this.onFolder,
    required this.onOpen,
  });

  final String project;
  final String path;
  final FolderReader read;
  final ValueChanged<String> onFolder;
  final ValueChanged<String> onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      container: true,
      label: 'File path',
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        reverse: true,
        child: Row(
          children: [
            for (final folder in foldersOf(path)) ...[
              ChromeButton(
                label: _name(folder, project),
                tooltip: folder.isEmpty ? project : folder,
                onPressed: () => onFolder(folder),
                builder: (context, over, focused) => FocusRing(
                  shown: focused,
                  shape: const RoundedRectangleBorder(),
                  child: Text(
                    _name(folder, project),
                    style: smallStyle(over ? ws.text : ws.textMuted),
                  ),
                ),
              ),
              _FolderMenu(
                key: ValueKey((folder, path)),
                crumbs: this,
                root: folder,
              ),
            ],
            Tooltip(
              message: path,
              child: Text(
                _name(path, project),
                style: smallStyle(ws.text, WsMetrics.fwMedium),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _FolderMenu extends StatefulWidget {
  const _FolderMenu({super.key, required this.crumbs, required this.root});

  final FileBreadcrumbs crumbs;
  final String root;

  @override
  State<_FolderMenu> createState() => _FolderMenuState();
}

class _FolderMenuState extends State<_FolderMenu> {
  final _changed = ValueNotifier(0);
  late String _folder = widget.root;
  List<BridgePathEntry>? _entries;
  var _failed = false;

  @override
  void dispose() {
    _changed.dispose();
    super.dispose();
  }

  Future<void> _show(String folder) async {
    _folder = folder;
    _entries = null;
    _failed = false;
    _changed.value++;
    try {
      final read = await widget.crumbs.read(folder);
      if (!mounted || folder != _folder) return;
      _entries = read;
    } on Object {
      if (!mounted || folder != _folder) return;
      _failed = true;
    }
    _changed.value++;
  }

  List<MenuEntry> _rows(ValueChanged<String> choose) {
    final entries = _entries;
    final crumbs = widget.crumbs;
    return [
      if (_folder != widget.root) ...[
        MenuRow(
          icon: LucideIcons.arrowLeft,
          label: 'Back to ${_name(_parent(_folder), crumbs.project)}',
          onTap: () => unawaited(_show(_parent(_folder))),
        ),
        const MenuDivider(),
      ],
      if (_failed)
        MenuRow(
          icon: LucideIcons.refreshCw,
          label: 'Retry loading folder',
          onTap: () => unawaited(_show(_folder)),
        )
      else if (entries == null)
        const MenuRow(label: 'Loading folder…', disabledReason: 'Loading')
      else if (entries.isEmpty)
        const MenuRow(label: 'This folder is empty.', disabledReason: 'Empty')
      else
        for (final entry in entries)
          MenuRow(
            icon: entry.directory ? LucideIcons.folder : LucideIcons.file,
            label: _name(entry.path, crumbs.project),
            trailing: entry.directory
                ? Icon(
                    LucideIcons.chevronRight,
                    size: WsMetrics.iconSm,
                    color: context.ws.textFaint,
                  )
                : null,
            checked: entry.path == crumbs.path,
            onTap: entry.directory
                ? () => unawaited(_show(entry.path))
                : () => choose(entry.path),
          ),
    ];
  }

  @override
  Widget build(BuildContext context) => MenuButton<String>(
    listenable: _changed,
    onOpen: () => unawaited(_show(widget.root)),
    onSelected: widget.crumbs.onOpen,
    entries: _rows,
    trigger: (open) => ChromeButton(
      label: 'Browse ${_name(widget.root, widget.crumbs.project)}',
      onPressed: () => open?.call(),
      builder: (context, over, focused) => FocusRing(
        shown: focused,
        shape: const RoundedRectangleBorder(),
        child: Icon(
          LucideIcons.chevronRight,
          size: WsMetrics.iconMd,
          color: over ? context.ws.text : context.ws.textFaint,
        ),
      ),
    ),
  );
}
