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
  KeepAliveHandle? _keep;
  FindPlace? _block;
  (int, FileMatch?)? _revealed;
  int _cancelled = -1;
  void cancelPlacement() => _cancelled = steps;
  bool get placing => _cancelled != steps;
  FocusNode? get origin => _before;

  int? indexOf(String view) =>
      _places.where((place) => place.view == view).firstOrNull?.index;

  FindPlace? get place => match == null ? _block : _places[match!.text];

  void start({PageMatch? hit, String? block}) {
    _block = null;
    if (!shown && hit == null) {
      _before = primaryFocus;
      if (_before?.context case final context?) {
        _keep = KeepAliveHandle();
        KeepAliveNotification(_keep!).dispatch(context);
      }
    }
    if (hit != null) clear();
    open(query: hit?.word.textInside(hit.line));
    _wanted = hit == null ? null : (block: block!, hit: hit, step: steps);
    _sources.sync([BridgeResource(kind: .outline, page: views.page)]);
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
      _revealed = null;
      final wanted = _wanted;
      _wanted = null;
      if (wanted == null || wanted.step != steps) {
        read(texts);
        return;
      }
      final at = _places.indexWhere((p) => p.block == wanted.block);
      final PageMatch(:line, :word) = wanted.hit;
      final excerpt = line
          .replaceFirst(RegExp('^…'), '')
          .replaceFirst(RegExp(r'…$'), '');
      final offset = word.start - (line.startsWith('…') ? 1 : 0);
      final token = RegExp(r'(?<![\p{L}\p{N}])[\p{L}\p{N}]+', unicode: true);
      bool accepts(FileMatch match) {
        if (match.text != at) return false;
        final start = match.range.start - offset;
        return start >= 0 &&
            texts[at].startsWith(excerpt, start) &&
            token.matchAsPrefix(texts[at], match.range.start)?.end ==
                match.range.end;
      }

      if (!read(texts, prefer: accepts)) {
        if (at >= 0) _block = _places[at];
        close();
      }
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
    _keep?.dispose();
    _keep = null;
    _before = null;
  }

  @override
  void dispose() {
    _generation++;
    _keep?.dispose();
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
    if (find.placing && find._revealed != (find.steps, find.match)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (context.mounted &&
            find.placing &&
            find.place?.view == view &&
            find.match?.range == found &&
            find._revealed != (find.steps, find.match) &&
            key.currentState != null) {
          find._revealed = (find.steps, find.match);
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
