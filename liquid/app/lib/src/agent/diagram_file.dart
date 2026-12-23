import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diagram_picture.dart';

final renderMermaid = ValueNotifier(true);

final _name = RegExp(r'\.(mmd|mermaid)$', caseSensitive: false);
final _unsafe = RegExp(
  r'%%\s*\{|^\s*---|<\/?[A-Za-z]|<[!?]|@\s*\{|\b(?:img|image)\s*:|url\s*\(|'
  r'@import|(?:https?|data|blob|file):',
  caseSensitive: false,
  multiLine: true,
);

bool isMermaid(String path) => _name.hasMatch(path);

class DiagramFile extends StatelessWidget {
  const DiagramFile({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.all(WsMetrics.space7),
    child: _unsafe.hasMatch(text)
        ? Text(
            'This diagram contains resource URLs, markup, node metadata, or '
            'custom configuration. Show Mermaid source to inspect it safely.',
            style: smallStyle(context.ws.textMuted),
          )
        : DiagramPicture(
            source: text,
            code: Text(text, style: monoStyle(context)),
          ),
  );
}
