import 'package:flutter/material.dart';

import '../format.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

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

class const RoutinePrompt(
  final String prompt, {
  super.key,
  final String label = 'Prompt',
  final double height = 180,
}) extends StatefulWidget {
  @override
  State<RoutinePrompt> createState() => _RoutinePromptState();
}

class _RoutinePromptState() extends State<RoutinePrompt> {
  final _scroll = ScrollController();
  final _text = GlobalKey();
  bool _focused = false;

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  List<TextSpan> _spans(WsPalette ws) {
    final prompt = widget.prompt;
    final spans = <TextSpan>[];
    var from = 0;
    for (final match in _spelled.allMatches(prompt)) {
      spans
        ..add(TextSpan(text: prompt.substring(from, match.start)))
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
    return spans..add(TextSpan(text: prompt.substring(from)));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      container: true,
      label: widget.label,
      child: Container(
        key: Key('routine ${widget.label.toLowerCase()}'),
        width: .infinity,
        constraints: BoxConstraints(maxHeight: widget.height),
        decoration: roundedBox(ws.recess),
        foregroundDecoration: _focused
            ? roundedBox(null, border: ws.focus, width: WsMetrics.focusWidth)
            : null,
        child: Actions(
          actions: {
            ScrollIntent: CallbackAction<ScrollIntent>(
              onInvoke: (intent) {
                ScrollAction().invoke(intent, _text.currentContext);
                return null;
              },
            ),
          },
          child: Focus(
            onFocusChange: (focused) => setState(() => _focused = focused),
            child: Scrollbar(
              controller: _scroll,
              child: SingleChildScrollView(
                controller: _scroll,
                padding: const .symmetric(
                  horizontal: WsMetrics.space4,
                  vertical: WsMetrics.space3,
                ),
                child: Text.rich(
                  key: _text,
                  TextSpan(children: _spans(ws)),
                  style: compactStyle(ws.text),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
