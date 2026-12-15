import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/media.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board_controller.dart';
import '../whiteboard/document_pages.dart';
import 'document_find.dart';
import 'focus_gate.dart';
import 'media_block.dart';
import 'page_views.dart';
import 'pdf_notes.dart';
import 'pdf_pages.dart';
import 'whiteboard_block.dart';
import 'workspace_state.dart';

class DocumentBlock extends StatefulWidget {
  const DocumentBlock({
    super.key,
    required this.views,
    required this.view,
    required this.media,
    required this.onUnreadable,
  });

  final PageViews views;
  final BridgeView view;
  final BridgeMedia media;
  final VoidCallback onUnreadable;

  @override
  State<DocumentBlock> createState() => _DocumentBlockState();
}

class _DocumentBlockState extends State<DocumentBlock> {
  late final BoardController _board = widget.views.boardFor(widget.view);
  PdfPages? _pdf;
  var _placed = false;
  var _width = 0.0;
  var _finding = false;
  final _findFocus = FocusNode(debugLabel: 'Document find');
  var _query = '';
  var _current = 0;
  var _marks = <Rect>[];

  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  Future<void> _open() async {
    final state = widget.views.state;
    final media = widget.media;
    try {
      final pdf = media.size <= maxShown
          ? await PdfPages.open(
              await state.workspace.readAttachment(
                attachment: media.attachment,
              ),
            )
          : await PdfPages.openRanged(
              media.size,
              (start, length) => state.workspace.readAttachmentRange(
                attachment: media.attachment,
                start: start,
                length: length,
              ),
            );
      if (!mounted) {
        await pdf.close();
        return;
      }
      _pdf = pdf;
      _board
        ..title = widget.media.name
        ..pages = DocumentPages.pdf(pdf, onDrawn: _board.notifyListeners);
      setState(() {});
    } on PdfUnreadable {
      if (mounted) widget.onUnreadable();
    } on Object catch (error) {
      if (mounted) {
        state.report('Liquid could not show “${widget.media.name}”: $error');
        widget.onUnreadable();
      }
    }
  }

  Future<void> _save() async {
    final state = widget.views.state;
    final pdf = _pdf;
    if (pdf == null) {
      await saveCopy(state, widget.media);
      return;
    }
    try {
      final elements = [
        for (var index = 0; index < pdf.sizes.length; index++)
          ...?(await state.read(
            query(
              BridgeQueryKind.drawing,
              page: widget.views.page,
              block: widget.view.block,
              start: index,
              limit: 1,
            ),
          )).drawing?.elements,
      ];
      final notes = pdfNotes(pdf.boxes, elements);
      if (notes.isEmpty) {
        await saveCopy(state, widget.media);
        return;
      }
      if (pdf.pageByPage) {
        state.report(
          'Liquid cannot add notes to “${widget.media.name}” yet; it is over 100 MiB.',
        );
        return;
      }
      final path = await MediaPlatform.saveLocation(widget.media.name);
      if (path == null) return;
      await pdf.saveWithNotes(path, notes);
    } on Object catch (error) {
      state.report('Liquid did not save “${widget.media.name}”: $error');
    }
  }

  @override
  void dispose() {
    _findFocus.dispose();
    super.dispose();
  }

  void _openFind() {
    if (!(_board.pages?.hasText ?? false)) return;
    final request = widget.views.beginRequest();
    setState(() => _finding = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(request, _findFocus);
    });
  }

  void _closeFind() {
    _query = '';
    _current = 0;
    _marks = [];
    _publishMarks();
    setState(() => _finding = false);
  }

  void _publishMarks() {
    final pages = _board.pages;
    if (pages == null) return;
    pages
      ..marks = _marks
      ..current = _current;
    _board.notifyListeners();
  }

  Future<void> _search(String query) async {
    _query = query;
    final pdf = _pdf;
    final found = pdf == null || query.isEmpty
        ? const <PdfMatch>[]
        : await pdf.search(query);
    if (!mounted || query != _query) return;
    final sheets = _board.sheets;
    final boxes = pdf?.boxes ?? const <PdfBox>[];
    _current = 0;
    _marks = [
      for (final match in found)
        if (match.index < sheets.length && match.index < boxes.length)
          shownRect(
            boxes[match.index],
            match.rect,
          ).shift(sheets[match.index].topLeft),
    ];
    _publishMarks();
    if (_marks.isNotEmpty) _reveal(_marks.first);
    setState(() {});
  }

  void _step(int delta) {
    if (_marks.isEmpty) return;
    _current = (_current + delta + _marks.length) % _marks.length;
    _publishMarks();
    _reveal(_marks[_current]);
    setState(() {});
  }

  void _reveal(Rect mark) {
    _board.origin =
        mark.center - Offset(_width / 2, documentHeight / 2) / _board.zoom;
  }

  String get _label => _query.isEmpty
      ? ''
      : _marks.isEmpty
      ? 'No results'
      : '${_current + 1} of ${_marks.length}';

  void _place(double width) {
    _width = width;
    final sheets = _board.sheets;
    if (_placed || sheets.isEmpty || width <= 0) return;
    _placed = true;
    final widest = sheets.map((sheet) => sheet.width).reduce(math.max);
    _board
      ..zoom = ((width - 2 * DocumentPages.gap) / widest).clamp(
        BoardController.minZoom,
        BoardController.maxZoom,
      )
      ..origin = Offset(-width / 2 / _board.zoom, -DocumentPages.gap);
  }

  @override
  Widget build(BuildContext context) {
    if (_board.pages == null) {
      return Container(
        key: const Key('document loading'),
        height: documentHeight,
        margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
        decoration: BoxDecoration(
          color: context.ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
        ),
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        _place(constraints.maxWidth);
        return CallbackShortcuts(
          bindings: Fixed.findInDocument.bind([_openFind]),
          child: Stack(
            children: [
              DrawingFrame(
                views: widget.views,
                view: widget.view,
                name: 'document',
                height: documentHeight,
                buttons: [
                  if (_board.pages?.hasText ?? false)
                    LiquidIconButton(
                      key: const Key('document find'),
                      icon: LucideIcons.search,
                      tooltip: 'Find in the document',
                      onPressed: _openFind,
                    ),
                  LiquidIconButton(
                    key: const Key('document save'),
                    icon: LucideIcons.download,
                    tooltip: 'Save as…',
                    onPressed: () => unawaited(_save()),
                  ),
                ],
              ),
              if (_finding)
                Positioned(
                  top: WsMetrics.space3,
                  right: WsMetrics.space3,
                  child: DocumentFind(
                    focusNode: _findFocus,
                    label: _label,
                    onQuery: (query) => unawaited(_search(query)),
                    onStep: _step,
                    onClose: _closeFind,
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}

class ImageInk extends StatefulWidget {
  const ImageInk({
    super.key,
    required this.views,
    required this.view,
    required this.pixels,
    required this.width,
  });

  final PageViews views;
  final BridgeView view;

  final Size pixels;
  final double width;

  @override
  State<ImageInk> createState() => _ImageInkState();
}

class _ImageInkState extends State<ImageInk> {
  late final BoardController _board = widget.views.boardFor(widget.view);

  @override
  void dispose() {
    widget.views.releaseBoard(widget.view);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final pixels = widget.pixels;
    _board
      ..title = 'Image'
      ..fixed = true
      ..sheets = [Rect.fromLTWH(0, 0, pixels.width, pixels.height)]
      ..zoom = widget.width / pixels.width
      ..origin = Offset.zero;
    return DrawingFrame(
      views: widget.views,
      view: widget.view,
      name: 'image ink',
      height: widget.width * pixels.height / pixels.width,
      framed: false,
      bar: false,
    );
  }
}
