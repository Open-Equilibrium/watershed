import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../search_menu.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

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
  final _on = <_Match>{};

  Future<Found> _read(String typed) async {
    final result = await widget.session.searchContents(
      typed,
      caseSensitive: _on.contains(_Match.caseSensitive),
      wholeWord: _on.contains(_Match.wholeWord),
      regex: _on.contains(_Match.regex),
    );
    if (result.regexError case final error?) throw FormatException(error);
    return mounted ? _found(result) : const Found([]);
  }

  Found _found(ContentSearch result) {
    final matches = result.matches;
    final files = matches.map((match) => match.path).toSet().length;
    return Found(
      [
        for (final (index, match) in matches.indexed) ...[
          if (index == 0 || matches[index - 1].path != match.path)
            MenuHeading(match.path),
          MenuRow.custom(
            label: match.text,
            leading: Text(
              '${match.line}',
              style: monoStyle(context, color: context.ws.textFaint),
            ),
            onTap: () => widget.onOpen(match.path, match.line.toInt()),
            child: Text.rich(
              _line(context, match),
              maxLines: 1,
              overflow: .ellipsis,
            ),
          ),
        ],
      ],
      note: matches.isEmpty
          ? null
          : '${matches.length}${result.truncated ? '+' : ''} results in '
                '$files ${files == 1 ? 'file' : 'files'}',
    );
  }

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
          setState(() => _on.remove(match) || _on.add(match));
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

  @override
  Widget build(BuildContext context) => SearchPalette(
    key: const Key('project search'),
    width: 640,
    menu: SearchMenu(
      searchKey: const Key('project search field'),
      hint: 'Search project contents…',
      empty: 'Type to search across your project.',
      failed: (error) => error is FormatException
          ? 'Invalid regular expression'
          : 'The project could not be searched.',
      wait: const Duration(milliseconds: 150),
      again: _on.map((match) => match.label).join(),
      roomy: true,
      tools: [for (final match in _Match.values) _option(context, match)],
      onClose: widget.onClose,
      find: (typed) =>
          typed.isEmpty ? const Found([]) : .later(() => _read(typed)),
    ),
  );
}
