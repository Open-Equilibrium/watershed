import 'package:flutter/material.dart';

import '../highlight.dart';
import '../theme/tokens.g.dart';

const codeBlockStyle = TextStyle(
  fontFamilyFallback: WsMetrics.fontMono,
  fontSize: WsMetrics.fsCompact,
);

typedef _Piece = ({String text, int open, Widget shown});

class const GrowingCode({
  super.key,
  required final String code,
  required final String language,
}) extends StatefulWidget {
  @override
  State<GrowingCode> createState() => _GrowingCodeState();
}

class _GrowingCodeState() extends State<GrowingCode> {
  static const _pieceLines = 64;
  static const _lineBreak = SizedBox(
    height: 0,
    child: ExcludeSemantics(child: Text('\n', style: codeBlockStyle)),
  );

  final _full = <_Piece>[];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _full.clear();
  }

  @override
  void didUpdateWidget(GrowingCode old) {
    super.didUpdateWidget(old);
    if (widget.language != old.language) _full.clear();
  }

  int? _endOfPiece(int from) {
    final code = widget.code;
    var at = from;
    for (var line = 1; ; line++) {
      at = code.indexOf('\n', at) + 1;
      if (at == 0 || at == code.length) return null;
      if (line >= _pieceLines && !code.startsWith('\n', at - 2)) return at;
    }
  }

  _Piece _piece(BuildContext context, String text) {
    final open = _full.isEmpty ? CodeLexer.none : _full.last.open;
    final read = highlightFrom(context, text, widget.language, open);
    return (
      text: text,
      open: read.open,
      shown: RepaintBoundary(
        child: Text.rich(read.span, style: codeBlockStyle),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final code = widget.code;
    var from = 0;
    var kept = 0;
    for (final (:text, open: _, shown: _) in _full) {
      final end = from + text.length;
      if (end + 1 >= code.length || !code.startsWith('$text\n', from)) break;
      from = end + 1;
      kept++;
    }
    _full.length = kept;
    for (var end = _endOfPiece(from); end != null; end = _endOfPiece(from)) {
      _full.add(_piece(context, code.substring(from, end - 1)));
      from = end;
    }
    return MergeSemantics(
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          for (final piece in _full) ...[piece.shown, _lineBreak],
          _piece(context, code.substring(from)).shown,
        ],
      ),
    );
  }
}
