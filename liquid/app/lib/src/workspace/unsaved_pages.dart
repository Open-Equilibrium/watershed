import '../rust/api/workspace.dart';
import 'workspace_state.dart';

typedef NewPagePlace = ({String area, String? parent});

class UnsavedPages {
  UnsavedPages(this._state);

  final WorkspaceState _state;
  final _places = <String, NewPagePlace>{};

  bool holds(String page) => _places.containsKey(page);

  NewPagePlace? placeOf(String page) => _places[page];

  bool shownIn(String area) => _places[_state.open.value?.page]?.area == area;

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
  }

  Future<BridgeApplied> store(String page, {String title = '', String? table}) {
    final place = _places.remove(page)!;
    final parent = place.parent;
    final stored = _state.created(
      page,
      mutation(
        BridgeMutationKind.createPage,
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
