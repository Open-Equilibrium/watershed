import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../drop_hint.dart';
import '../media_type.dart';
import '../menu.dart';
import '../rust/api/drawing.dart';
import '../rust/api/media.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board_controller.dart';
import '../whiteboard/drawn_copy.dart';
import 'block_bar.dart';
import 'document_block.dart';
import 'import_files.dart';
import 'lookup.dart';
import 'page_block.dart';
import 'page_views.dart';
import 'workspace_state.dart';

const maxAttachment = 5 << 30;

const maxDocPages = 2000;

int _maxShown = 100 << 20;

int get maxShown => _maxShown;

@visibleForTesting
set maxShown(int bytes) => _maxShown = bytes;

class MediaSource {
  const MediaSource.file(this.name, String this.path, this.size) : bytes = null;
  MediaSource.bytes(this.name, Uint8List this.bytes)
    : path = null,
      size = bytes.length;

  final String name;
  final String? path;
  final Uint8List? bytes;
  final int size;
}

abstract final class MediaPlatform() {
  static Future<List<MediaSource>> Function() pickFiles = () async => [
    for (final file in await openFiles())
      .file(file.name, file.path, await fileSize(file.path)),
  ];

  static Future<int> Function(String path) fileSize = (path) async {
    final found = await FileStat.stat(path);
    if (found.type == .file) return found.size;
    throw FileSystemException('There is no file here', path);
  };

  static Future<String?> Function(String name) saveLocation = (name) async =>
      (await getSaveLocation(suggestedName: name))?.path;
}

const _shownImages = {...pictureTypes, 'image/bmp'};

String sizeLabel(int bytes) {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB'];
  var value = bytes.toDouble();
  var unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  if (unit == 0) return '$bytes ${bytes == 1 ? 'byte' : 'bytes'}';
  final digits = value < 10 ? 1 : 0;
  return '${value.toStringAsFixed(digits)} ${units[unit]}';
}

String kindLabel(String name, String mediaType) {
  final extension = fileExtension(name).toUpperCase();
  if (extension.isEmpty) return 'File';
  return mediaType.startsWith('image/') ? '$extension image' : extension;
}

class PendingUpload(final String name, final int size, final String? after) {
  final written = ValueNotifier<int>(0);
}

Future<List<MediaSource>> sourcesAt(
  WorkspaceState state,
  Iterable<String> paths,
) => sourcesOfPaths(paths, state.report);

Future<List<MediaSource>> sourcesOfPaths(
  Iterable<String> paths, [
  void Function(String problem)? report,
]) async {
  final sources = <MediaSource>[];
  for (final path in paths) {
    try {
      sources.add(
        .file(
          path.split(Platform.pathSeparator).last,
          path,
          await MediaPlatform.fileSize(path),
        ),
      );
    } on Object catch (error) {
      report?.call('Liquid could not read “$path”: $error');
    }
  }
  return sources;
}

bool _fits(WorkspaceState state, MediaSource source) {
  if (source.size <= maxAttachment) return true;
  state.report(
    '“${source.name}” is ${sizeLabel(source.size)}; a file can be at most 5 GiB.',
  );
  return false;
}

Future<String> attach(
  WorkspaceState state,
  MediaSource source, [
  void Function(int written)? progress,
]) async {
  if (source.bytes case final bytes?) {
    return state.workspace.addBytes(bytes: bytes);
  }
  String? named;
  await for (final step in state.workspace.addFile(path: source.path!)) {
    progress?.call(step.written);
    named = step.attachment ?? named;
  }
  return named!;
}

Future<List<BridgeMedia>> attachAll(
  WorkspaceState state,
  List<MediaSource> sources, [
  void Function(int at, int written)? progress,
]) async {
  final files = <BridgeMedia>[];
  for (final (at, source) in sources.indexed) {
    if (!_fits(state, source)) continue;
    try {
      files.add(
        BridgeMedia(
          name: source.name,
          mediaType: mediaTypeOf(source.name),
          attachment: await attach(
            state,
            source,
            (written) => progress?.call(at, written),
          ),
          size: source.size,
        ),
      );
    } on Object catch (error) {
      state.report('Liquid did not add “${source.name}”: $error');
    }
  }
  return files;
}

void tellMissing(WorkspaceState state, BridgeMedia file, String missing) =>
    state.report('The copy of “${file.name}” will be without $missing.');

String _pictureName(String name) {
  final extension = fileExtension(name);
  final end = name.length - (extension.isEmpty ? 0 : extension.length + 1);
  return '${name.substring(0, end)}.png';
}

Future<void> saveCopy(
  WorkspaceState state,
  BridgeMedia file, {
  Uint8List? drawn,
}) async {
  final path = await MediaPlatform.saveLocation(
    drawn == null ? file.name : _pictureName(file.name),
  );
  if (path == null) return;
  try {
    if (drawn != null) {
      await File(path).writeAsBytes(drawn, flush: true);
      return;
    }
    await state.workspace.saveAttachment(
      attachment: file.attachment,
      path: path,
    );
  } on Object catch (error) {
    state.report('Liquid did not save “${file.name}”: $error');
  }
}

Future<String?> addMedia(
  PageViews views,
  List<MediaSource> sources, {
  required String? after,
  String? replace,
}) async {
  final state = views.state;
  String? first;
  var follows = after;
  for (final source in sources) {
    if (!_fits(state, source)) continue;
    final pending = PendingUpload(source.name, source.size, follows);
    views.addUpload(pending);
    try {
      final attachment = await attach(
        state,
        source,
        (written) => pending.written.value = written,
      );
      final added = await views.write(
        mutation(
          .addMediaBlock,
          page: views.page,
          after: follows,
          replace: first == null ? replace : null,
          text: source.name,
          mediaType: mediaTypeOf(source.name),
          attachment: attachment,
        ),
        const [],
      );
      follows = added.view;
      first ??= added.view;
    } on Object catch (error) {
      state.report('Liquid did not add “${source.name}”: $error');
      continue;
    } finally {
      views.removeUpload(pending);
    }
  }
  return first;
}

class const UploadBar(
  final PendingUpload upload, {
  super.key,
  required final double width,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ValueListenableBuilder(
      valueListenable: upload.written,
      builder: (context, written, _) => SizedBox(
        width: width,
        child: LinearProgressIndicator(
          value: upload.size == 0 ? 1 : written / upload.size,
          minHeight: 4,
          color: ws.accent,
          backgroundColor: ws.border,
          borderRadius: .circular(WsMetrics.radius),
        ),
      ),
    );
  }
}

class const UploadRow(final PendingUpload upload, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return _FileLine(
      name: upload.name,
      trailing: Row(
        mainAxisSize: .min,
        children: [
          ValueListenableBuilder(
            valueListenable: upload.written,
            builder: (context, written, _) => Text(
              '${sizeLabel(written)} of ${sizeLabel(upload.size)}',
              style: smallStyle(ws.textFaint),
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
          UploadBar(upload, width: 120),
        ],
      ),
    );
  }
}

class const _FileLine({
  required final String name,
  required final Widget trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const .symmetric(vertical: WsMetrics.space1),
      padding: const .fromLTRB(
        WsMetrics.space2,
        WsMetrics.space2,
        WsMetrics.space3,
        WsMetrics.space2,
      ),
      decoration: roundedBox(null, border: ws.border),
      child: Row(
        children: [
          Container(
            width: 24,
            height: 24,
            alignment: .center,
            decoration: roundedBox(ws.subtle),
            child: Icon(LucideIcons.file, size: 14, color: ws.textMuted),
          ),
          const SizedBox(width: WsMetrics.space3),
          Expanded(child: OneLine(name, uiStyle(ws.text))),
          const SizedBox(width: WsMetrics.space3),
          trailing,
        ],
      ),
    );
  }
}

class const MediaBlock({
  super.key,
  required super.views,
  required super.view,
  final bool readsFiles = true,
}) extends PageBlock {
  @override
  State<MediaBlock> createState() => _MediaBlockState();
}

class _MediaBlockState() extends State<MediaBlock> {
  BridgeMedia? _media;

  (Uint8List, Size)? _image;
  late final BlockWatch _changes;
  bool _hovered = false;
  final _more = OverlayPortalController();

  var _unreadable = false;

  WorkspaceState get _state => widget.views.state;

  @override
  void initState() {
    super.initState();
    _changes = BlockWatch(
      widget.views,
      widget.view.block,
      _read,
      _report,
      settled: false,
    );
    widget.views.blockRows[widget.view.id] = _rows;
  }

  @override
  void dispose() {
    _changes.dispose();
    if (widget.views.blockRows[widget.view.id] == _rows) {
      widget.views.blockRows.remove(widget.view.id);
    }
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _read() async {
    final BridgeMedia? media;
    try {
      media = (await _state.read(
        query(.media, page: widget.views.page, block: widget.view.block),
      )).media;
    } on Object catch (error) {
      _report(error);
      return;
    }
    if (!mounted || media == null || media == _media) return;
    setState(() => _media = media);
    if (widget.readsFiles &&
        _shownImages.contains(media.mediaType) &&
        media.size <= maxShown) {
      final image = await _decode(media.attachment);
      if (mounted && _media == media) setState(() => _image = image);
    }
  }

  Future<(Uint8List, Size)?> _decode(String attachment) async {
    try {
      final bytes = await _state.workspace.readAttachment(
        attachment: attachment,
      );
      final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
      try {
        final descriptor = await ui.ImageDescriptor.encoded(buffer);
        final size = Size(
          descriptor.width.toDouble(),
          descriptor.height.toDouble(),
        );
        descriptor.dispose();
        return (bytes, size);
      } finally {
        buffer.dispose();
      }
    } on Object {
      return null;
    }
  }

  Future<void> _saveAs() async {
    _more.hide();
    final media = _media;
    if (media == null) return;
    final BridgeDrawing? drawing;
    try {
      drawing = await readDrawing(widget.views, widget.view, 0, maxDocPages);
    } on Object catch (error) {
      return _report(error);
    }
    Uint8List? drawn;
    if (drawing?.elements.isNotEmpty ?? false) {
      drawn = await _drawn();
      if (drawn == null) tellMissing(_state, media, 'what is drawn on it');
    }
    await saveCopy(_state, media, drawn: drawn);
  }

  Future<Uint8List?> _drawn() async {
    final image = _image;
    if (image == null || !mounted) return null;
    final ws = context.ws;
    final board = widget.views.boardFor(widget.view);
    try {
      if (!board.loaded) await board.read();
      return board.loaded ? await drawnCopy(board, image.$1, ws) : null;
    } on Object {
      return null;
    } finally {
      widget.views.releaseBoard(widget.view);
    }
  }

  void _delete() {
    _more.hide();
    unawaited(widget.views.removeBlock(widget.view));
  }

  List<MenuEntry> _rows() => [
    MenuRow(
      icon: LucideIcons.download,
      label: 'Save as…',
      onTap: () => unawaited(_saveAs()),
    ),
    const MenuDivider(),
    MenuRow(
      key: const ValueKey('media Delete'),
      icon: LucideIcons.trash,
      label: 'Delete',
      danger: true,
      onTap: _delete,
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final media = _media;
    if (media == null) return const LoadingRow();
    if (media.mediaType == 'application/pdf' && !_unreadable) {
      return DocumentBlock(
        views: widget.views,
        view: widget.view,
        media: media,
        onUnreadable: () => setState(() => _unreadable = true),
      );
    }
    final image = _image;
    final Widget shown;
    if (image case (final bytes, final pixels)) {
      shown = LayoutBuilder(
        builder: (context, constraints) {
          final width = math.min(pixels.width, constraints.maxWidth);
          final ratio = MediaQuery.devicePixelRatioOf(context);
          return Align(
            alignment: .centerLeft,
            child: Stack(
              clipBehavior: .none,
              children: [
                ClipRRect(
                  borderRadius: .circular(WsMetrics.radius),
                  child: Image.memory(
                    bytes,
                    key: const Key('media image'),
                    width: width,
                    height: width * pixels.height / pixels.width,
                    cacheWidth: (width * ratio).round(),
                    fit: .contain,
                    gaplessPlayback: true,
                  ),
                ),
                Positioned.fill(
                  child: ImageInk(
                    views: widget.views,
                    view: widget.view,
                    pixels: pixels,
                    width: width,
                  ),
                ),
              ],
            ),
          );
        },
      );
    } else {
      shown = _FileLine(
        name: media.name,
        trailing: Text(
          '${sizeLabel(media.size)} · ${kindLabel(media.name, media.mediaType)}',
          style: smallStyle(ws.textFaint),
        ),
      );
    }
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Padding(
        padding: const .symmetric(vertical: WsMetrics.space1),
        child: Stack(
          children: [
            shown,
            Positioned(
              top: WsMetrics.space2,
              right: WsMetrics.space2,
              child: BlockBar(
                name: 'media',
                more: _more,
                hovered: _hovered,
                buttons: [
                  LiquidIconButton(
                    key: const Key('media save'),
                    icon: LucideIcons.download,
                    tooltip: 'Save as…',
                    onPressed: () => unawaited(_saveAs()),
                  ),
                ],
                rows: _rows(),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const MediaDropZone({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final int index,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<MediaDropZone> createState() => _MediaDropZoneState();
}

class _MediaDropZoneState() extends State<MediaDropZone> {
  bool? _above;

  bool _isAbove(Offset at) => at.dy < (context.size?.height ?? 0) / 2;

  BridgeTable? get _table => widget.view.tables.isEmpty
      ? widget.views.state.tables.value.byId(widget.view.block)
      : null;

  CellDrop? get _cell => widget.views.cellDrops[widget.view.id];

  void _at(Offset at, Offset global) {
    final bool? above = (_cell?.hover(global) ?? false) ? null : _isAbove(at);
    if (above != _above) setState(() => _above = above);
  }

  void _leave() {
    _cell?.leave();
    setState(() => _above = null);
  }

  Future<void> _drop(DropDoneDetails details) async {
    final above = _isAbove(details.localPosition);
    final cell = _cell;
    final inCell = cell?.hover(details.globalPosition) ?? false;
    cell?.leave();
    setState(() => _above = null);
    final views = widget.views;
    if (inCell) {
      return cell!.drop(
        await _sources(views.state, details),
        details.globalPosition,
      );
    }
    final paths = [for (final item in details.files) item.path];
    if (_table case final table? when onlyTables(paths)) {
      return importRows(context, views.state, table: table, paths: paths);
    }
    final index = widget.index;
    final target = widget.view;
    final replace =
        target.kind == .section &&
            index + 1 < (views.count ?? 0) &&
            await _blankSection(views, target.block)
        ? target.id
        : null;
    String? after = target.id;
    if (above || replace != null) {
      final previous = index > 0 ? await views.viewAt(index - 1) : null;
      if (index > 0 && previous == null) {
        views.state.report(
          'Liquid did not add the files, as the Page changed; drop them again.',
        );
        return;
      }
      after = previous?.id;
    }
    await addMedia(
      views,
      await _sources(views.state, details),
      after: after,
      replace: replace,
    );
  }

  Future<bool> _blankSection(PageViews views, String block) async {
    final answer = await views.state.read(
      query(.section, page: views.page, block: block),
    );
    return switch (answer.section) {
      [final only] =>
        only.style == .paragraph && only.runs.every((run) => run.text.isEmpty),
      _ => false,
    };
  }

  Future<List<MediaSource>> _sources(
    WorkspaceState state,
    DropDoneDetails details,
  ) {
    for (final item in details.files.whereType<DropItemDirectory>()) {
      state.report('Liquid adds files, not folders: “${item.name}”.');
    }
    return sourcesAt(state, [
      for (final item in details.files)
        if (item is! DropItemDirectory) item.path,
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final above = _above;
    return DropTarget(
      enable: DropScope.accepts(context),
      onDragEntered: (details) =>
          _at(details.localPosition, details.globalPosition),
      onDragUpdated: (details) =>
          _at(details.localPosition, details.globalPosition),
      onDragExited: (_) => DropScope.exit(context, _leave),
      onDragDone: (details) => unawaited(_drop(details)),
      child: Stack(
        clipBehavior: .none,
        children: [
          widget.child,
          if (above != null)
            Positioned(
              key: const Key('drop line'),
              left: 0,
              right: 0,
              top: above ? -1 : null,
              bottom: above ? null : -1,
              child: Container(height: 2, color: ws.accent),
            ),
          if (above != null)
            if (_table case final table?)
              Positioned.fill(
                child: DropHint(
                  icon: LucideIcons.table,
                  text:
                      'Drop .csv files to add rows to “${titled(table.name)}”',
                ),
              ),
        ],
      ),
    );
  }
}
