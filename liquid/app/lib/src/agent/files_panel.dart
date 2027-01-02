import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../diff/file_comparison.dart';
import '../downloads_folder.dart';
import '../editing/line_history.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../shortcuts/keymap.dart' show Fixed;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../owns.dart';
import 'archive_preview.dart';
import 'bounded_picture.dart';
import 'database_preview.dart';
import 'delimited_text.dart';
import 'diagram_file.dart';
import 'document_preview.dart';
import 'editor_links.dart';
import 'epub_preview.dart';
import 'file_breadcrumbs.dart';
import 'file_editor.dart';
import 'file_find.dart';
import 'file_markdown.dart';
import 'file_preview.dart';
import 'file_table.dart';
import 'file_tree.dart';
import 'media_page.dart';
import 'notebook_preview.dart';
import 'notice_box.dart';
import 'office_preview.dart';
import 'work_wording.dart' show relativePath;

class FilesController() extends ChangeNotifier {
  String? path;
  int? line;
  int opens = 0;
  final edits = <String, FileEdit>{};
  final _written = <String, String>{};
  final _conflicts = <String, FileContents?>{};
  final _choosing = <String>{};
  bool changed(String path) => _conflicts.containsKey(path);
  Future<Object?> _writes = Future.value();
  VoidCallback? _flush;

  Future<Set<UnsavedFile>> saveEdits(Duration wait) async {
    _flush?.call();
    await _writes.then<void>((_) {}).timeout(wait, onTimeout: () {});
    return {
      for (final path in edits.keys) (path: path, text: edits[path]?.text),
    };
  }

  void open(String path, {int? line}) {
    this.path = path;
    this.line = line;
    opens++;
    notifyListeners();
  }

  void browse() {
    path = null;
    line = null;
    notifyListeners();
  }
}

class FileEdit(final String text, var String baseline);
typedef UnsavedFile = ({String path, String? text});

final renderMarkdown = ValueNotifier(true);

final fileExplorer = ValueNotifier(true);

bool _isMarkdown(String path) {
  final lower = path.toLowerCase();
  return lower.endsWith('.md') || lower.endsWith('.markdown');
}

bool _isUnpreviewed(String path) =>
    ['.dmg', '.rtf'].any(path.toLowerCase().endsWith);

const _imageExtensions = ['.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp'];

bool _isImage(String path) {
  final lower = path.toLowerCase();
  return _imageExtensions.any(lower.endsWith);
}

bool _isPdf(String path) => path.toLowerCase().endsWith('.pdf');

bool _isNotebook(String path) => path.toLowerCase().endsWith('.ipynb');

class const FilesPanel({
  super.key,
  required final SessionBackend session,
  required final FilesController files,
  final ValueNotifier<List<String>>? changes,
  final String? root,
  required final ValueChanged<String> onSaved,
  required final ValueChanged<String> onError,
  final String? Function(String)? changedBy,
  final ValueChanged<String>? onConflict,
  final bool local = false,
  final HostBackend? localHost,
  final String? place,
  final ValueGetter<String?>? preferredEditor,
  final ValueChanged<String>? onOpened,
  final ValueChanged<String>? onAddToChat,
  final ValueChanged<String>? onOpen,
  final ValueChanged<String>? onKeep,
  final String project = 'Files',
  final bool wrap = false,
  final FocusNode? contentFocus,
  final VoidCallback? onBrowse,
  final ValueNotifier<List<BridgeReviewComment>>? comments,
}) extends StatefulWidget {
  @override
  State<FilesPanel> createState() => _FilesPanelState();
}

class _FilesPanelState() extends State<FilesPanel> with Owns {
  late final _folders = own(FolderTree(widget.session));
  late final _find = own(FileFind());
  final _history = LineHistory();
  String? _searched;
  bool? _wrap;
  var _copied = false;
  Timer? _uncopied;
  Future<({SessionBackend from, FileContents file})>? _reading;
  Future<FileAsset>? _asset;
  Widget? _own;
  late final _unsaved = own(ValueNotifier(false));
  late VoidCallback _release;
  OpenEditor? _editor;
  bool _comparing = false;
  late Future<EditorLinks?> _links = _readLinks();

  Future<EditorLinks?> _readLinks() => EditorLinks.read(
    widget.session,
    local: widget.local,
    computer: widget.localHost,
    place: widget.place,
  ).then<EditorLinks?>((links) => links, onError: (Object _) => null);

  final _treeKey = GlobalKey();

  @override
  void initState() {
    super.initState();
    widget.changes?.addListener(_refresh);
    widget.files.addListener(_opened);
    _unsaved.addListener(_edited);
    _release = widget.session.hold();
    widget.files._flush = _flush;
    if (widget.files.path != null) _opened();
  }

  void _flush() => _editor?.flush();

  void _releaseOnceWritten() =>
      unawaited(widget.files._writes.whenComplete(_release));

  @override
  void didUpdateWidget(FilesPanel old) {
    super.didUpdateWidget(old);
    if (old.changes != widget.changes) {
      old.changes?.removeListener(_refresh);
      widget.changes?.addListener(_refresh);
    }
    if (old.files != widget.files) {
      old.files.removeListener(_opened);
      if (old.files._flush == _flush) old.files._flush = null;
      widget.files.addListener(_opened);
      widget.files._flush = _flush;
    }
    if (old.session != widget.session ||
        old.local != widget.local ||
        old.localHost != widget.localHost) {
      _links = _readLinks();
    }
    if (old.session != widget.session) {
      _flush();
      _releaseOnceWritten();
      _release = widget.session.hold();
      _folders.follow(widget.session);
      _reading = null;
      _asset = null;
      _own = null;
      if (widget.files.path != null) _opened();
    }
  }

  @override
  void dispose() {
    widget.changes?.removeListener(_refresh);
    widget.files.removeListener(_opened);
    if (widget.files._flush == _flush) widget.files._flush = null;
    _releaseOnceWritten();
    _uncopied?.cancel();
    super.dispose();
  }

  void _showFolder(String folder) {
    fileExplorer.value = true;
    _folders.show(folder);
    (widget.onBrowse ?? widget.files.browse)();
  }

  Widget _tree() => FileTree(
    key: _treeKey,
    folders: _folders,
    selected: widget.files.path,
    session: widget.session,
    links: widget.local ? _links : null,
    onOpen: widget.onOpen ?? widget.files.open,
    onKeep: widget.onKeep,
    onSave: (path) => unawaited(_save(path)),
    onCopy: _copy,
    onError: widget.onError,
    onAddToChat: widget.onAddToChat,
  );

  void _openFind() {
    if (_find.hasText) _find.open();
  }

  void _closeFind() {
    _find.close();
    widget.contentFocus?.requestFocus();
  }

  Future<void> _copyContents(String text) async {
    await _copy(text, 'Could not copy file');
    if (!mounted) return;
    setState(() => _copied = true);
    _uncopied?.cancel();
    _uncopied = Timer(const Duration(seconds: 2), () {
      if (mounted) setState(() => _copied = false);
    });
  }

  void _edited() {
    if (!_unsaved.value) return;
    _refreshId++;
    widget.onKeep?.call(widget.files.path!);
  }

  int _refreshId = 0;
  double? _offset;

  Future<void> _refresh() async {
    final files = widget.files;
    final path = files.path;
    final paths = widget.changes!.value;
    if (path == null ||
        _reading == null ||
        paths.isNotEmpty &&
            !paths.any((file) => relativePath(file, widget.root) == path)) {
      return;
    }
    final id = ++_refreshId;
    bool clean() =>
        mounted &&
        id == _refreshId &&
        !_unsaved.value &&
        !files.edits.containsKey(path);
    if (!clean()) return;
    final from = widget.session;
    try {
      final file = await from.readFile(path);
      if (!clean()) return;
      if (file == null) return _opened();
      if (_editor?.text() == file.text) return;
      files._written.remove(path);
      _history.clear();
      _offset = _editor?.offset();
      _show(reading: Future.value((from: from, file: file)));
    } on Object {
      if (clean()) widget.onError('Could not refresh $path.');
    }
  }

  void _opened() {
    _refreshId++;
    _offset = null;
    final path = widget.files.path;
    if (!mounted) return;
    _find.close();
    if (path != _searched) {
      _find.clear();
      _history.clear();
    }
    _searched = path;
    _copied = false;
    _comparing = false;
    _flush();
    if (path == null) return _show();
    _unsaved.value = false;
    final files = widget.files;
    files._writes = files._writes.then((_) => files._written.remove(path));
    if (_ownPreview(path) case final own?) return _show(own: own);
    final from = widget.session;
    if (_isImage(path) ||
        _isPdf(path) ||
        _isNotebook(path) ||
        mediaPageType(path) != null) {
      return _show(asset: from.readAsset(path));
    }
    _show(
      reading: files._writes.then((_) async {
        final draft = files.edits[path];
        FileContents? disk;
        try {
          disk = await from.readFile(path);
          if (draft == null) {
            if (disk == null) throw StateError('Deleted');
            return (from: from, file: disk);
          }
          if (files.edits[path] == draft) {
            if (disk != null && !disk.truncated && disk.text == draft.text) {
              files.edits.remove(path);
              files._conflicts.remove(path);
              return (from: from, file: disk);
            }
            if (disk == null ||
                disk.truncated ||
                disk.readOnly ||
                files.changed(path)) {
              files._conflicts[path] = disk;
            }
          }
        } on Object {
          if (draft == null) rethrow;
        }
        return (
          from: from,
          file: FileContents(
            path: path,
            text: draft.baseline,
            truncated: false,
            readOnly: false,
          ),
        );
      }),
    );
  }

  void _show({
    Future<({SessionBackend from, FileContents file})>? reading,
    Future<FileAsset>? asset,
    Widget? own,
  }) => setState(() {
    _reading = reading;
    _asset = asset;
    _own = own;
  });

  Widget? _ownPreview(String path) {
    if (_isUnpreviewed(path)) {
      return const UnpreviewedFile('This kind of file cannot be previewed.');
    }
    final session = widget.session;
    final key = ValueKey((session, path, widget.files.opens));
    if (isDatabase(path)) {
      return DatabasePreview(
        key: key,
        name: path,
        open: () => session.openDatabase(path),
        find: _find,
      );
    }
    if (isArchive(path)) {
      return ArchivePreview(
        key: key,
        session: session,
        path: path,
        find: _find,
        wrap: _wraps,
      );
    }
    if (isDocument(path)) {
      return DocumentPreview(
        key: key,
        session: session,
        path: path,
        find: _find,
      );
    }
    if (isOffice(path)) {
      return OfficePreview(key: key, session: session, path: path);
    }
    if (isEpub(path)) {
      return EpubPreview(key: key, session: session, path: path);
    }
    return null;
  }

  Future<FileWrite> _saveEdit(
    FilesController files,
    SessionBackend from,
    String path,
    String text,
    String baseline,
  ) async {
    final edit = FileEdit(text, baseline);
    files.edits[path] = edit;
    if (files.changed(path)) return .changed;
    final closed = widget.onConflict;
    final result = await _write(files, from, path, (_) => text, baseline);
    if (result == .saved) {
      files.edits[path] == edit
          ? files.edits.remove(path)
          : files.edits[path]?.baseline = text;
    }
    if (result == .changed) {
      if (mounted && widget.files == files && files.path == path) {
        setState(() {});
      } else {
        closed?.call(path);
      }
    }
    return result;
  }

  Future<void> _compare(SessionBackend from, String path) async {
    final reading = _reading;
    try {
      final latest = await from.readFile(path);
      if (!mounted || reading != _reading) return;
      _flush();
      setState(() {
        widget.files._conflicts[path] = latest;
        _comparing = latest != null;
      });
    } on Object {
      if (mounted) {
        widget.onError('Could not read $path. Your text is not saved.');
      }
    }
  }

  void _choose(
    SessionBackend from,
    String path,
    FileContents? compared, {
    required bool keep,
  }) {
    final files = widget.files;
    if (!files._choosing.add(path)) return;
    _flush();
    final tell = widget.onError;
    setState(() {});
    files._writes = files._writes.then<void>((_) async {
      try {
        if (keep) {
          if (compared == null) {
            final latest = await from.readFile(path);
            if (latest != null) {
              files._conflicts[path] = latest;
              return;
            }
          }
          final result = await _saveText(
            files,
            from,
            path,
            files.edits[path]!.text,
            compared?.text,
          );
          if (result == .changed) return;
        }
        files.edits.remove(path);
        files._conflicts.remove(path);
      } on Object {
        tell('Could not save $path. Your text is not saved.');
      } finally {
        files._choosing.remove(path);
        if (mounted && widget.files == files && files.path == path) {
          if (files.changed(path)) {
            setState(() => _comparing = files._conflicts[path] != null);
          } else {
            _opened();
          }
        }
      }
    });
  }

  Future<void> _tick(
    SessionBackend from,
    FileContents file,
    int task,
    bool done,
  ) async {
    final tick = await _write(
      widget.files,
      from,
      file.path,
      (disk) => tickTask(disk, task, done),
      file.text,
    );
    if (tick == .failed || !mounted || widget.files.path != file.path) return;
    if (tick == .changed) {
      widget.onError(
        '${file.path} changed on disk, so it shows the new version. Your last '
        'change was not saved.',
      );
    }
    _opened();
  }

  Future<void> _save(String path) async {
    try {
      final files = widget.files;
      final edit = files.edits[path];
      final draft = path == files.path && (_unsaved.value || edit != null)
          ? _editor?.text() ?? edit?.text
          : edit?.text;
      final where = draft == null
          ? await widget.session.saveFile(path)
          : await bytesToDownloads(path.split('/').last, utf8.encode(draft));
      if (mounted) widget.onSaved(where);
    } on Object catch (error) {
      if (mounted) {
        widget.onError('Could not save $path: $error');
      }
    }
  }

  Future<FileWrite> _saveText(
    FilesController files,
    SessionBackend session,
    String path,
    String text,
    String? expected,
  ) async {
    try {
      await session.writeFile(path, text, expected: expected);
    } on Object {
      final disk = await session.readFile(path);
      if (disk?.text == expected && !(disk?.truncated ?? false)) rethrow;
      if (disk?.text != text || disk!.truncated) {
        if (files.edits.containsKey(path)) files._conflicts[path] = disk;
        return .changed;
      }
    }
    files._written[path] = text;
    return .saved;
  }

  Future<FileWrite> _write(
    FilesController files,
    SessionBackend session,
    String path,
    String? Function(String disk) change,
    String baseline,
  ) {
    final tell = widget.onError;
    final done = files._writes.then<FileWrite>((_) async {
      if (files.changed(path)) return .changed;
      final expected = files._written[path] ?? baseline;
      try {
        final text = change(expected);
        if (text == null) return .failed;
        return await _saveText(files, session, path, text, expected);
      } on Object {
        tell(
          mounted && identical(session, widget.session)
              ? 'Could not save file. Please try again.'
              : 'Could not save $path. Open it in its thread to try again.',
        );
        return .failed;
      }
    });
    files._writes = done;
    return done;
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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (widget.files.path == null) return _tree();
    return LayoutBuilder(
      builder: (context, box) => ValueListenableBuilder(
        valueListenable: fileExplorer,
        builder: (context, explorer, preview) => Row(
          crossAxisAlignment: .stretch,
          children: [
            if (explorer) ...[
              SizedBox(width: box.maxWidth * 0.4, child: _tree()),
              Container(width: 1, color: ws.border),
            ],
            Expanded(key: const ValueKey('preview'), child: preview!),
          ],
        ),
        child: CallbackShortcuts(
          bindings: Fixed.findInFile.bind([_openFind]),
          child: Focus(
            focusNode: widget.contentFocus,
            child: _preview(context),
          ),
        ),
      ),
    );
  }

  Widget _preview(BuildContext context) {
    final reading = _reading;
    final asset = _asset;
    if (_own case final own?) return _under(_withFind(own));
    if (asset != null) return _under(_assetPreview(asset));
    if (reading == null) return const SizedBox.shrink();
    return FutureBuilder<({SessionBackend from, FileContents file})>(
      key: ObjectKey(reading),
      future: reading,
      builder: (context, snapshot) {
        if (snapshot.hasError) return _under(unavailableFilePreview(context));
        final read = snapshot.data;
        if (read == null) return _under(const Center(child: LoadingRow()));
        final (:from, :file) = read;
        return _under(_withFind(_contents(from, file)), file: file);
      },
    );
  }

  Widget _withFind(Widget contents) => Column(
    crossAxisAlignment: .stretch,
    children: [
      ListenableBuilder(
        listenable: _find,
        builder: (context, _) => _find.shown
            ? Align(
                alignment: .centerRight,
                child: Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space3),
                  child: FileFindBar(find: _find, onClose: _closeFind),
                ),
              )
            : const SizedBox.shrink(),
      ),
      Expanded(child: contents),
    ],
  );

  bool _showsTable(String path) =>
      tableDelimiter(path) != null &&
      renderTable.value &&
      widget.files.line == null;

  bool _showsDiagram(String path) =>
      isMermaid(path) && renderMermaid.value && widget.files.line == null;

  bool get _wraps => _wrap ?? widget.wrap;

  Widget _under(Widget child, {FileContents? file, bool saves = true}) {
    final path = widget.files.path!;
    final markdown = _isMarkdown(path);
    final diagram = _showsDiagram(path);
    final table = _showsTable(path);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            children: [
              Expanded(
                child: Row(
                  children: [
                    Flexible(
                      child: FileBreadcrumbs(
                        project: widget.project,
                        path: path,
                        read: _folders.read,
                        onFolder: _showFolder,
                        onOpen: widget.onOpen ?? widget.files.open,
                      ),
                    ),
                    ValueListenableBuilder(
                      valueListenable: _unsaved,
                      builder: (context, unsaved, _) => unsaved
                          ? Container(
                              key: const Key('file unsaved'),
                              margin: const .only(left: WsMetrics.space2),
                              width: 6,
                              height: 6,
                              decoration: BoxDecoration(
                                color: context.ws.textMuted,
                                shape: .circle,
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                  ],
                ),
              ),
              FutureBuilder(
                future: _links,
                builder: (context, snapshot) {
                  final links = snapshot.data;
                  final editor = links?.preferred(
                    widget.preferredEditor?.call(),
                    file: true,
                  );
                  return LiquidIconButton(
                    icon: LucideIcons.externalLink,
                    tooltip: 'Open file in preferred editor',
                    disabledReason:
                        links?.unavailable ?? 'No installed editors found',
                    onPressed: links == null || editor == null
                        ? null
                        : () => unawaited(_openIn(links, editor, path)),
                  );
                },
              ),
              if (file != null &&
                  !table &&
                  !(markdown && renderMarkdown.value) &&
                  !diagram)
                LiquidIconButton(
                  icon: LucideIcons.textWrap,
                  tooltip: _wraps ? 'Disable word wrap' : 'Enable word wrap',
                  on: _wraps,
                  onPressed: () => setState(() => _wrap = !_wraps),
                ),
              if (file != null && markdown)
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
              if (file != null && isMermaid(path))
                LiquidIconButton(
                  icon: diagram ? LucideIcons.code : LucideIcons.workflow,
                  tooltip: diagram
                      ? 'Show Mermaid source'
                      : 'Show rendered diagram',
                  onPressed: () {
                    renderMermaid.value = !diagram;
                    widget.files.line = null;
                    _opened();
                  },
                ),
              if (file != null && tableDelimiter(path) != null)
                LiquidIconButton(
                  icon: table ? LucideIcons.code : LucideIcons.table,
                  tooltip: table ? 'Show source' : 'Show table',
                  onPressed: () {
                    renderTable.value = !table;
                    widget.files.line = null;
                    _opened();
                  },
                ),
              if (file != null)
                LiquidIconButton(
                  icon: _copied ? LucideIcons.check : LucideIcons.copy,
                  tooltip: _copied ? 'Copied' : 'Copy contents',
                  onPressed: () => unawaited(
                    _copyContents(
                      _editor?.text() ??
                          widget.files.edits[path]?.text ??
                          file.text,
                    ),
                  ),
                ),
              if (saves)
                LiquidIconButton(
                  icon: LucideIcons.download,
                  tooltip: 'Save file',
                  onPressed: () => unawaited(_save(path)),
                ),
              LiquidIconButton(
                icon: LucideIcons.folderTree,
                tooltip: fileExplorer.value
                    ? 'Hide file explorer'
                    : 'Show file explorer',
                on: fileExplorer.value,
                onPressed: () =>
                    setState(() => fileExplorer.value = !fileExplorer.value),
              ),
            ],
          ),
        ),
        Expanded(child: child),
      ],
    );
  }

  Widget _contents(SessionBackend from, FileContents file) {
    final files = widget.files;
    final path = file.path;
    final conflict = files.changed(path);
    final draft = files.edits.containsKey(path);
    if (!draft && _isMarkdown(file.path) && renderMarkdown.value) {
      return FileMarkdown(
        key: ValueKey(file.path),
        text: file.text,
        find: _find,
        onTask: file.truncated || file.readOnly
            ? null
            : (task, done) => unawaited(_tick(from, file, task, done)),
      );
    }
    if (!draft && _showsDiagram(file.path)) {
      return DiagramFile(text: file.text);
    }
    if (!conflict && _showsTable(file.path)) {
      return FileTable(
        key: ValueKey(file),
        name: file.path,
        text: widget.files.edits[file.path]?.text ?? file.text,
        delimiter: tableDelimiter(file.path)!,
        find: _find,
      );
    }
    final line = file.path == widget.files.path ? widget.files.line : null;
    final disk = files._conflicts[path];
    final comparing = _comparing && disk != null;
    final reading = _reading;
    final editor = FileEditor(
      key: ValueKey((from, file)),
      conflict: conflict,
      path: file.path,
      text: file.text,
      readOnly: file.readOnly || file.truncated,
      markLine: file.truncated,
      edit: widget.files.edits[file.path],
      line: _offset == null ? line : null,
      offset: _offset ?? 0,
      opens: widget.files.opens,
      write: (text, baseline) => _saveEdit(files, from, path, text, baseline),
      unsaved: (value) {
        if (_reading == reading) _unsaved.value = value;
      },
      register: (editor) => _editor = editor,
      unregister: (editor) {
        if (_editor == editor) _editor = null;
      },
      find: _find,
      history: _history,
      wrap: _wraps,
      comments: file.truncated ? null : widget.comments,
    );
    if (files._choosing.contains(path)) {
      return const Center(child: LoadingRow());
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (conflict)
          NoticeBox(
            icon: LucideIcons.triangleAlert,
            iconColor: context.ws.warning,
            title: disk == null
                ? 'This file was deleted'
                : switch (widget.changedBy?.call(path)) {
                    final who? => '$who changed this file',
                    null => 'This file changed on disk',
                  },
            description: 'Your text is not saved.',
            actions: [
              if (comparing)
                SecondaryButton(
                  label: 'Back',
                  onPressed: () => setState(() => _comparing = false),
                ),
              if (disk == null || comparing) ...[
                SecondaryButton(
                  label: 'Discard mine',
                  onPressed: () => _choose(from, path, disk, keep: false),
                ),
                PrimaryButton(
                  label: 'Keep mine',
                  onPressed: disk != null && (disk.truncated || disk.readOnly)
                      ? null
                      : () => _choose(from, path, disk, keep: true),
                  disabledReason: 'This file is read-only or too large to compare in full. Use Save file to keep your text.',
                ),
              ] else
                PrimaryButton(
                  label: 'Compare',
                  onPressed: () => unawaited(_compare(from, path)),
                ),
            ],
          )
        else
          const SizedBox.shrink(),
        Expanded(
          child: comparing
              ? SingleChildScrollView(
                  child: FileComparison(
                    name: path,
                    before: disk.text,
                    after: files.edits[path]!.text,
                    left: disk.truncated
                        ? 'On disk (first part only)'
                        : 'On disk',
                    right: 'Mine',
                  ),
                )
              : editor,
        ),
      ],
    );
  }

  Widget _assetPreview(Future<FileAsset> asset) => FutureBuilder<FileAsset>(
    future: asset,
    builder: (context, snapshot) {
      if (snapshot.connectionState != .done) {
        return const Center(child: LoadingRow());
      }
      final file = snapshot.data;
      if (file == null) return unavailableFilePreview(context);
      final path = widget.files.path!;
      if (_isPdf(path)) return PdfPreview(bytes: file.bytes);
      if (_isNotebook(path)) {
        return NotebookPreview(
          key: ValueKey(file),
          text: utf8.decode(file.bytes, allowMalformed: true),
          size: file.bytes.length,
        );
      }
      if (mediaPageType(path) case final type?) {
        return MediaPage(
          key: ValueKey(file),
          name: path,
          type: type,
          bytes: file.bytes,
        );
      }
      return SingleChildScrollView(
        padding: const .all(WsMetrics.space3),
        child: Image(
          image: BoundedPicture(file.bytes),
          key: const Key('file image'),
          fit: .contain,
          errorBuilder: unshownPicture,
        ),
      );
    },
  );
}
