import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent/file_find.dart';
import '../editing/line_field.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import 'follow.dart';
import 'page_views.dart';
import 'page_writing.dart';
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
  String? _wanted;
  FocusNode? _before;
  int _revealed = -1;
  bool keeps(FocusNode focus) => shown && _before == focus;

  FindPlace? get place => match == null ? null : _places[match!.text];

  void start({String? query, String? block}) {
    if (!shown) _before = primaryFocus;
    if (query != null) clear();
    _wanted = block;
    open(query: query);
    _refresh();
  }

  void _refresh() {
    if (shown) unawaited(_read());
  }

  Future<void> _load() async {
    final generation = _generation;
    final PageViews(:state, :page) = views;
    final places = <FindPlace>[
      (view: page, block: page, index: -1, title: true),
    ];
    final texts = <String>[state.titleOf(page)];
    final sources = [
      BridgeResource(kind: .views, page: page),
      if (state.areaOfPage(page) case final area?)
        BridgeResource(kind: .pages, area: area),
    ];
    final from = <BridgeChange>[];
    try {
      if (state.unsaved.holds(page)) return;
      var start = 0;
      do {
        final part = await state.read(query(.views, page: page, start: start));
        if (generation != _generation) return;
        for (final view in part.views) {
          final index = start++;
          final BridgeQueryKind? kind;
          switch (view.kind) {
            case .section:
              kind = .section;
            case .code:
              kind = .code;
            case .database || .chart || .calculation:
              kind = null;
            default:
              continue;
          }
          var text = view.title;
          if (kind != null) {
            final answer = await state.read(
              query(kind, page: page, block: view.block),
            );
            if (generation != _generation) return;
            from.addAll(answer.drawnFrom);
            sources.add(
              BridgeResource(kind: .block, page: page, block: view.block),
            );
            text = kind == .section
                ? sectionText(answer.section).replaceFirst('\n', '')
                : answer.text ?? '';
          }
          places.add((
            view: view.id,
            block: view.block,
            index: index,
            title: kind == null,
          ));
          texts.add(text);
        }
        if (part.views.isEmpty || start >= part.count) break;
      } while (true);
      _sources.sync(sources, drawnFrom: from);
      _places = places;
      final wanted = _wanted;
      _wanted = null;
      read(
        texts,
        prefer: wanted == null
            ? null
            : places.indexWhere((p) => p.block == wanted),
      );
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
    if (find._revealed != find.steps) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (context.mounted &&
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
