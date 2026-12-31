import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _debounce = Duration(milliseconds: 150);

enum _Match(final String label, final String tooltip) {
  caseSensitive('Aa', 'Match case'),
  wholeWord('ab', 'Match whole word'),
  regex('.*', 'Use regular expression'),
}

class const ProjectSearch({
  super.key,
  required final SessionBackend session,
  required final void Function(String path, int line) onOpen,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<ProjectSearch> createState() => _ProjectSearchState();
}

class _ProjectSearchState() extends State<ProjectSearch> {
  final _text = TextEditingController();
  final _on = <_Match>{};
  ContentSearch? _result;
  bool _searching = false;
  Timer? _pending;
  int _request = 0;
  int _chosen = 0;

  @override
  void dispose() {
    _pending?.cancel();
    _text.dispose();
    super.dispose();
  }

  void _changed() {
    _pending?.cancel();
    _pending = Timer(_debounce, () => unawaited(_run()));
    setState(() {});
  }

  Future<void> _run() async {
    final query = _text.text;
    final request = ++_request;
    ContentSearch? result;
    if (query.isNotEmpty) {
      setState(() => _searching = true);
      try {
        result = await widget.session.searchContents(
          query,
          caseSensitive: _on.contains(_Match.caseSensitive),
          wholeWord: _on.contains(_Match.wholeWord),
          regex: _on.contains(_Match.regex),
        );
      } on Object {
        result = null;
      }
    }
    if (!mounted || request != _request) return;
    setState(() {
      _result = result;
      _searching = false;
      if (result != null) _chosen = 0;
    });
  }

  Picker _choices(List<ContentMatch> matches, Map<int, MenuEntry> before) =>
      Picker(
        count: matches.length,
        chosen: _chosen,
        onChoose: (index) => setState(() => _chosen = index),
        onTake: (index) =>
            widget.onOpen(matches[index].path, matches[index].line.toInt()),
        before: before,
        field: _text,
        onEscape: widget.onClose,
      );

  TextSpan _line(BuildContext context, ContentMatch match) {
    final ws = context.ws;
    final text = match.text;
    final children = <TextSpan>[];
    var at = 0;
    for (final span in match.spans) {
      final start = span.start.toInt().clamp(at, text.length);
      final end = span.end.toInt().clamp(start, text.length);
      if (start > at) children.add(TextSpan(text: text.substring(at, start)));
      children.add(
        TextSpan(
          text: text.substring(start, end),
          style: TextStyle(color: ws.accent, fontWeight: WsMetrics.fwMedium),
        ),
      );
      at = end;
    }
    if (at < text.length) children.add(TextSpan(text: text.substring(at)));
    return TextSpan(style: monoStyle(context), children: children);
  }

  Widget _option(BuildContext context, _Match match) {
    final ws = context.ws;
    final on = _on.contains(match);
    return Tooltip(
      message: match.tooltip,
      child: InkButton(
        selected: on,
        onTap: () {
          if (!_on.remove(match)) _on.add(match);
          _changed();
        },
        child: Container(
          width: WsMetrics.rowMenu,
          height: WsMetrics.rowMenu,
          alignment: .center,
          decoration: roundedBox(on ? ws.accentSubtle : null),
          child: Text(
            match.label,
            style: monoStyle(context, color: on ? ws.accent : ws.textMuted),
          ),
        ),
      ),
    );
  }

  String _summary(ContentSearch result) {
    final files = result.matches.map((match) => match.path).toSet().length;
    final plus = result.truncated ? '+' : '';
    return '${result.matches.length}$plus results in $files '
        '${files == 1 ? 'file' : 'files'}';
  }

  Widget _status(BuildContext context) {
    final ws = context.ws;
    final result = _result;
    final message = _searching
        ? 'Searching…'
        : result == null
        ? 'Type to search across your project.'
        : result.regexError != null
        ? 'Invalid regular expression'
        : result.matches.isEmpty
        ? 'No results found.'
        : _summary(result);
    return Padding(
      padding: const .symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space2,
      ),
      child: Text(
        message,
        style: smallStyle(
          result?.regexError != null ? ws.danger : ws.textMuted,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final matches = _result?.matches ?? const <ContentMatch>[];
    final before = <int, MenuEntry>{};
    for (final (index, match) in matches.indexed) {
      if (index == 0 || matches[index - 1].path != match.path) {
        before[index] = MenuHeading(match.path);
      }
    }
    Picker choices() => _choices(matches, before);
    return SearchPanel(
      panelKey: const Key('project search'),
      hint: 'Search project contents…',
      width: 640,
      choices: choices,
      onChanged: (_) => _changed(),
      onClose: widget.onClose,
      options: [for (final match in _Match.values) _option(context, match)],
      children: [
        _status(context),
        if (matches.isNotEmpty)
          Flexible(
            child: choices().menu((index, take) {
              final match = matches[index];
              return .custom(
                child: Text.rich(
                  _line(context, match),
                  maxLines: 1,
                  overflow: .ellipsis,
                ),
                leading: Text(
                  '${match.line}',
                  style: monoStyle(context, color: ws.textFaint),
                ),
                onTap: take,
              );
            }),
          ),
      ],
    );
  }
}

class const SearchPanel({
  super.key,
  required final Key panelKey,
  final Key? fieldKey,
  required final String hint,
  required final double width,
  required final ValueGetter<Picker> choices,
  required final ValueChanged<String> onChanged,
  required final VoidCallback onClose,
  final List<Widget> options = const [],
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: onClose,
      alignment: .topCenter,
      child: Padding(
        padding: const .only(top: 96),
        child: Focus(
          onKeyEvent: (node, event) => choices().key(event),
          child: FloatingPanel(
            key: panelKey,
            width: width,
            constraints: const BoxConstraints(maxHeight: 520),
            child: Material(
              type: .transparency,
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                children: [
                  Container(
                    height: 48,
                    padding: const .symmetric(horizontal: WsMetrics.space3),
                    decoration: ruledBox(ws),
                    child: Row(
                      children: [
                        Icon(
                          LucideIcons.search,
                          size: WsMetrics.iconMd,
                          color: ws.textFaint,
                        ),
                        const SizedBox(width: WsMetrics.space3),
                        Expanded(
                          child: TextField(
                            key: fieldKey,
                            controller: choices().field,
                            autofocus: true,
                            onChanged: onChanged,
                            style: TextStyle(
                              fontSize: WsMetrics.fsProse,
                              color: ws.text,
                            ),
                            decoration: .collapsed(
                              hintText: hint,
                              hintStyle: TextStyle(color: ws.textFaint),
                            ),
                          ),
                        ),
                        ...options,
                      ],
                    ),
                  ),
                  ...children,
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
