import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../after_build.dart';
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
import 'media_block.dart';
import 'page_views.dart';
import 'pdf_notes.dart';
import 'pdf_pages.dart';
import 'sealed_pdf.dart';
import 'whiteboard_block.dart';
import 'workspace_state.dart';
import '../owns.dart';

class const DocumentBlock({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final BridgeMedia media,
  required final VoidCallback onUnreadable,
}) extends StatefulWidget {
  @override
  State<DocumentBlock> createState() => _DocumentBlockState();
}

class _DocumentBlockState() extends State<DocumentBlock> with Owns {
  late final BoardController _board = widget.views.boardFor(widget.view);
  final _opening = PdfOpening();
  PdfPages? _pdf;
  String? _failure;
  var _retry = false;
  var _incomplete = false;
  var _searchId = 0;
  var _placed = false;
  var _width = 0.0;
  var _finding = false;
  late final _findFocus = own(FocusNode(debugLabel: 'Document find'));
  var _query = '';
  var _current = 0;
  var _marks = <Rect>[];

  @override
  void initState() {
    super.initState();
    if (_board.pages case final pages?) {
      if (pages.attachment == widget.media.attachment) {
        _placed = true;
      } else {
        _board.pages = null;
      }
    }
    unawaited(_open());
  }

  Future<void> _open() async {
    final state = widget.views.state;
    final media = widget.media;
    try {
      if (defaultTargetPlatform == TargetPlatform.linux &&
          media.size > pdfLimit) {
        throw largePdf;
      }
      final pdf = media.size <= maxShown
          ? await _opening.open(
              () =>
                  state.workspace.readAttachment(attachment: media.attachment),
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
      pdf.onFailure = _failed;
      _board.title = media.name;
      final sheets = DocumentPages.layout(pdf.sizes);
      if (!listEquals(_board.pages?.sheets, sheets)) {
        _placed = false;
        _board.pages = .pdf(
          media.attachment,
          sheets,
          onDrawn: _board.notifyListeners,
        );
      }
      _board.pages!.attach(pdf, () {
        if (mounted) setState(() => _retry = true);
      });
      setState(() {});
    } on PdfUnreadable catch (error) {
      _failed(error);
    } on Object catch (error) {
      if (mounted) {
        state.report('Liquid could not show “${widget.media.name}”: $error');
        widget.onUnreadable();
      }
    }
  }

  void _failed(PdfUnreadable error) {
    if (!mounted) return;
    if (defaultTargetPlatform == TargetPlatform.linux &&
        error != largePdf &&
        error is! PdfUnsupported) {
      setState(() => _failure = error.message);
    } else {
      widget.views.state.report(error.message);
      widget.onUnreadable();
    }
  }

  Future<void> _save() async {
    final state = widget.views.state;
    final pdf = _pdf;
    if (pdf == null || pdf.inSealedPage) {
      await saveCopy(state, widget.media);
      return;
    }
    try {
      final elements = [
        for (var index = 0; index < pdf.sizes.length; index++)
          ...?(await state.read(
            query(
              .drawing,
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
    _opening.cancel();
    widget.views.releaseBoard(widget.view);
    super.dispose();
  }

  void _openFind() {
    if (!(_board.pages?.hasText ?? false)) return;
    setState(() => _finding = true);
    afterBuild(_findFocus.requestFocus);
  }

  void _closeFind() {
    _searchId++;
    _pdf?.cancelFind?.call();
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
    final id = ++_searchId;
    _query = query;
    final pdf = _pdf;
    var incomplete = false;
    List<PdfMatch> found;
    if (query.isEmpty) pdf?.cancelFind?.call();
    try {
      found = pdf == null || query.isEmpty ? const [] : await pdf.search(query);
      incomplete = query.isNotEmpty && pdf?.incomplete == true;
    } on PdfUnreadable {
      incomplete = true;
      found = const [];
    }
    if (!mounted || id != _searchId) return;
    _incomplete = incomplete;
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
    if (_marks.isEmpty) {
      if (_incomplete) unawaited(_search(_query));
      return;
    }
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
      ? (_incomplete ? 'Incomplete · Enter to retry' : 'No results')
      : '${_current + 1} of ${_marks.length}${_incomplete ? ' · Incomplete' : ''}';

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
    if (_failure case final message?) {
      return SizedBox(
        height: documentHeight,
        child: Column(
          mainAxisAlignment: .center,
          children: [
            Text(message),
            SecondaryButton(
              label: 'Retry',
              onPressed: () {
                setState(() {
                  _failure = null;
                  _retry = false;
                  _finding = false;
                });
                unawaited(_open());
              },
            ),
            SecondaryButton(
              label: 'Save original…',
              onPressed: () => unawaited(_save()),
            ),
          ],
        ),
      );
    }
    if (_board.pages == null) {
      return Container(
        key: const Key('document loading'),
        height: documentHeight,
        margin: const .symmetric(vertical: WsMetrics.space1),
        decoration: roundedBox(context.ws.subtle),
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
                  if (_retry)
                    LiquidIconButton(
                      icon: LucideIcons.refreshCw,
                      tooltip: 'Retry failed pages',
                      onPressed: () {
                        setState(() => _retry = false);
                        _board.pages?.retry();
                      },
                    ),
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
                    tooltip: _pdf?.inSealedPage == true
                        ? 'Save original… Printing and saving a copy with notes are not available on Linux yet.'
                        : 'Save as…',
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

class const ImageInk({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final Size pixels,
  required final double width,
}) extends StatefulWidget {
  @override
  State<ImageInk> createState() => _ImageInkState();
}

class _ImageInkState() extends State<ImageInk> {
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
      ..sheets = [.fromLTWH(0, 0, pixels.width, pixels.height)]
      ..zoom = widget.width / pixels.width
      ..origin = .zero;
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
