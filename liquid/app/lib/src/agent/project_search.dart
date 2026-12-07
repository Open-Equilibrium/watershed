import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/files.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _debounce = Duration(milliseconds: 150);

int _within(int value, int low, int high) =>
    value < low ? low : (value > high ? high : value);

class ProjectSearch extends StatefulWidget {
  const ProjectSearch({
    super.key,
    required this.session,
    required this.onOpen,
    required this.onClose,
  });

  final SessionBackend session;
  final void Function(String path, int line) onOpen;
  final VoidCallback onClose;

  @override
  State<ProjectSearch> createState() => _ProjectSearchState();
}

class _ProjectSearchState extends State<ProjectSearch> {
  final _text = TextEditingController();
  bool _caseSensitive = false;
  bool _wholeWord = false;
  bool _regex = false;
  BridgeContentSearch? _result;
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
    if (query.isEmpty) {
      setState(() {
        _result = null;
        _searching = false;
      });
      return;
    }
    setState(() => _searching = true);
    final BridgeContentSearch result;
    try {
      result = await widget.session.searchContents(
        query,
        caseSensitive: _caseSensitive,
        wholeWord: _wholeWord,
        regex: _regex,
      );
    } on Object {
      if (mounted && request == _request) {
        setState(() {
          _result = null;
          _searching = false;
        });
      }
      return;
    }
    if (!mounted || request != _request) return;
    setState(() {
      _result = result;
      _searching = false;
      _chosen = 0;
    });
  }

  void _toggle(void Function() flip) {
    flip();
    _changed();
  }

  Picker _choices(
    List<BridgeContentMatch> matches,
    Map<int, MenuEntry> before,
  ) => Picker(
    count: matches.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: (index) =>
        widget.onOpen(matches[index].path, matches[index].line.toInt()),
    before: before,
    field: _text,
    onEscape: widget.onClose,
  );

  TextSpan _line(BuildContext context, BridgeContentMatch match) {
    final ws = context.ws;
    final text = match.text;
    final children = <TextSpan>[];
    var at = 0;
    for (final span in match.spans) {
      final start = _within(span.start.toInt(), at, text.length);
      final end = _within(span.end.toInt(), start, text.length);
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

  Widget _option(
    BuildContext context, {
    required String label,
    required String tooltip,
    required bool on,
    required VoidCallback onTap,
  }) {
    final ws = context.ws;
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: () => _toggle(onTap),
        child: Container(
          width: WsMetrics.rowMenu,
          height: WsMetrics.rowMenu,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: on ? ws.accentSubtle : null,
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
          ),
          child: Text(
            label,
            style: monoStyle(context, color: on ? ws.accent : ws.textMuted),
          ),
        ),
      ),
    );
  }

  String _summary(BridgeContentSearch result) {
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
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space2,
      ),
      child: Text(
        message,
        style: TextStyle(
          fontSize: WsMetrics.fsSmall,
          color: result?.regexError != null ? ws.danger : ws.textMuted,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final matches = _result?.matches ?? const <BridgeContentMatch>[];
    final before = <int, MenuEntry>{};
    for (final (index, match) in matches.indexed) {
      if (index == 0 || matches[index - 1].path != match.path) {
        before[index] = MenuHeading(match.path);
      }
    }
    return LargeDialog(
      onClose: widget.onClose,
      alignment: Alignment.topCenter,
      child: Padding(
        padding: const EdgeInsets.only(top: 96),
        child: Focus(
          onKeyEvent: (node, event) => _choices(matches, before).key(event),
          child: FloatingPanel(
            key: const Key('project search'),
            width: 640,
            constraints: const BoxConstraints(maxHeight: 520),
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Container(
                    height: 48,
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    decoration: BoxDecoration(
                      border: Border(bottom: BorderSide(color: ws.border)),
                    ),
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
                            controller: _text,
                            autofocus: true,
                            onChanged: (_) => _changed(),
                            style: TextStyle(
                              fontSize: WsMetrics.fsProse,
                              color: ws.text,
                            ),
                            decoration: InputDecoration.collapsed(
                              hintText: 'Search project contents…',
                              hintStyle: TextStyle(color: ws.textFaint),
                            ),
                          ),
                        ),
                        _option(
                          context,
                          label: 'Aa',
                          tooltip: 'Match case',
                          on: _caseSensitive,
                          onTap: () {
                            _caseSensitive = !_caseSensitive;
                          },
                        ),
                        _option(
                          context,
                          label: 'ab',
                          tooltip: 'Match whole word',
                          on: _wholeWord,
                          onTap: () {
                            _wholeWord = !_wholeWord;
                          },
                        ),
                        _option(
                          context,
                          label: '.*',
                          tooltip: 'Use regular expression',
                          on: _regex,
                          onTap: () {
                            _regex = !_regex;
                          },
                        ),
                      ],
                    ),
                  ),
                  _status(context),
                  if (matches.isNotEmpty)
                    Flexible(
                      child: _choices(matches, before).menu((index, take) {
                        final match = matches[index];
                        return MenuRow.custom(
                          child: Text.rich(
                            _line(context, match),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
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
              ),
            ),
          ),
        ),
      ),
    );
  }
}
