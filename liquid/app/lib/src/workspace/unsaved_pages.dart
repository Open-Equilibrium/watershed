import 'dart:ui' show VoidCallback;

import '../rust/api/workspace.dart';
import 'workspace_state.dart';

typedef NewPagePlace = ({String area, String? parent});

class UnsavedPages(final WorkspaceState _state) {
  final _places = <String, NewPagePlace>{};

  bool holds(String page) => _places.containsKey(page);

  NewPagePlace? placeOf(String page) => _places[page];

  void Function(OpenPage added, String told, {VoidCallback? undo}) opening(
    String area,
    bool Function()? here,
  ) {
    final page = _state.open.value?.page;
    final inputs = _state.pendingPlacementsDropped.value;
    final shown =
        here ??
        () => _places[page]?.area == area && _state.open.value?.page == page;
    return (added, told, {undo}) {
      void open() => _state.open.value = added;
      final awaited = _state.pendingPlacementsDropped.value == inputs;
      if (awaited && shown()) {
        open();
        if (undo != null) _state.inform(told, undo: undo);
      } else {
        _state.inform(told, undo: undo, open: open);
      }
    };
  }

  void start(String area, {String? parent}) {
    final place = (area: area, parent: parent);
    final page = _places.entries
        .where((known) => known.value == place)
        .firstOrNull
        ?.key;
    final shown = page ?? newId();
    _places[shown] = place;
    _state.openNew(
      () => _state.open.value = OpenPage(area, shown, fresh: true),
    );
    final views = _state.currentPage.value;
    if (views?.page == shown) views!.enterTitle?.call();
  }

  Future<BridgeApplied> store(String page, {String title = '', String? table}) {
    final place = _places.remove(page)!;
    final parent = place.parent;
    final stored = _state.created(
      page,
      mutation(
        .createPage,
        area: place.area,
        parent: parent == null || _state.areaOfPage(parent) == null
            ? null
            : parent,
        text: title,
        id: page,
        view: table,
      ),
    );
    return stored.then(
      (applied) {
        _state.visited(page);
        return applied;
      },
      onError: (Object error, StackTrace trace) {
        _places[page] = place;
        Error.throwWithStackTrace(error, trace);
      },
    );
  }
}
