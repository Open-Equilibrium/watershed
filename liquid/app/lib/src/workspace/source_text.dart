import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../owns.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'source_table.dart';

const _pieceLength = 2000;

typedef _Piece = ({String text, bool ends});

List<_Piece> _piecesOf(String text) {
  final pieces = <_Piece>[];
  for (final line in text.split(RegExp(r'\r?\n'))) {
    var from = 0;
    do {
      var end = min(from + _pieceLength, line.length);
      final cut = end < line.length;
      if (cut && line.codeUnitAt(end) & 0xfc00 == 0xdc00) end--;
      pieces.add((text: line.substring(from, end), ends: !cut));
      from = end;
    } while (from < line.length);
  }
  pieces.add((text: pieces.removeLast().text, ends: false));
  return pieces;
}

class const SourceText(
  final String text, {
  super.key,
  required final List<Widget> head,
}) extends StatefulWidget {
  @override
  State<SourceText> createState() => _SourceTextState();
}

class _SourceTextState() extends State<SourceText> with Owns {
  late final _selection = own(_SourceSelection(() => widget.text));
  late var _pieces = _piecesOf(widget.text);

  @override
  void didUpdateWidget(SourceText old) {
    super.didUpdateWidget(old);
    if (old.text != widget.text) _pieces = _piecesOf(widget.text);
  }

  @override
  Widget build(BuildContext context) => SelectionArea(
    child: SelectionContainer(
      delegate: _selection,
      child: SourceScroll([
        SliverToBoxAdapter(
          child: SelectionContainer.disabled(
            child: Column(crossAxisAlignment: .stretch, children: widget.head),
          ),
        ),
        DecoratedSliver(
          key: const Key('source text'),
          decoration: roundedBox(null, border: context.ws.border),
          sliver: SliverPadding(
            padding: const .all(WsMetrics.space4),
            sliver: SliverList.builder(
              itemCount: _pieces.length,
              itemBuilder: (context, index) => _PieceText(
                _pieces[index],
                key: ValueKey((index, _pieces[index])),
              ),
            ),
          ),
        ),
      ]),
    ),
  );
}

class _SourceSelection(final String Function() text)
    extends StaticSelectionContainerDelegate {
  bool _all = false;

  @override
  SelectionResult dispatchSelectionEvent(SelectionEvent event) {
    _all = event is SelectAllSelectionEvent;
    return super.dispatchSelectionEvent(event);
  }

  @override
  SelectedContent? getSelectedContent() =>
      _all ? SelectedContent(plainText: text()) : super.getSelectedContent();
}

class const _PieceText(final _Piece piece, {super.key}) extends StatefulWidget {
  @override
  State<_PieceText> createState() => _PieceTextState();
}

class _PieceTextState() extends State<_PieceText> with Owns {
  late final _copied = own(_CopiedPiece(widget.piece));

  @override
  Widget build(BuildContext context) => SelectionContainer(
    delegate: _copied,
    child: Text(widget.piece.text.isEmpty ? ' ' : widget.piece.text),
  );
}

class _CopiedPiece(final _Piece _piece)
    extends StaticSelectionContainerDelegate {
  @override
  SelectedContent? getSelectedContent() {
    final content = super.getSelectedContent();
    if (content == null || !_piece.ends) return content;
    if (_piece.text.isEmpty) return const SelectedContent(plainText: '\n');
    return _piece.text.endsWith(content.plainText)
        ? SelectedContent(plainText: '${content.plainText}\n')
        : content;
  }
}
