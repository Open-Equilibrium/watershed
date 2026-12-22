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
import 'file_find.dart';
import 'file_password.dart';
import 'file_preview.dart';
import 'file_text.dart';
import 'file_tree.dart' show baseName;
import 'preview_failure.dart';
import 'sealed_engine.dart';
import 'sealed_preview.dart';

const _kinds = ['.zip', '.jar', '.tar', '.gz', '.tgz', '.dmg'];
const _textBytes = 1024 * 1024;
const _openLimit = Duration(seconds: 30);
const _entryLimit = Duration(seconds: 15);
const _headBytes = 512;
const _policy = "img-src blob:; style-src 'unsafe-inline'; ";
const _style = 'main{padding:12px}img{display:block;max-width:100%}';

bool isArchive(String path) => _kinds.any(path.toLowerCase().endsWith);

bool _isDiskImage(String path) => path.toLowerCase().endsWith('.dmg');

class ArchiveRow {
  ArchiveRow(this.name, {required this.directory});

  final String name;
  final bool directory;
  late final _sorted = name.toLowerCase();
  int size = 0;
  int? at;
  String? modified;
  String? link;
}

class _Entry {
  _Entry(this.at, EngineMessage read)
    : path = read['path']! as String,
      size = (read['size']! as num).toInt(),
      directory = read['directory'] == true,
      modified = read['modified'] as String?,
      link = read['link'] as String?;

  final int at;
  final String path;
  final int size;
  final bool directory;
  final String? modified;
  final String? link;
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

class ArchivePreview extends StatefulWidget {
  const ArchivePreview({
    super.key,
    required this.session,
    required this.path,
    required this.find,
    required this.wrap,
  });

  final SessionBackend session;
  final String path;
  final FileFind find;
  final bool wrap;

  @override
  State<ArchivePreview> createState() => _ArchivePreviewState();
}

class _ArchivePreviewState extends State<ArchivePreview> with SealedPreview {
  int? _size;
  List<_Entry>? _entries;
  String? _volume;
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

  Future<({int size, Uint8List? bytes})> _read() async {
    if (_isDiskImage(widget.path)) {
      try {
        final head = await widget.session.readAssetPart(
          widget.path,
          0,
          _headBytes,
        );
        return (size: head.size, bytes: null);
      } on Object {
        if (!mounted) rethrow;
      }
    }
    final BridgeFileAsset(:bytes) = await widget.session.readAsset(widget.path);
    return (size: bytes.length, bytes: bytes);
  }

  Future<void> _open() async {
    try {
      final (:size, :bytes) = await _read();
      _size = size;
      await begin(
        sealedEngineDocument(
          scripts: ['unpack', 'disk', 'image_size', 'archive'],
          start: 'startArchive',
          options: {'name': baseName(widget.path), 'size': size},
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

  Future<void> _fetch(int id, int offset, int length) async {
    String? content;
    try {
      final part = await widget.session.readAssetPart(
        widget.path,
        offset,
        length,
      );
      content = base64Encode(part.bytes);
    } on Object {
      content = null;
    }
    engine?.call('fetched', [id, content]);
  }

  @override
  void answered(EngineMessage message) {
    if (message['type'] == 'fetch') {
      if (_entries == null) {
        within(_openLimit);
      } else if (_awaited) {
        within(_entryLimit);
      }
      unawaited(
        _fetch(
          (message['id']! as num).toInt(),
          (message['offset']! as num).toInt(),
          (message['length']! as num).toInt(),
        ),
      );
      return;
    }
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
          _volume = message['volume'] as String?;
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
        ..modified = entry.modified
        ..link = entry.link;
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
        shown?.path ??
        (_folder.isNotEmpty ? _folder : _volume ?? 'Archive contents');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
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
              Expanded(
                child: Text(
                  heading,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: smallStyle(context.ws.text),
                ),
              ),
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

class _ArchiveFolder extends StatelessWidget {
  const _ArchiveFolder({super.key, required this.rows, required this.onOpen});

  final List<ArchiveRow> rows;
  final ValueChanged<ArchiveRow> onOpen;

  static Widget _columns(
    Widget name,
    String size,
    String date,
    TextStyle style,
  ) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        Expanded(child: name),
        SizedBox(
          width: 80,
          child: Text(size, textAlign: TextAlign.end, style: style),
        ),
        SizedBox(
          width: 96,
          child: Text(date, textAlign: TextAlign.end, style: style),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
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
              Flexible(
                child: Text.rich(
                  TextSpan(
                    text: row.name,
                    children: [
                      if (row.link case final link?)
                        TextSpan(text: ' → $link', style: muted),
                    ],
                  ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: smallStyle(ws.text),
                ),
              ),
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

class _ArchiveFile extends StatelessWidget {
  const _ArchiveFile({
    super.key,
    required this.path,
    required this.size,
    required this.bytes,
    required this.find,
    required this.wrap,
  });

  final String path;
  final int size;
  final Uint8List bytes;
  final FileFind find;
  final bool wrap;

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
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (size > _textBytes)
          const PreviewNotice('Preview limited to the first 1 MB.'),
        Expanded(
          child: FileText(
            path: path,
            text: text,
            line: null,
            opens: 0,
            wrap: wrap,
            find: find,
          ),
        ),
      ],
    );
  }
}
