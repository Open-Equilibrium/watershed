import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../agent/session_menus.dart';
import '../agent/tabs/tab_place.dart';
import '../theme/icons.dart';
import 'kept_tabs.dart';
import 'workspace_state.dart';

class Favorites(final WorkspaceState state)
    extends ValueNotifier<List<PagePlace>> {
  this : super(const []) {
    state.open.addListener(() {
      if (!selected) _clicked = null;
    });
  }

  final _at = <String, double>{};
  var _saved = Future<void>.value();
  var _clicking = false;
  OpenPage? _clicked;

  bool get selected =>
      _clicking || _clicked != null && identical(_clicked, state.open.value);

  Future<void> load() async {
    try {
      final kept = <PagePlace>[];
      for (final text in await state.workspace.favorites()) {
        final item = keptJson(text);
        if ((TabPlace.of(item), item['at']) case (
          final PagePlace place,
          final num at,
        )) {
          _at[place.id] = at.toDouble();
          kept.add(place);
        }
      }
      value = kept..sort((a, b) => _at[a.id]!.compareTo(_at[b.id]!));
      for (final table in {for (final place in value) ?place.open.rowOf}) {
        state.rowPages.watch(table);
      }
    } on Object catch (error) {
      state.readFailed(error);
    }
  }

  void click(VoidCallback open) {
    _clicking = true;
    open();
    _clicking = false;
    _clicked = state.open.value;
    notifyListeners();
  }

  bool accepts(OpenPage page) =>
      page.app == null &&
      page.inside.isEmpty &&
      (page.page.isEmpty ||
          !state.unsaved.holds(page.page) &&
              state.templates.holdingPage(page.page) == null &&
              (page.rowOf == null ||
                  state.rowPages[page.page]?.written == true ||
                  (state.currentPage.value?.page == page.page &&
                      (state.currentPage.value?.count ?? 0) > 0)));

  static PagePlace _place(OpenPage page) => page.list == null
      ? PagePlace(page).again
      : PagePlace(.repository(page.area, page.source!, .pullRequests));

  bool has(OpenPage page) => value.any((item) => item.id == _place(page).id);

  RowAction action(OpenPage page) => RowAction(
    has(page) ? 'Remove from Favorites' : 'Add to Favorites',
    () => has(page) ? _remove(page) : put(page, after: value.lastOrNull?.open),
    icon: LucideIcons.star,
  );

  void put(OpenPage page, {OpenPage? after}) {
    final place = _place(page);
    final next = [...value]..removeWhere((item) => item.id == place.id);
    final index = after == null
        ? 0
        : next.indexWhere((item) => item.id == PagePlace(after).id) + 1;
    final below = index < next.length ? _at[next[index].id]! : null;
    final above = index > 0 ? _at[next[index - 1].id]! : (below ?? 0) - 2;
    final at = below == null ? above + 1 : (above + below) / 2;
    value = next..insert(index, place);
    if (at != above && at != below) return _save(place, at);
    for (final (at, place) in next.indexed) {
      _save(place, at.toDouble());
    }
  }

  void _remove(OpenPage page) {
    final place = _place(page);
    if (selected && PagePlace(state.open.value!).id == place.id) {
      _clicked = null;
    }
    value = [...value]..removeWhere((item) => item.id == place.id);
    _save(place, null);
  }

  void _save(PagePlace place, double? at) {
    if (at != null) _at[place.id] = at;
    final value = at == null ? null : jsonEncode({...place.kept, 'at': at});
    _saved = _saved
        .then((_) => state.workspace.keepFavorite(id: place.id, value: value))
        .onError<Object>(
          (error, _) => state.report('Liquid did not save this: $error'),
        );
    unawaited(state.track(_saved));
  }
}
