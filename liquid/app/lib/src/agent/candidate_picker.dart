import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/theme.dart';

const _width = 280.0;
const _height = 320.0;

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
  String unread,
  String truncated,
  String searching,
  String searched,
  String Function(Object error) searchFailed,
});

class const CandidatePicker({
  super.key,
  required final IconData icon,
  required final CandidateWords words,
  required final bool enabled,
  required final Future<CandidateRead> Function() read,
  final Future<CandidateRead> Function(String query)? search,
  required final Future<void> Function(
    List<Candidate> add,
    List<Candidate> remove,
  )
  save,
}) extends StatefulWidget {
  @override
  State<CandidatePicker> createState() => _CandidatePickerState();
}

class _CandidatePickerState() extends State<CandidatePicker> {
  final _picked = <String, bool>{};
  final _known = <String, Candidate>{};
  int _opened = 0;
  CandidateRead? _loaded;
  (String, CandidateRead)? _searched;

  void _open() {
    _opened++;
    _picked.clear();
    _known.clear();
    _loaded = _searched = null;
  }

  void _close() {
    final add = <Candidate>[];
    final remove = <Candidate>[];
    for (final MapEntry(:key, :value) in _picked.entries) {
      final candidate = _known[key]!;
      if (candidate.on != value) (value ? add : remove).add(candidate);
    }
    if (add.isNotEmpty || remove.isNotEmpty) {
      unawaited(widget.save(add, remove));
    }
  }

  Future<Found> _read(
    String typed,
    Future<CandidateRead> read,
    ValueChanged<CandidateRead> keep,
  ) async {
    final opened = _opened;
    final answer = await read;
    if (opened != _opened) return const Found([]);
    for (final candidate in answer.candidates) {
      _known.putIfAbsent(candidate.key, () => candidate);
    }
    keep(answer);
    return _find(typed);
  }

  Found _find(String typed) {
    final CandidatePicker(:words, :search, :read) = widget;
    final loaded = _loaded;
    if (loaded == null) {
      return .later(() => _read(typed, read(), (it) => _loaded = it));
    }
    final query = typed.trim();
    if (_searched case (final text, final found) when text == query) {
      return Found([
        for (final candidate in found.candidates) _row(candidate),
      ], note: found.truncated ? words.searched : null);
    }
    final typedWords = searchWords(query);
    final asks = search != null && query.isNotEmpty && loaded.truncated;
    return Found(
      [
        for (final candidate in loaded.candidates)
          if (holdsWords(
            '${candidate.label} ${candidate.detail ?? ''}',
            typedWords,
          ))
            _row(candidate),
      ],
      note: !loaded.truncated
          ? null
          : search == null
          ? words.truncated
          : words.searching,
      then: asks
          ? () => _read(typed, search(query), (it) => _searched = (query, it))
          : null,
    );
  }

  MenuRow _row(Candidate candidate) {
    final muted = smallStyle(context.ws.textMuted);
    final on = _picked[candidate.key] ?? _known[candidate.key]!.on;
    return MenuRow(
      leading: switch (candidate.swatch) {
        final swatch? => ColourDot(swatch, size: 10),
        null => null,
      },
      label: candidate.label,
      detail: candidate.detail,
      trailing: switch (candidate.note) {
        final note? => Text(note, style: muted),
        null => null,
      },
      checked: on,
      onTap: () => setState(() => _picked[candidate.key] = !on),
    );
  }

  @override
  Widget build(BuildContext context) {
    final words = widget.words;
    return MenuButton<void>(
      width: _width,
      enabled: widget.enabled,
      onOpen: _open,
      onClose: _close,
      trigger: (open) => LiquidIconButton(
        icon: widget.icon,
        tooltip: words.open,
        onPressed: open,
        disabledReason: words.disabled,
      ),
      panel: (
        height: _height,
        build: (hide) => SearchMenu(
          searchKey: const Key('candidate search'),
          hint: words.search,
          empty: words.empty,
          failed: (error) =>
              _loaded == null ? words.unread : words.searchFailed(error),
          wait: const Duration(milliseconds: 300),
          onClose: hide,
          find: _find,
        ),
      ),
    );
  }
}
