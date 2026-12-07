import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../highlight.dart';
import '../rust/api/files.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'file_preview.dart';

class FilesController extends ChangeNotifier {
  String? path;
  int? line;

  void open(String path, {int? line}) {
    this.path = path;
    this.line = line;
    notifyListeners();
  }
}

bool _isMarkdown(String path) {
  final lower = path.toLowerCase();
  return lower.endsWith('.md') || lower.endsWith('.markdown');
}

const _imageExtensions = ['.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp'];

bool _isImage(String path) {
  final lower = path.toLowerCase();
  return _imageExtensions.any(lower.endsWith);
}

bool _isPdf(String path) => path.toLowerCase().endsWith('.pdf');

String _baseName(String path) => path.substring(path.lastIndexOf('/') + 1);

int _byName(BridgePathEntry a, BridgePathEntry b) {
  if (a.directory != b.directory) return a.directory ? -1 : 1;
  return _baseName(a.path)
      .toLowerCase()
      .compareTo(_baseName(b.path).toLowerCase());
}

class FilesPanel extends StatefulWidget {
  const FilesPanel({
    super.key,
    required this.session,
    required this.files,
    required this.onSaved,
    required this.onError,
  });

  final SessionBackend session;
  final FilesController files;
  final ValueChanged<String> onSaved;
  final ValueChanged<String> onError;

  @override
  State<FilesPanel> createState() => _FilesPanelState();
}

class _FilesPanelState extends State<FilesPanel> {
  static const _gutter = 44.0;
  static const _indent = 14.0;

  final _children = <String, List<BridgePathEntry>>{};
  final _open = <String>{};
  final _code = ScrollController();
  Future<BridgeFileContents>? _reading;
  Future<BridgeFileAsset>? _asset;
  bool _pdf = false;
  int? _pendingLine;
  bool _unavailable = false;

  @override
  void initState() {
    super.initState();
    widget.files.addListener(_opened);
    unawaited(_load(''));
    if (widget.files.path != null) _opened();
  }

  @override
  void didUpdateWidget(FilesPanel old) {
    super.didUpdateWidget(old);
    if (old.files != widget.files) {
      old.files.removeListener(_opened);
      widget.files.addListener(_opened);
    }
  }

  @override
  void dispose() {
    widget.files.removeListener(_opened);
    _code.dispose();
    super.dispose();
  }

  Future<void> _load(String directory) async {
    try {
      final listing = await widget.session.listFiles(
        directory.isEmpty ? null : directory,
      );
      if (!mounted) return;
      setState(() {
        _children[directory] = listing.entries.toList()..sort(_byName);
        _unavailable = false;
      });
    } on Object {
      if (mounted) setState(() => _unavailable = true);
    }
  }

  void _opened() {
    final path = widget.files.path;
    if (path == null || !mounted) return;
    _pendingLine = widget.files.line;
    final binary = _isImage(path) || _isPdf(path);
    final reading = binary ? null : widget.session.readFile(path);
    final asset = binary ? widget.session.readAsset(path) : null;
    setState(() {
      _reading = reading;
      _asset = asset;
      _pdf = _isPdf(path);
    });
  }

  Future<void> _save(String path) async {
    try {
      final where = await widget.session.saveFile(path);
      if (mounted) widget.onSaved(where);
    } on Object catch (error) {
      if (mounted) {
        widget.onError('Could not save $path: $error');
      }
    }
  }

  void _toggle(BridgePathEntry folder) {
    if (_open.remove(folder.path)) {
      setState(() {});
      return;
    }
    _open.add(folder.path);
    if (!_children.containsKey(folder.path)) unawaited(_load(folder.path));
    setState(() {});
  }

  List<({BridgePathEntry entry, int depth})> _rows(
    String directory,
    int depth,
  ) => [
    for (final entry in _children[directory] ?? const <BridgePathEntry>[]) ...[
      (entry: entry, depth: depth),
      if (entry.directory && _open.contains(entry.path))
        ..._rows(entry.path, depth + 1),
    ],
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LayoutBuilder(
      builder: (context, box) => Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(width: box.maxWidth * 0.4, child: _tree(context)),
          Container(width: 1, color: ws.border),
          Expanded(child: _preview(context)),
        ],
      ),
    );
  }

  Widget _tree(BuildContext context) {
    final ws = context.ws;
    if (_unavailable && !_children.containsKey('')) {
      return Center(
        child: Text(
          'Files are unavailable.',
          style: TextStyle(color: ws.textMuted),
        ),
      );
    }
    final rows = _rows('', 0);
    return ListView.builder(
      itemCount: rows.length,
      itemBuilder: (context, index) {
        final (:entry, :depth) = rows[index];
        final selected = !entry.directory && entry.path == widget.files.path;
        final name = _baseName(entry.path);
        return InkWell(
          onTap: () =>
              entry.directory ? _toggle(entry) : widget.files.open(entry.path),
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
                    _open.contains(entry.path)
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
                    style: TextStyle(
                      color: entry.ignored ? ws.textFaint : ws.text,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _preview(BuildContext context) {
    final reading = _reading;
    final asset = _asset;
    if (asset != null) return _assetPreview(asset);
    if (reading == null) {
      return Center(
        child: Text(
          'Select a file to preview it.',
          style: TextStyle(color: context.ws.textMuted),
        ),
      );
    }
    return FutureBuilder<BridgeFileContents>(
      future: reading,
      builder: (context, snapshot) {
        if (snapshot.hasError) return unavailableFilePreview(context);
        final file = snapshot.data;
        if (file == null) return const Center(child: LoadingRow());
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space2,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      file.path,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: context.ws.textMuted,
                      ),
                    ),
                  ),
                  GhostButton(
                    label: 'Save file',
                    icon: LucideIcons.download,
                    onPressed: () => unawaited(_save(file.path)),
                  ),
                ],
              ),
            ),
            Expanded(
              child: _isMarkdown(file.path)
                  ? SingleChildScrollView(
                      padding: const EdgeInsets.all(WsMetrics.space3),
                      child: MarkdownView(text: file.text, chat: true),
                    )
                  : _codeView(context, file),
            ),
          ],
        );
      },
    );
  }

  Widget _assetPreview(Future<BridgeFileAsset> asset) =>
      FutureBuilder<BridgeFileAsset>(
        future: asset,
        builder: (context, snapshot) {
          if (snapshot.hasError) return unavailableFilePreview(context);
          final file = snapshot.data;
          if (file == null) return const Center(child: LoadingRow());
          if (_pdf) return PdfPreview(bytes: file.bytes);
          return SingleChildScrollView(
            padding: const EdgeInsets.all(WsMetrics.space3),
            child: Image.memory(
              file.bytes,
              key: const Key('file image'),
              fit: BoxFit.contain,
              errorBuilder: (context, error, stack) =>
                  unavailableFilePreview(context),
            ),
          );
        },
      );

  Widget _codeView(BuildContext context, BridgeFileContents file) {
    final ws = context.ws;
    final lines = file.text.split('\n');
    final language = languageOf(file.path);
    final style = monoStyle(context);
    final longest = lines.reduce((a, b) => b.length > a.length ? b : a);
    final measure = TextPainter(
      text: TextSpan(text: longest, style: style),
      textDirection: TextDirection.ltr,
    )..layout();
    final width = _gutter + WsMetrics.space3 + measure.width + WsMetrics.space3;
    measure.dispose();
    final line = _pendingLine;
    _pendingLine = null;
    if (line != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!_code.hasClients) return;
        final offset = (line - 1) * WsMetrics.lhMono;
        _code.jumpTo(
          offset.clamp(0.0, _code.position.maxScrollExtent).toDouble(),
        );
      });
    }
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: SizedBox(
        width: width,
        child: ListView.builder(
          controller: _code,
          itemExtent: WsMetrics.lhMono,
          itemCount: lines.length,
          itemBuilder: (context, index) => ColoredBox(
            color: index + 1 == line ? ws.accentSubtle : Colors.transparent,
            child: Row(
              children: [
                SizedBox(
                  width: _gutter,
                  child: Text(
                    '${index + 1}',
                    textAlign: TextAlign.right,
                    style: style.copyWith(color: ws.textFaint),
                  ),
                ),
                const SizedBox(width: WsMetrics.space3),
                Text.rich(
                  highlight(context, lines[index], language: language),
                  maxLines: 1,
                  softWrap: false,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
