import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent/file_find.dart';
import '../editing/line_field.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import 'follow.dart';
import 'page_views.dart';
import 'reread.dart';
import 'workspace_state.dart';

typedef FindPlace = ({String view, String block, int index, bool title});

class PageFind(final PageViews views) extends FileFind {
  late final _sources = FollowedSources(
    views.state,
    changed: _refresh,
    failed: views.state.readFailed,
  );
  late final _read = Reread(_load);
  var _places = <FindPlace>[];
  int _generation = 0;
  ({String block, PageMatch hit, int step})? _wanted;
  FocusNode? _before;
  int _revealed = -1;
  int _cancelled = -1;
  void cancelPlacement() => _cancelled = steps;
  bool get placing => _cancelled != steps;
  bool keeps(FocusNode focus) => shown && _before == focus;

  FindPlace? get place => match == null ? null : _places[match!.text];

  void start({PageMatch? hit, String? block}) {
    if (!shown) _before = primaryFocus;
    if (hit != null) clear();
    open(query: hit?.word.textInside(hit.line));
    _wanted = hit == null ? null : (block: block!, hit: hit, step: steps);
    final PageViews(:state, :page) = views;
    _sources.sync([
      BridgeResource(kind: .outline, page: page),
      if (state.areaOfPage(page) case final area?)
        BridgeResource(kind: .pages, area: area),
    ]);
    _refresh();
  }

  void _refresh() {
    if (shown) unawaited(_read());
  }

  Future<void> _load() async {
    final generation = _generation;
    final PageViews(:state, :page) = views;
    if (!shown || state.unsaved.holds(page)) return;
    try {
      final rows = (await state.read(query(.pageText, page: page))).pageText;
      if (generation != _generation) return;
      _places = [
        (view: page, block: page, index: -1, title: true),
        for (final (index, row) in rows.indexed)
          (
            view: row.view,
            block: row.block,
            index: index,
            title: row.kind != .section && row.kind != .code,
          ),
      ];
      final texts = [state.titleOf(page), for (final row in rows) row.text];
      final wanted = _wanted;
      _wanted = null;
      bool Function(FileMatch)? prefer;
      if (wanted != null && wanted.step == steps) {
        final at = _places.indexWhere((p) => p.block == wanted.block);
        if (at >= 0) {
          final PageMatch(:line, :word) = wanted.hit;
          final before = line.startsWith('…') ? '' : '^';
          final after = line.endsWith('…') ? '' : r'$';
          final excerpt = line
              .replaceFirst(RegExp('^…'), '')
              .replaceFirst(RegExp(r'…$'), '');
          final found = RegExp(
            '$before${RegExp.escape(excerpt)}$after',
            multiLine: true,
          ).firstMatch(texts[at]);
          final offset =
              (found?.start ?? 0) + word.start - (before.isEmpty ? 1 : 0);
          prefer = (match) =>
              match.text == at &&
              (found == null || match.range.start == offset);
        }
      }
      read(texts, prefer: prefer);
    } on Object catch (error) {
      if (generation != _generation) return;
      clear();
      state.readFailed(error);
    }
  }

  @override
  void close() {
    _generation++;
    _sources.sync(const []);
    super.close();
    clear();
    _places = [];
    if (_before?.context?.mounted ?? false) _before!.requestFocus();
    _before = null;
  }

  @override
  void dispose() {
    _generation++;
    _sources.dispose();
    super.dispose();
  }
}

class const FindOnPage({
  super.key,
  required super.notifier,
  required super.child,
}) extends InheritedNotifier<PageFind> {
  static TextRange? range(BuildContext context, String? view) {
    final find = context
        .dependOnInheritedWidgetOfExactType<FindOnPage>()
        ?.notifier;
    return view != null && find?.place?.view == view
        ? find?.match?.range
        : null;
  }

  static List<LineMark> marks(
    BuildContext context,
    String? view,
    GlobalKey<LineFieldState> key, [
    List<LineMark> other = const [],
  ]) {
    final found = range(context, view);
    if (found == null) return other;
    final find = context.getInheritedWidgetOfExactType<FindOnPage>()!.notifier!;
    if (find.placing && find._revealed != find.steps) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (context.mounted &&
            find.placing &&
            find.place?.view == view &&
            find.match?.range == found &&
            find._revealed != find.steps &&
            key.currentState != null) {
          find._revealed = find.steps;
          key.currentState!.reveal(found, alignment: 0.3);
        }
      });
    }
    return [
      ...other,
      LineMark(found, context.ws.warning.withValues(alpha: 0.6)),
    ]..sort((a, b) => a.range.start.compareTo(b.range.start));
  }
}
