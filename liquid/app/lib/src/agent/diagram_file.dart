import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diagram_page.dart' show longestDiagram;
import 'diagram_picture.dart';

final renderMermaid = ValueNotifier(true);

final _name = RegExp(r'\.(mmd|mermaid)$', caseSensitive: false);
final _unsafe = RegExp(
  r'%%\s*\{|^[^\S\r\n\u2028\u2029]*---|<\/?[A-Za-z]|<[!?]|@\s*\{|'
  r'\b(?:img|image)\s*:|url\s*\(|@import|(?:https?|data|blob|file):',
  caseSensitive: false,
  multiLine: true,
);

bool isMermaid(String path) => _name.hasMatch(path);

String? _refusal(String text) => text.length > longestDiagram
    ? 'This diagram is too large to show. Show Mermaid source to read it.'
    : _unsafe.hasMatch(text)
    ? 'This diagram contains resource URLs, markup, node metadata, or '
          'custom configuration. Show Mermaid source to inspect it safely.'
    : null;

class const DiagramFile({super.key, required final String text})
    extends StatefulWidget {
  @override
  State<DiagramFile> createState() => _DiagramFileState();
}

class _DiagramFileState() extends State<DiagramFile> {
  late var _refused = _refusal(widget.text);

  @override
  void didUpdateWidget(DiagramFile old) {
    super.didUpdateWidget(old);
    if (widget.text != old.text) _refused = _refusal(widget.text);
  }

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const .all(WsMetrics.space7),
    child: switch (_refused) {
      final refused? => Text(
        refused,
        style: smallStyle(context.ws.textMuted),
      ),
      null => DiagramPicture(
        source: widget.text,
        code: Text(widget.text, style: monoStyle(context)),
      ),
    },
  );
}
