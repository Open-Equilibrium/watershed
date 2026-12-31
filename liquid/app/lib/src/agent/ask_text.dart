import 'package:flutter/material.dart';

import '../after_build.dart';
import '../format.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../owns.dart';

final _spelled = RegExp('<U\\+(?!003C>)[0-9A-F]{4,6}>');
final _written = RegExp('<U\\+[0-9A-F]{4,6}>');

bool spellsHidden(String text) => _spelled.hasMatch(text);

String promptSize(String prompt) {
  final hidden = _spelled.allMatches(prompt).length;
  final length = prompt.replaceAll(_written, ' ').runes.length;
  return 'Prompt · ${counted(length, 'character')}'
      '${hidden == 0 ? '' : ', ${counted(hidden, 'hidden character')} '
                'spelled out'}';
}

final _piece = RegExp(r'(?:<U\+[0-9A-F]{4,6}>|[^]){1,4000}\n?', unicode: true);

class const AskText(
  final String text, {
  super.key,
  final String label = 'Prompt',
  final double height = 180,
  final bool code = false,
}) extends StatefulWidget {
  @override
  State<AskText> createState() => _AskTextState();
}

class _AskTextState() extends State<AskText> with Owns {
  late final _scroll = own(ScrollController());
  bool _focused = false;
  bool _clipped = false;
  late List<String> _pieces = _cut();

  List<String> _cut() => [
    for (final piece in _piece.allMatches(widget.text)) piece[0]!,
  ];

  @override
  void initState() {
    super.initState();
    _measure();
  }

  @override
  void didUpdateWidget(AskText old) {
    super.didUpdateWidget(old);
    if (old.text != widget.text) _pieces = _cut();
  }

  void _measure() => afterBuild(() {
    final clipped = _scroll.position.maxScrollExtent > 1;
    if (clipped != _clipped) setState(() => _clipped = clipped);
  });

  List<TextSpan> _spans(int at) {
    final ws = context.ws;
    var text = _pieces[at];
    if (at < _pieces.length - 1 && text.endsWith('\n')) {
      text = text.substring(0, text.length - 1);
    }
    final spans = <TextSpan>[];
    var from = 0;
    for (final match in _spelled.allMatches(text)) {
      spans
        ..add(TextSpan(text: text.substring(from, match.start)))
        ..add(
          TextSpan(
            text: match[0],
            style: TextStyle(
              color: ws.warning,
              backgroundColor: ws.warningSubtle,
            ),
          ),
        );
      from = match.end;
    }
    return spans..add(TextSpan(text: text.substring(from)));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final AskText(:text, :label, :height, :code) = widget;
    final hidden = code ? _spelled.allMatches(text).length : 0;
    final note = [
      if (_clipped) 'Scroll to read all of it.',
      if (hidden > 0)
        '${counted(hidden, 'hidden character')} '
            '${hidden == 1 ? 'is' : 'are'} spelled out.',
    ].join(' ');
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Semantics(
          container: true,
          label: label,
          child: Container(
            key: Key('ask ${label.toLowerCase()}'),
            constraints: BoxConstraints(maxHeight: height),
            decoration: code ? null : roundedBox(ws.recess),
            foregroundDecoration: _focused
                ? roundedBox(
                    null,
                    border: ws.focus,
                    width: WsMetrics.focusWidth,
                  )
                : null,
            child: Actions(
              actions: {
                ScrollIntent: CallbackAction<ScrollIntent>(
                  onInvoke: (intent) {
                    ScrollAction().invoke(
                      intent,
                      _scroll.position.context.notificationContext,
                    );
                    return null;
                  },
                ),
              },
              child: Focus(
                onFocusChange: (focused) => setState(() => _focused = focused),
                child: NotificationListener<ScrollMetricsNotification>(
                  onNotification: (_) {
                    _measure();
                    return false;
                  },
                  child: Scrollbar(
                    controller: _scroll,
                    child: ListView.builder(
                      controller: _scroll,
                      shrinkWrap: true,
                      padding: code
                          ? .zero
                          : const .symmetric(
                              horizontal: 10,
                              vertical: WsMetrics.space3,
                            ),
                      itemCount: _pieces.length,
                      itemBuilder: (_, at) => ExcludeFocusTraversal(
                        child: SelectableText.rich(
                          TextSpan(children: _spans(at)),
                          style: code
                              ? monoStyle(context)
                              : compactStyle(ws.text),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (note.isNotEmpty) Text(note, style: captionStyle(ws.warning)),
      ],
    );
  }
}
