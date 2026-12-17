import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../highlight.dart';
import '../menu.dart';
import '../rust/api/files.dart';
import '../rust/api/git.dart';
import '../rust/api/markdown.dart';
import '../rust/api/workspace.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'editor_links.dart';
import 'file_editor.dart';
import 'file_preview.dart';
import 'notebook_preview.dart';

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

class FilesController extends ChangeNotifier {
  String? path;
  int? line;
  int opens = 0;

  void open(String path, {int? line}) {
    this.path = path;
    this.line = line;
    opens++;
    notifyListeners();
  }
}

typedef _TreeRow = ({BridgePathEntry entry, int depth});

final renderMarkdown = ValueNotifier(true);

String? tickTask(String source, int task, bool done) {
  final markers = ChatMarkdown.tasks(source);
  final shown = ChatMarkdown.read(source).where(
    (item) =>
        item.kind == BridgePastedKind.paragraph &&
        (item.paragraph.style == BridgeTextStyle.todo ||
            item.paragraph.style == BridgeTextStyle.done),
  );
  if (shown.length != markers.length || task >= markers.length) return null;
  final at = markers[task] + 1;
  return source.replaceRange(at, at + 1, done ? 'x' : ' ');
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

bool _isNotebook(String path) => path.toLowerCase().endsWith('.ipynb');

const _officeExtensions = [
  'docx',
  'xlsx',
  'pptx',
  'odt',
  'ods',
  'odp',
  'rtf',
  'epub',
];

String? _officeExtension(String path) {
  final name = _baseName(path);
  final dot = name.lastIndexOf('.');
  if (dot <= 0) return null;
  final extension = name.substring(dot + 1);
  return _officeExtensions.contains(extension.toLowerCase()) ? extension : null;
}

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
    this.local = false,
    this.localHost,
    this.place,
    this.preferredEditor,
    this.onOpened,
    this.onAddToChat,
  });

  final SessionBackend session;
  final FilesController files;
  final ValueChanged<String> onSaved;
  final ValueChanged<String> onError;
  final bool local;
  final HostBackend? localHost;
  final String? place;
  final ValueGetter<String?>? preferredEditor;
  final ValueChanged<String>? onOpened;
  final ValueChanged<String>? onAddToChat;

  @override
  State<FilesPanel> createState() => _FilesPanelState();
}

class _FilesPanelState extends State<FilesPanel> {
  static const _gutter = 44.0;
  static const _indent = 14.0;

  final _children = <String, List<BridgePathEntry>>{};
  final _open = <String>{};
  final _code = ScrollController();
  Future<({SessionBackend from, BridgeFileContents file})>? _reading;
  Future<BridgeFileAsset>? _asset;
  bool _pdf = false;
  bool _notebook = false;
  String? _noPreview;
  final _unsaved = ValueNotifier(false);
  Future<Object?> _writes = Future.value();
  final _written = <String, String>{};
  late SessionBackend _readFrom = widget.session;
  VoidCallback? _flushEditor;
  int _diskVersion = 0;
  int? _pendingLine;
  final _picked = <String>{};
  String? _anchor;
  bool _unavailable = false;
  late Future<BridgeFileShell?> _shell = _readShell();
  late Future<EditorLinks?> _links = _readLinks();

  Future<BridgeFileShell?> _readShell() => widget.session
      .fileShell()
      .then<BridgeFileShell?>((shell) => shell, onError: (Object _) => null);

  Future<EditorLinks?> _readLinks() => EditorLinks.read(
    widget.session,
    local: widget.local,
    computer: widget.localHost,
    place: widget.place,
  ).then<EditorLinks?>((links) => links, onError: (Object _) => null);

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
    if (old.session != widget.session ||
        old.local != widget.local ||
        old.localHost != widget.localHost) {
      _shell = _readShell();
      _links = _readLinks();
    }
    if (old.session != widget.session) {
      _flushEditor?.call();
      _picked.clear();
      _anchor = null;
      _children.clear();
      _open.clear();
      _written.clear();
      _reading = null;
      _asset = null;
      _noPreview = null;
      unawaited(_load(''));
      if (widget.files.path != null) _opened();
    }
  }

  @override
  void dispose() {
    widget.files.removeListener(_opened);
    _code.dispose();
    _unsaved.dispose();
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
    _flushEditor?.call();
    _unsaved.value = false;
    _writes = _writes.then((_) => _written.remove(path));
    _readFrom = widget.session;
    final office = _officeExtension(path);
    if (office != null) {
      setState(() {
        _reading = null;
        _asset = null;
        _noPreview = office;
      });
      return;
    }
    final binary = _isImage(path) || _isPdf(path) || _isNotebook(path);
    final from = widget.session;
    final reading = binary
        ? null
        : _writes.then(
            (_) async => (from: from, file: await from.readFile(path)),
          );
    final asset = binary ? widget.session.readAsset(path) : null;
    setState(() {
      _reading = reading;
      _asset = asset;
      _noPreview = null;
      _pdf = _isPdf(path);
      _notebook = _isNotebook(path);
    });
  }

  void _showDisk(SessionBackend from, BridgeFileContents file, String disk) {
    if (!mounted || widget.files.path != file.path) return;
    _unsaved.value = false;
    setState(() {
      _diskVersion++;
      _reading = Future.value((
        from: from,
        file: BridgeFileContents(
          path: file.path,
          text: disk,
          truncated: file.truncated,
          readOnly: file.readOnly,
        ),
      ));
    });
  }

  Future<FileWrite> _saveEdit(
    SessionBackend from,
    BridgeFileContents file,
    String text,
    String baseline,
  ) async {
    final result = await _write(from, file.path, (_) => text, baseline);
    if (result.disk case final disk?) _showDisk(from, file, disk);
    return result;
  }

  Future<void> _tick(
    SessionBackend from,
    BridgeFileContents file,
    int task,
    bool done,
  ) async {
    final tick = await _write(
      from,
      file.path,
      (disk) => tickTask(disk, task, done),
      file.text,
    );
    if ((tick.written || tick.disk != null) &&
        mounted &&
        widget.files.path == file.path) {
      _opened();
    }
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

  Future<FileWrite> _write(
    SessionBackend session,
    String path,
    String? Function(String disk) change,
    String baseline,
  ) {
    final done = _writes.then<FileWrite>((_) async {
      try {
        final current = await session.readFile(path);
        if (current.text != (_written[path] ?? baseline)) {
          _written.remove(path);
          if (mounted) {
            widget.onError(
              '$path changed on disk, so it shows the new version. Your last '
              'edits were not saved.',
            );
          }
          return (written: false, disk: current.text);
        }
        final text = change(current.text);
        if (text == null) return (written: false, disk: null);
        await session.writeFile(path, text);
        if (identical(session, _readFrom)) _written[path] = text;
        return (written: true, disk: null);
      } on Object {
        if (mounted) widget.onError('Could not save file. Please try again.');
        return (written: false, disk: null);
      }
    });
    _writes = done;
    return done;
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

  String? _preferred(EditorLinks links) {
    final saved = widget.preferredEditor?.call();
    return links.editors.contains(saved)
        ? saved
        : links.editors.where((editor) => editor != 'file-manager').firstOrNull;
  }

  Future<void> _openIn(EditorLinks links, String editor, String path) async {
    try {
      final opened = await links.open(editor, path: path);
      if (mounted) widget.onOpened?.call(opened);
    } on Object catch (error) {
      if (mounted) {
        widget.onError('Could not open in ${editorName(editor)}. $error');
      }
    }
  }

  Future<void> _copy(String text, String failure) async {
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } on Object {
      if (mounted) widget.onError(failure);
    }
  }

  Future<void> _menu(BridgePathEntry entry, Offset at) async {
    final shell = await _shell;
    final editors = widget.local
        ? (await _links)?.editors ?? const <String>[]
        : const <String>[];
    if (!mounted) return;
    final path = entry.path;
    final manager = editors.contains('file-manager');
    final others = [...editors.where((editor) => editor != 'file-manager')];
    final reveal = widget.local ? shell?.reveal : null;
    final opens =
        widget.local && (manager || others.isNotEmpty) || reveal != null;
    final chosen = await showContextMenu<VoidCallback>(
      context,
      at,
      (choose) => [
        if (widget.local && manager)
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
        if (widget.local && others.isNotEmpty)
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
            onTap: () => choose(() => unawaited(_save(path))),
          ),
        if (shell != null)
          MenuRow(
            label: 'Copy path',
            onTap: () => choose(
              () => _copy('${shell.folder}/$path', 'Failed to copy path'),
            ),
          ),
        MenuRow(
          label: 'Copy mention',
          onTap: () =>
              choose(() => _copy(fileMention(path), 'Failed to copy mention')),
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

  void _toggle(BridgePathEntry folder) {
    if (_open.remove(folder.path)) {
      setState(() {});
      return;
    }
    _open.add(folder.path);
    if (!_children.containsKey(folder.path)) unawaited(_load(folder.path));
    setState(() {});
  }

  List<_TreeRow> _rows(String directory, int depth) => [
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
        final name = _baseName(entry.path);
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
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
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

  void _tap(BridgePathEntry entry, List<_TreeRow> rows) {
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
    entry.directory ? _toggle(entry) : widget.files.open(entry.path);
  }

  Widget _row(
    BuildContext context,
    BridgePathEntry entry,
    int depth,
    String name,
    List<_TreeRow> rows,
  ) {
    final ws = context.ws;
    final selected =
        _picked.contains(entry.path) ||
        (!entry.directory && entry.path == widget.files.path);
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
                style: TextStyle(color: entry.ignored ? ws.textFaint : ws.text),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _preview(BuildContext context) {
    final reading = _reading;
    final asset = _asset;
    if (_noPreview case final extension?) {
      return _noPreviewFor(context, extension);
    }
    if (asset != null) return _assetPreview(asset);
    if (reading == null) {
      return Center(
        child: Text(
          'Select a file to preview it.',
          style: TextStyle(color: context.ws.textMuted),
        ),
      );
    }
    return FutureBuilder<({SessionBackend from, BridgeFileContents file})>(
      future: reading,
      builder: (context, snapshot) {
        if (snapshot.hasError) return unavailableFilePreview(context);
        final read = snapshot.data;
        if (read == null) return const Center(child: LoadingRow());
        final (:from, :file) = read;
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
                  Flexible(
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
                  ValueListenableBuilder(
                    valueListenable: _unsaved,
                    builder: (context, unsaved, _) => unsaved
                        ? Container(
                            key: const Key('file unsaved'),
                            margin: const EdgeInsets.only(
                              left: WsMetrics.space2,
                            ),
                            width: 6,
                            height: 6,
                            decoration: BoxDecoration(
                              color: context.ws.textMuted,
                              shape: BoxShape.circle,
                            ),
                          )
                        : const SizedBox.shrink(),
                  ),
                  const Spacer(),
                  if (_isMarkdown(file.path))
                    LiquidIconButton(
                      icon: renderMarkdown.value
                          ? LucideIcons.code
                          : LucideIcons.fileText,
                      tooltip: renderMarkdown.value
                          ? 'Show markdown source'
                          : 'Show rendered markdown',
                      onPressed: () {
                        renderMarkdown.value = !renderMarkdown.value;
                        _opened();
                      },
                    ),
                  FutureBuilder(
                    future: _links,
                    builder: (context, snapshot) {
                      final links = snapshot.data;
                      final editor = links == null ? null : _preferred(links);
                      return LiquidIconButton(
                        icon: LucideIcons.externalLink,
                        tooltip: 'Open file in preferred editor',
                        disabledReason:
                            links?.unavailable ?? 'No installed editors found',
                        onPressed: links == null || editor == null
                            ? null
                            : () =>
                                  unawaited(_openIn(links, editor, file.path)),
                      );
                    },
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
              child: _isMarkdown(file.path) && renderMarkdown.value
                  ? SingleChildScrollView(
                      padding: const EdgeInsets.all(WsMetrics.space3),
                      child: MarkdownView(
                        text: file.text,
                        chat: true,
                        onTask: file.truncated || file.readOnly
                            ? null
                            : (task, done) =>
                                  unawaited(_tick(from, file, task, done)),
                      ),
                    )
                  : file.truncated || file.readOnly
                  ? _codeView(context, file)
                  : FileEditor(
                      key: ValueKey((file, _diskVersion)),
                      path: file.path,
                      text: file.text,
                      line: file.path == widget.files.path
                          ? widget.files.line
                          : null,
                      opens: widget.files.opens,
                      write: (text, baseline) =>
                          _saveEdit(from, file, text, baseline),
                      unsaved: _unsaved,
                      register: (flush) => _flushEditor = flush,
                      unregister: (flush) {
                        if (_flushEditor == flush) _flushEditor = null;
                      },
                    ),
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
          if (_notebook) {
            return NotebookPreview(
              key: ValueKey(file),
              text: utf8.decode(file.bytes, allowMalformed: true),
              size: file.bytes.length,
            );
          }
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

  Widget _noPreviewFor(BuildContext context, String extension) {
    final ws = context.ws;
    final path = widget.files.path;
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Text(
            'No preview for this file',
            style: TextStyle(fontWeight: WsMetrics.fwMedium, color: ws.text),
          ),
          Text(
            'Save it to open in an app that supports $extension files.',
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted),
          ),
          const SizedBox(height: WsMetrics.space2),
          if (path != null)
            SecondaryButton(
              label: 'Save file',
              icon: LucideIcons.download,
              onPressed: () => unawaited(_save(path)),
            ),
        ],
      ),
    );
  }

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
