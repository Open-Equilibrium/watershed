import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../double_tap.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/files.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'editor_links.dart';
import 'file_breadcrumbs.dart';

@immutable
class FileMention {
  const FileMention(this.text);

  final String text;
}

String fileMention(String path) => '@$path';

String withMention(String typed, String mention) {
  final boundary = typed.isEmpty || typed.endsWith(' ') || typed.endsWith('\n')
      ? ''
      : ' ';
  return '$typed$boundary$mention ';
}

String revealLabel(String kind) => switch (kind) {
  'finder' => 'Reveal in Finder',
  'file-explorer' => 'Reveal in File Explorer',
  _ => 'Reveal in Files',
};

String baseName(String path) => path.substring(path.lastIndexOf('/') + 1);

int _byName(BridgePathEntry a, BridgePathEntry b) {
  if (a.directory != b.directory) return a.directory ? -1 : 1;
  return baseName(a.path)
      .toLowerCase()
      .compareTo(baseName(b.path).toLowerCase());
}

typedef TreeRow = ({BridgePathEntry entry, int depth});

class FolderTree extends ChangeNotifier {
  FolderTree(this._session) {
    unawaited(_load(''));
  }

  SessionBackend _session;
  final _children = <String, List<BridgePathEntry>>{};
  final _open = <String>{};
  var _expandAll = false;
  var _failed = false;
  var _disposed = false;

  bool get unavailable => _failed && !_children.containsKey('');

  bool get folded => _open.isEmpty;

  bool isOpen(String folder) => _open.contains(folder);

  List<TreeRow> get rows => _under('', 0);

  List<TreeRow> _under(String directory, int depth) => [
    for (final entry in _children[directory] ?? const <BridgePathEntry>[]) ...[
      (entry: entry, depth: depth),
      if (entry.directory && _open.contains(entry.path))
        ..._under(entry.path, depth + 1),
    ],
  ];

  void follow(SessionBackend session) {
    _session = session;
    _children.clear();
    _open.clear();
    unawaited(_load(''));
  }

  Future<List<BridgePathEntry>> read(String folder) async =>
      (await _session.listFiles(folder.isEmpty ? null : folder)).entries
          .toList()
        ..sort(_byName);

  Future<void> _load(String folder) async {
    final from = _session;
    try {
      final entries = await read(folder);
      if (_disposed || from != _session) return;
      _children[folder] = entries;
      _failed = false;
      if (_expandAll) _expand(entries);
    } on Object {
      if (_disposed || from != _session) return;
      _failed = true;
    }
    notifyListeners();
  }

  void _expand(List<BridgePathEntry> entries) {
    for (final entry in entries) {
      if (!entry.directory || entry.ignored) continue;
      _open.add(entry.path);
      final known = _children[entry.path];
      known == null ? unawaited(_load(entry.path)) : _expand(known);
    }
  }

  void toggleAll() {
    _expandAll = !_expandAll && _open.isEmpty;
    _expandAll ? _expand(_children[''] ?? const []) : _open.clear();
    notifyListeners();
  }

  void toggle(String folder) {
    if (!_open.remove(folder)) _reveal(folder);
    notifyListeners();
  }

  void _reveal(String folder) {
    _open.add(folder);
    if (!_children.containsKey(folder)) unawaited(_load(folder));
  }

  void show(String folder) {
    for (final path in {...foldersOf(folder), folder}) {
      if (path.isNotEmpty) _reveal(path);
    }
    notifyListeners();
  }

  void refresh() {
    for (final folder in {'', ..._open}) {
      unawaited(_load(folder));
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

class FileTree extends StatefulWidget {
  const FileTree({
    super.key,
    required this.folders,
    required this.selected,
    required this.session,
    required this.links,
    required this.onOpen,
    required this.onKeep,
    required this.onSave,
    required this.onCopy,
    required this.onError,
    required this.onAddToChat,
  });

  final FolderTree folders;
  final String? selected;
  final SessionBackend session;
  final Future<EditorLinks?>? links;
  final ValueChanged<String> onOpen;
  final ValueChanged<String>? onKeep;
  final ValueChanged<String> onSave;
  final Future<void> Function(String text, String failure) onCopy;
  final ValueChanged<String> onError;
  final ValueChanged<String>? onAddToChat;

  @override
  State<FileTree> createState() => _FileTreeState();
}

class _FileTreeState extends State<FileTree> {
  static const _indent = 14.0;

  final _picked = <String>{};
  final _taps = DoubleTap();
  String? _anchor;
  late Future<BridgeFileShell?> _shell = _readShell();

  Future<BridgeFileShell?> _readShell() => widget.session
      .fileShell()
      .then<BridgeFileShell?>((shell) => shell, onError: (Object _) => null);

  @override
  void didUpdateWidget(FileTree old) {
    super.didUpdateWidget(old);
    if (old.session == widget.session) return;
    _shell = _readShell();
    _picked.clear();
    _anchor = null;
  }

  @override
  void dispose() {
    _taps.dispose();
    super.dispose();
  }

  Future<void> _openPath(
    String path,
    String editor,
    String failure, {
    bool reveal = false,
  }) async {
    try {
      await widget.session.openPath(path, editor, reveal: reveal);
    } on Object catch (error) {
      if (mounted) widget.onError('$failure. $error');
    }
  }

  Future<void> _menu(BridgePathEntry entry, Offset at) async {
    final shell = await _shell;
    final local = widget.links != null;
    final editors = (await widget.links)?.editors ?? const <String>[];
    if (!mounted) return;
    final path = entry.path;
    final manager = editors.contains('file-manager');
    final others = [...editors.where((editor) => editor != 'file-manager')];
    final reveal = local ? shell?.reveal : null;
    final opens = local && (manager || others.isNotEmpty) || reveal != null;
    final chosen = await showContextMenu<VoidCallback>(
      context,
      at,
      (choose) => [
        if (local && manager)
          MenuRow(
            label: 'Open',
            onTap: () => choose(
              () => _openPath(path, 'file-manager', 'Could not open file'),
            ),
          ),
        if (reveal != null)
          MenuRow(
            label: revealLabel(reveal),
            onTap: () => choose(
              () => _openPath(
                path,
                'file-manager',
                'Unable to reveal file',
                reveal: true,
              ),
            ),
          ),
        if (local && others.isNotEmpty)
          MenuRow.submenu(
            label: 'Open with',
            submenu: [
              for (final editor in others)
                MenuRow(
                  label: editorName(editor),
                  onTap: () => choose(
                    () => _openPath(
                      path,
                      editor,
                      'Could not open in ${editorName(editor)}',
                    ),
                  ),
                ),
            ],
          ),
        if (opens) const MenuDivider(),
        if (!entry.directory)
          MenuRow(
            label: 'Download',
            onTap: () => choose(() => widget.onSave(path)),
          ),
        if (shell != null)
          MenuRow(
            label: 'Copy path',
            onTap: () => choose(
              () =>
                  widget.onCopy('${shell.folder}/$path', 'Failed to copy path'),
            ),
          ),
        MenuRow(
          label: 'Copy mention',
          onTap: () => choose(
            () => widget.onCopy(fileMention(path), 'Failed to copy mention'),
          ),
        ),
        if (widget.onAddToChat case final add?)
          MenuRow(
            label: 'Add to chat',
            onTap: () => choose(() => add(fileMention(path))),
          ),
      ],
    );
    chosen?.call();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.folders,
    builder: (context, _) => _build(context),
  );

  Widget _build(BuildContext context) {
    final ws = context.ws;
    if (widget.folders.unavailable) {
      return Center(
        child: Text(
          'Files are unavailable.',
          style: TextStyle(color: ws.textMuted),
        ),
      );
    }
    final rows = widget.folders.rows;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            LiquidIconButton(
              icon: LucideIcons.refreshCw,
              tooltip: 'Refresh workspace files',
              onPressed: widget.folders.refresh,
            ),
            if (rows.any((row) => row.entry.directory))
              LiquidIconButton(
                icon: widget.folders.folded
                    ? LucideIcons.chevronsUpDown
                    : LucideIcons.chevronsDownUp,
                tooltip: widget.folders.folded
                    ? 'Expand all folders'
                    : 'Collapse all folders',
                onPressed: widget.folders.toggleAll,
              ),
          ],
        ),
        Expanded(child: _treeRows(context, rows)),
      ],
    );
  }

  Widget _treeRows(BuildContext context, List<TreeRow> rows) {
    final ws = context.ws;
    return ListView.builder(
      itemCount: rows.length,
      itemBuilder: (context, index) {
        final (:entry, :depth) = rows[index];
        final name = baseName(entry.path);
        final dragged = _picked.contains(entry.path)
            ? [
                for (final row in rows)
                  if (_picked.contains(row.entry.path)) row.entry.path,
              ]
            : [entry.path];
        return Draggable<FileMention>(
          affinity: Axis.horizontal,
          data: FileMention(dragged.map(fileMention).join(' ')),
          onDragEnd: (_) => setState(_picked.clear),
          feedback: Material(
            color: ws.surface,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            child: Padding(
              padding: const EdgeInsets.all(WsMetrics.space2),
              child: Text(
                dragged.length == 1 ? name : plural(dragged.length, 'file'),
                style: TextStyle(color: ws.text),
              ),
            ),
          ),
          child: GestureDetector(
            onSecondaryTapUp: (details) =>
                unawaited(_menu(entry, details.globalPosition)),
            child: _row(context, entry, depth, name, rows),
          ),
        );
      },
    );
  }

  void _tap(BridgePathEntry entry, List<TreeRow> rows) {
    final keys = HardwareKeyboard.instance;
    final paths = [for (final row in rows) row.entry.path];
    final from = _anchor == null ? -1 : paths.indexOf(_anchor!);
    final to = paths.indexOf(entry.path);
    if (keys.isShiftPressed && from >= 0 && to >= 0) {
      setState(
        () => _picked
          ..clear()
          ..addAll(paths.sublist(math.min(from, to), math.max(from, to) + 1)),
      );
      return;
    }
    if (keys.isMetaPressed || keys.isControlPressed) {
      setState(() {
        if (!_picked.remove(entry.path)) _picked.add(entry.path);
        _anchor = entry.path;
      });
      return;
    }
    setState(() {
      _picked
        ..clear()
        ..add(entry.path);
      _anchor = entry.path;
    });
    if (entry.directory) return widget.folders.toggle(entry.path);
    if (_taps.follows(entry.path)) return widget.onKeep?.call(entry.path);
    widget.onOpen(entry.path);
  }

  Widget _row(
    BuildContext context,
    BridgePathEntry entry,
    int depth,
    String name,
    List<TreeRow> rows,
  ) {
    final ws = context.ws;
    final selected =
        _picked.contains(entry.path) ||
        (!entry.directory && entry.path == widget.selected);
    return InkWell(
      onTap: () => _tap(entry, rows),
      child: Container(
        height: WsMetrics.rowMenu,
        padding: EdgeInsets.only(
          left: WsMetrics.space3 + depth * _indent,
          right: WsMetrics.space3,
        ),
        color: selected ? ws.selected : null,
        child: Row(
          children: [
            if (entry.directory)
              Icon(
                widget.folders.isOpen(entry.path)
                    ? LucideIcons.chevronDown
                    : LucideIcons.chevronRight,
                size: WsMetrics.iconMd,
                color: ws.textFaint,
              )
            else
              const SizedBox(width: WsMetrics.iconMd),
            const SizedBox(width: WsMetrics.space2),
            Icon(
              entry.directory ? LucideIcons.folder : LucideIcons.file,
              size: WsMetrics.iconMd,
              color: ws.textMuted,
            ),
            const SizedBox(width: WsMetrics.space2),
            Expanded(
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: entry.ignored ? ws.textFaint : ws.text),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
