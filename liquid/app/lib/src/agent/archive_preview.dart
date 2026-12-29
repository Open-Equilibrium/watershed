import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/files.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_editor.dart';
import 'file_find.dart';
import 'file_password.dart';
import 'file_preview.dart';
import 'file_tree.dart' show baseName;
import 'preview_failure.dart';
import 'sealed_engine.dart';
import 'sealed_preview.dart';

const _kinds = ['.zip', '.jar', '.tar', '.gz', '.tgz'];
const _textBytes = 1024 * 1024;
const _openLimit = Duration(seconds: 30);
const _entryLimit = Duration(seconds: 15);
const _policy = "img-src blob:; style-src 'unsafe-inline'; ";
const _style = 'main{padding:12px}img{display:block;max-width:100%}';

bool isArchive(String path) => _kinds.any(path.toLowerCase().endsWith);

class ArchiveRow(final String name, {required final bool directory}) {
  late final _sorted = name.toLowerCase();
  int size = 0;
  int? at;
  String? modified;
}

class _Entry(final int at, EngineMessage read) {
  this
    : path = read['path']! as String,
      size = (read['size']! as num).toInt(),
      directory = read['directory'] == true,
      modified = read['modified'] as String?;

  final String path;
  final int size;
  final bool directory;
  final String? modified;
}

int _after(String text, int at, {required int most}) {
  while (at < text.length && (text.codeUnitAt(at) ^ 0x30) <= most) {
    at++;
  }
  return at;
}

int compareNames(String left, String right) {
  var at = 0, beside = 0;
  while (at < left.length && beside < right.length) {
    final end = _after(left, at, most: 9);
    final endBeside = _after(right, beside, most: 9);
    if (end > at && endBeside > beside) {
      at = _after(left, at, most: 0);
      beside = _after(right, beside, most: 0);
      final longer = (end - at) - (endBeside - beside);
      if (longer != 0) return longer;
      for (; at < end; at++, beside++) {
        final order = left.codeUnitAt(at) - right.codeUnitAt(beside);
        if (order != 0) return order;
      }
      continue;
    }
    final order = left.codeUnitAt(at++) - right.codeUnitAt(beside++);
    if (order != 0) return order;
  }
  return (left.length - at) - (right.length - beside);
}

String _date(String? modified) {
  final at = DateTime.tryParse(modified ?? '');
  return at == null ? '-' : formatDate(at.toLocal());
}

class const ArchivePreview({
  super.key,
  required final SessionBackend session,
  required final String path,
  required final FileFind find,
  required final bool wrap,
}) extends StatefulWidget {
  @override
  State<ArchivePreview> createState() => _ArchivePreviewState();
}

class _ArchivePreviewState() extends State<ArchivePreview> with SealedPreview {
  int? _size;
  List<_Entry>? _entries;
  final _listed = <String, List<ArchiveRow>>{};
  var _folder = '';
  _Entry? _shown;
  Uint8List? _content;
  var _picture = false;
  bool? _incorrect;

  @override
  void initState() {
    super.initState();
    _open();
  }

  Future<void> _open() async {
    try {
      final BridgeFileAsset(:bytes) = await widget.session.readAsset(
        widget.path,
      );
      _size = bytes.length;
      await begin(
        sealedEngineDocument(
          scripts: ['unpack', 'image_size', 'archive'],
          start: 'startArchive',
          options: {'name': baseName(widget.path)},
          bytes: bytes,
          policy: _policy,
          style: _style,
        ),
        within: _openLimit,
      );
    } on Object catch (error) {
      fail(error);
    }
  }

  @override
  void answered(EngineMessage message) {
    if (message['type'] == 'entry' &&
        (!_awaited || message['at'] != _shown!.at)) {
      return;
    }
    arrived();
    setState(() {
      switch (message['failed']) {
        case 'password-required':
          _incorrect = false;
        case 'password-incorrect':
          _incorrect = true;
        case final String code:
          failure = previewFailure(code);
        case _ when message['picture'] == true:
          _picture = true;
        case _ when message['type'] == 'entry':
          _content = base64Decode(message['content']! as String);
        case _:
          _entries = [
            for (final (at, entry) in (message['entries']! as List).indexed)
              _Entry(at, entry as EngineMessage),
          ];
      }
    });
  }

  bool get _awaited =>
      _shown != null &&
      _content == null &&
      !_picture &&
      _incorrect == null &&
      failure == null;

  void _show(_Entry entry, {String? password}) {
    final engine = this.engine;
    if (engine == null) return;
    setState(() {
      _shown = entry;
      _content = null;
      _picture = false;
      _incorrect = null;
      failure = null;
    });
    within(_entryLimit);
    engine.call('read', [entry.at, password]);
  }

  void _back() {
    widget.find.clear();
    if (engine != null) arrived();
    if (_picture) engine?.call('clear', const []);
    setState(() {
      if (_shown == null) {
        final above = _folder.lastIndexOf('/', _folder.length - 2);
        _folder = _folder.substring(0, above + 1);
      }
      _shown = null;
      _content = null;
      _picture = false;
      _incorrect = null;
      if (engine != null) failure = null;
    });
  }

  List<ArchiveRow> _rows(List<_Entry> entries) {
    final rows = <(String, bool), ArchiveRow>{};
    for (final entry in entries) {
      if (!entry.path.startsWith(_folder)) continue;
      final rest = entry.path.substring(_folder.length);
      final slash = rest.indexOf('/');
      final name = slash < 0 ? rest : rest.substring(0, slash);
      if (name.isEmpty) continue;
      final directory = slash >= 0 || entry.directory;
      final row = rows.putIfAbsent((
        name,
        directory,
      ), () => ArchiveRow(name, directory: directory))..size += entry.size;
      if (slash >= 0) continue;
      row
        ..at = entry.at
        ..modified = entry.modified;
    }
    return rows.values.toList()..sort((a, b) {
      if (a.directory != b.directory) return a.directory ? -1 : 1;
      final order = compareNames(a._sorted, b._sorted);
      return order == 0 ? a.name.compareTo(b.name) : order;
    });
  }

  @override
  Widget build(BuildContext context) {
    final entries = _entries;
    if (entries == null) {
      return failure == null
          ? const Center(child: LoadingRow())
          : FailedPreview(failure!);
    }
    final shown = _shown;
    final heading =
        shown?.path ?? (_folder.isEmpty ? 'Archive contents' : _folder);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        PreviewBar(
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              LiquidIconButton(
                icon: LucideIcons.chevronLeft,
                tooltip: shown == null ? 'Parent folder' : 'Back to archive',
                disabledReason: 'This is the top folder',
                onPressed: shown == null && _folder.isEmpty ? null : _back,
              ),
              Expanded(child: OneLine(heading, smallStyle(context.ws.text))),
              Text(
                '${counted(entries.length, 'entry', 'entries')} · '
                '${formatBytes(_size!)}',
                style: smallStyle(context.ws.textMuted),
              ),
            ],
          ),
        ),
        Expanded(child: _body(entries)),
      ],
    );
  }

  Widget _body(List<_Entry> entries) {
    final shown = _shown;
    if (_incorrect case final incorrect? when shown != null) {
      return FilePassword(
        key: ValueKey((shown.at, incorrect)),
        incorrect: incorrect,
        onUnlock: (password) => _show(shown, password: password),
      );
    }
    if (failure case final failure?) return FailedPreview(failure);
    if (shown == null) {
      final rows = _listed[_folder] ??= _rows(entries);
      return _ArchiveFolder(
        key: PageStorageKey('${widget.path}:$_folder'),
        rows: rows,
        onOpen: (row) => row.directory
            ? setState(() => _folder = '$_folder${row.name}/')
            : _show(entries[row.at!]),
      );
    }
    if (engine case final engine? when _picture) return engine.view(shown.path);
    final content = _content;
    if (content == null) return const Center(child: LoadingRow());
    return _ArchiveFile(
      key: ObjectKey(content),
      path: shown.path,
      size: shown.size,
      bytes: content,
      find: widget.find,
      wrap: widget.wrap,
    );
  }
}

class const _ArchiveFolder({
  super.key,
  required final List<ArchiveRow> rows,
  required final ValueChanged<ArchiveRow> onOpen,
}) extends StatelessWidget {
  static Widget _columns(
    Widget name,
    String size,
    String date,
    TextStyle style,
  ) => Padding(
    padding: const .symmetric(horizontal: WsMetrics.space3),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        Expanded(child: name),
        SizedBox(
          width: 80,
          child: Text(size, textAlign: .end, style: style),
        ),
        SizedBox(
          width: 96,
          child: Text(date, textAlign: .end, style: style),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: WsMetrics.rowMenu,
          decoration: ruledBox(ws),
          child: _columns(
            Text('Name', style: muted),
            'Size',
            'Modified',
            muted,
          ),
        ),
        Expanded(
          child: rows.isEmpty
              ? Center(child: Text('This folder is empty.', style: muted))
              : ListView.builder(
                  itemCount: rows.length,
                  itemExtent: WsMetrics.rowMenu,
                  itemBuilder: (context, index) => _row(ws, muted, rows[index]),
                ),
        ),
      ],
    );
  }

  Widget _row(WsPalette ws, TextStyle muted, ArchiveRow row) => MergeSemantics(
    child: Semantics(
      button: true,
      child: InkWell(
        onTap: () => onOpen(row),
        child: _columns(
          Row(
            spacing: WsMetrics.space2,
            children: [
              Icon(
                row.directory ? LucideIcons.folder : LucideIcons.file,
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
              Flexible(child: OneLine(row.name, smallStyle(ws.text))),
            ],
          ),
          formatBytes(row.size),
          _date(row.modified),
          muted,
        ),
      ),
    ),
  );
}

class const _ArchiveFile({
  super.key,
  required final String path,
  required final int size,
  required final Uint8List bytes,
  required final FileFind find,
  required final bool wrap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final String text;
    try {
      text = startOfText(bytes, _textBytes);
      if (text.contains('\u0000')) throw const FormatException();
    } on FormatException {
      return const FailedPreview(
        'Only UTF-8 text and images can be opened inside an archive.',
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (size > _textBytes)
          const PreviewNotice('Preview limited to the first 1 MB.'),
        Expanded(
          child: FileEditor(
            path: path,
            text: text,
            line: null,
            opens: 0,
            find: find,
            wrap: wrap,
            readOnly: true,
          ),
        ),
      ],
    );
  }
}
