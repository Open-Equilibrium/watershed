import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _width = 280.0;
const _height = 320.0;
const _searchWait = Duration(milliseconds: 250);

typedef Candidate = ({
  String key,
  String label,
  String? detail,
  String? note,
  Color? swatch,
  bool on,
});

typedef CandidateRead = ({List<Candidate> candidates, bool truncated});

typedef CandidateWords = ({
  String open,
  String disabled,
  String search,
  String empty,
  String noMatch,
  String unread,
  String checked,
  String truncated,
  String searching,
  String searched,
  String Function(Object error) searchFailed,
});

class CandidatePicker extends StatefulWidget {
  const CandidatePicker({
    super.key,
    required this.icon,
    required this.words,
    required this.enabled,
    required this.read,
    this.search,
    required this.save,
  });

  final IconData icon;
  final CandidateWords words;
  final bool enabled;
  final Future<CandidateRead> Function() read;
  final Future<CandidateRead> Function(String query)? search;
  final Future<void> Function(List<Candidate> add, List<Candidate> remove) save;

  @override
  State<CandidatePicker> createState() => _CandidatePickerState();
}

class _CandidatePickerState extends State<CandidatePicker> {
  final _menu = OverlayPortalController();
  final _query = TextEditingController();
  final _picked = <String, bool>{};
  final _known = <String, Candidate>{};
  Timer? _typing;
  int _reads = 0;
  int _searches = 0;
  CandidateRead? _loaded;
  CandidateRead? _found;
  bool _searching = false;
  Object? _error;
  Object? _searchError;

  @override
  void dispose() {
    _typing?.cancel();
    _query.dispose();
    super.dispose();
  }

  void _hold(CandidateRead read) {
    for (final candidate in read.candidates) {
      _known.putIfAbsent(candidate.key, () => candidate);
    }
  }

  Future<void> _open() async {
    _query.clear();
    _picked.clear();
    _known.clear();
    final read = ++_reads;
    setState(() {
      _loaded = _found = null;
      _error = _searchError = null;
      _searching = false;
      _menu.show();
    });
    try {
      final loaded = await widget.read();
      if (!mounted || read != _reads) return;
      setState(() {
        _hold(loaded);
        _loaded = loaded;
      });
      if (loaded.truncated) _typed(_query.text);
    } on Object catch (error) {
      if (mounted && read == _reads) setState(() => _error = error);
    }
  }

  void _close() {
    if (!mounted || !_menu.isShowing) return;
    _typing?.cancel();
    _reads++;
    _searches++;
    final add = <Candidate>[];
    final remove = <Candidate>[];
    for (final MapEntry(:key, :value) in _picked.entries) {
      final candidate = _known[key]!;
      if (candidate.on != value) (value ? add : remove).add(candidate);
    }
    setState(_menu.hide);
    if (add.isNotEmpty || remove.isNotEmpty) {
      unawaited(widget.save(add, remove));
    }
  }

  void _typed(String text) {
    _typing?.cancel();
    final query = text.trim();
    final search = widget.search;
    final asks =
        search != null && query.isNotEmpty && _loaded?.truncated == true;
    final asked = ++_searches;
    setState(() {
      _searching = asks;
      _found = null;
      _searchError = null;
    });
    if (!asks) return;
    _typing = Timer(_searchWait, () async {
      try {
        final found = await search(query);
        if (!mounted || asked != _searches) return;
        setState(() {
          _hold(found);
          _found = found;
          _searching = false;
        });
      } on Object catch (error) {
        if (!mounted || asked != _searches) return;
        setState(() {
          _searchError = error;
          _searching = false;
        });
      }
    });
  }

  bool _on(Candidate candidate) =>
      _picked[candidate.key] ?? _known[candidate.key]?.on ?? candidate.on;

  List<Candidate> get _shown {
    if (_found case final found?) return found.candidates;
    final query = _query.text.trim().toLowerCase();
    return [
      for (final candidate in _loaded?.candidates ?? const <Candidate>[])
        if (query.isEmpty ||
            candidate.label.toLowerCase().contains(query) ||
            (candidate.detail?.toLowerCase().contains(query) ?? false))
          candidate,
    ];
  }

  String? get _note {
    final words = widget.words;
    if (_searchError case final error?) return words.searchFailed(error);
    if (_found case final found?) {
      return found.truncated ? words.searched : null;
    }
    if (_loaded?.truncated != true) return null;
    return widget.search == null ? words.truncated : words.searching;
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _menu,
    width: _width,
    height: _height,
    onTapOutside: (_) => _close(),
    menu: _panel,
    child: LiquidIconButton(
      icon: widget.icon,
      tooltip: widget.words.open,
      onPressed: widget.enabled
          ? () => _menu.isShowing ? _close() : unawaited(_open())
          : null,
      disabledReason: widget.words.disabled,
    ),
  );

  Widget _panel(BuildContext context) {
    final ws = context.ws;
    final words = widget.words;
    final shown = _shown;
    final muted = smallStyle(ws.textMuted);
    Widget said(String text) => Padding(
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: Text(text, style: muted),
    );
    return CallbackShortcuts(
      bindings: {const Keys(LogicalKeyboardKey.escape).activator: _close},
      child: FloatingPanel(
        width: _width,
        constraints: const BoxConstraints(maxHeight: _height),
        padding: const EdgeInsets.all(WsMetrics.space2),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Flexible(
              child: SingleChildScrollView(
                child: ChoiceList(
                  count: shown.length,
                  resetOn: _query.text,
                  header: Padding(
                    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                    child: TextField(
                      key: const Key('candidate search'),
                      controller: _query,
                      autofocus: true,
                      onChanged: _typed,
                      style: const TextStyle(fontSize: WsMetrics.fsCompact),
                      decoration: InputDecoration(
                        isDense: true,
                        hintText: words.search,
                        border: OutlineInputBorder(
                          borderRadius: BorderRadius.circular(WsMetrics.radius),
                        ),
                      ),
                    ),
                  ),
                  onChoose: (index) => setState(() {
                    final candidate = shown[index];
                    _picked[candidate.key] = !_on(candidate);
                  }),
                  itemBuilder: (context, index, _) =>
                      _row(shown[index], ws, muted),
                ),
              ),
            ),
            if (_error != null)
              said(words.unread)
            else if (_loaded == null || (_searching && shown.isEmpty))
              const LoadingRow()
            else if (shown.isEmpty)
              said(_query.text.trim().isEmpty ? words.empty : words.noMatch),
            if (_note case final note?) said(note),
          ],
        ),
      ),
    );
  }

  Widget _row(Candidate candidate, WsPalette ws, TextStyle muted) => Row(
    spacing: WsMetrics.space2,
    children: [
      if (candidate.swatch case final swatch?)
        Container(
          width: 10,
          height: 10,
          decoration: BoxDecoration(color: swatch, shape: BoxShape.circle),
        ),
      Expanded(
        child: Text.rich(
          TextSpan(
            text: candidate.label,
            children: [
              if (candidate.detail case final detail?)
                TextSpan(text: '  $detail', style: muted),
            ],
          ),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: uiStyle(ws.text),
        ),
      ),
      if (candidate.note case final note?) Text(note, style: muted),
      if (_on(candidate))
        Icon(
          LucideIcons.check,
          size: WsMetrics.iconMd,
          color: ws.accent,
          semanticLabel: widget.words.checked,
        ),
    ],
  );
}
