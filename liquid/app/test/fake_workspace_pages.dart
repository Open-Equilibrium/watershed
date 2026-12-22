part of 'fake_workspace.dart';

extension _FakePages on FakeWorkspace {
  BridgeApplied? _pagesMutation(BridgeMutation mutation) {
    switch (mutation.kind) {
      case BridgeMutationKind.renameWorkspace ||
          BridgeMutationKind.setWorkspaceIcon:
        if (mutation.kind == BridgeMutationKind.renameWorkspace) {
          name = mutation.text!;
        } else {
          icon = mutation.text!;
        }
        _changed(const BridgeResource(kind: BridgeResourceKind.workspace));
        return _done();
      case BridgeMutationKind.createArea:
        final area = BridgeArea(id: _idOr(mutation.id), name: mutation.text!);
        areas.add(area);
        pages[area.id] = [];
        _changed(const BridgeResource(kind: BridgeResourceKind.areas));
        return _done(area: area.id);
      case BridgeMutationKind.renameArea:
        final at = areas.indexWhere((area) => area.id == mutation.area);
        if (at < 0) throw 'not found';
        areas[at] = BridgeArea(id: mutation.area!, name: mutation.text!);
        _changed(const BridgeResource(kind: BridgeResourceKind.areas));
        return _done();
      case BridgeMutationKind.createPage:
        final tree = pages[mutation.area]!;
        final page = BridgePage(
          id: _idOr(mutation.id),
          parent: mutation.parent,
          title: mutation.text!,
          icon: '',
          template: false,
          protected: false,
        );
        var at = tree.length;
        if (mutation.parent case final parent?) {
          at = tree.indexWhere((page) => page.id == parent) + 1;
          while (at < tree.length && _below(tree, tree[at], parent)) {
            at++;
          }
        }
        tree.insert(at, page);
        _changed(
          BridgeResource(kind: BridgeResourceKind.pages, area: mutation.area),
        );
        if (mutation.view case final view?) {
          _firstTable(page.id, view);
        }
        return _done(page: page.id);
      case BridgeMutationKind.renamePage || BridgeMutationKind.setPageIcon:
        final icon = mutation.kind == BridgeMutationKind.setPageIcon;
        for (final MapEntry(key: area, value: tree) in pages.entries) {
          final at = tree.indexWhere((page) => page.id == mutation.page);
          if (at < 0) continue;
          final page = tree[at];
          tree[at] = BridgePage(
            id: page.id,
            parent: page.parent,
            title: icon ? page.title : mutation.text!,
            icon: icon ? mutation.text! : page.icon,
            template: page.template,
            protected: page.protected,
          );
          _changed(
            BridgeResource(
              kind: BridgeResourceKind.pages,
              area: area,
              page: icon ? null : page.id,
            ),
          );
        }
        return _done();
      case BridgeMutationKind.createPageFrom || BridgeMutationKind.editTemplate
          when shipped.any((entry) => entry.id == mutation.template):
        final entry = shipped.singleWhere(
          (entry) => entry.id == mutation.template,
        );
        final edited = mutation.kind == BridgeMutationKind.editTemplate;
        if (edited) shipped.remove(entry);
        return _made(mutation, entry.title, entry.icon, template: edited);
      case BridgeMutationKind.setTemplateRemoved:
        final at = shipped.indexWhere((entry) => entry.id == mutation.template);
        shipped[at] = BridgeTemplateEntry(
          id: shipped[at].id,
          title: shipped[at].title,
          icon: shipped[at].icon,
          removed: mutation.on_,
        );
        _changed(const BridgeResource(kind: BridgeResourceKind.templates));
        return _done();
      case BridgeMutationKind.leaveAutomationsOff:
        for (final came in [...automations]) {
          if (came.cameWith != mutation.page) continue;
          _replaceAutomation(
            came.id,
            (kept) => BridgeWorkspaceAutomation(
              id: kept.id,
              setup: kept.setup,
              on_: kept.on_,
              owner: kept.owner,
              role: kept.role,
              missing: kept.missing,
            ),
          );
        }
        return _done();
      case BridgeMutationKind.setTemplateTables:
        return _done();
      case BridgeMutationKind.duplicatePage ||
          BridgeMutationKind.createPageFrom:
        final from = mutation.kind == BridgeMutationKind.duplicatePage
            ? mutation.page!
            : mutation.template!;
        final (area, source) = [
          for (final MapEntry(key: area, value: tree) in pages.entries)
            for (final page in tree)
              if (page.id == from) (area, page),
        ].single;
        final template =
            mutation.kind == BridgeMutationKind.duplicatePage && mutation.on_;
        return _made(
          mutation,
          mutation.kind == BridgeMutationKind.duplicatePage && !template
              ? '${source.title} copy'
              : source.title,
          source.icon,
          area: area,
          template: template,
        );
      case BridgeMutationKind.deletePage:
        final area = _areaOf(mutation.page!);
        final tree = pages[area]!;
        final gone = {mutation.page!};
        for (final page in tree) {
          if (gone.contains(page.parent)) gone.add(page.id);
        }
        tree.removeWhere((page) => gone.contains(page.id));
        for (final page in gone) {
          views.remove(page);
        }
        sourceList[area] = [
          for (final source in sourceList[area] ?? const <BridgeSource>[])
            if (!gone.contains(source.parent)) source,
        ];
        _changed(BridgeResource(kind: BridgeResourceKind.pages, area: area));
        _sourcesChanged(area);
        return _done();
      case BridgeMutationKind.movePage:
        final area = _areaOf(mutation.page!);
        final tree = pages[area]!;
        final from = tree.indexWhere((page) => page.id == mutation.page);
        var end = from + 1;
        while (end < tree.length && _below(tree, tree[end], mutation.page!)) {
          end++;
        }
        final parent = mutation.parent;
        if (parent != null &&
            (parent == mutation.page ||
                _below(
                  tree,
                  tree.firstWhere((page) => page.id == parent),
                  mutation.page!,
                ))) {
          throw 'a Page cannot move inside itself';
        }
        final moved = tree.sublist(from, end);
        tree.removeRange(from, end);
        final after = mutation.after;
        final String? newParent = after == null
            ? parent
            : tree.firstWhere((page) => page.id == after).parent;
        var at = tree.length;
        if (after != null || parent != null) {
          final anchor = after ?? parent!;
          at = tree.indexWhere((page) => page.id == anchor) + 1;
          if (after == null) {
            while (at < tree.length && _below(tree, tree[at], anchor)) {
              at++;
            }
          }
        }
        final root = moved.first;
        moved[0] = BridgePage(
          id: root.id,
          parent: newParent,
          title: root.title,
          icon: root.icon,
          template: root.template,
          protected: root.protected,
        );
        tree.insertAll(at, moved);
        _changed(BridgeResource(kind: BridgeResourceKind.pages, area: area));
        return _done();
      case BridgeMutationKind.insertTemplate:
        inserted.add((mutation.page!, mutation.after, mutation.template!));
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.setViewTable:
        final page = views[mutation.page]!;
        final at = page.indexWhere((view) => view.id == mutation.view);
        if (at < 0 || !tables.any((table) => table.id == mutation.block)) {
          throw 'not found';
        }
        page[at] = _withView(page[at], block: mutation.block);
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.setTile:
        final page = views[mutation.page]!;
        final at = page.indexWhere((view) => view.id == mutation.view);
        if (at < 0) throw 'not found';
        page[at] = _withView(page[at], tile: (mutation.tile,));
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.moveViews:
        final page = views[mutation.page]!;
        final from = page.indexWhere((view) => view.id == mutation.view);
        final to = page.indexWhere((view) => view.id == mutation.lastView);
        if (from < 0 || to < from) throw 'text position out of range';
        final run = page.sublist(from, to + 1);
        if (run.any((view) => view.id == mutation.after)) {
          throw 'text position out of range';
        }
        page.removeRange(from, to + 1);
        page.insertAll(
          mutation.after == null
              ? 0
              : page.indexWhere((view) => view.id == mutation.after) + 1,
          run,
        );
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.removeView:
        views[mutation.page]!.removeWhere((view) => view.id == mutation.view);
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.removeViews:
        final page = views[mutation.page]!;
        final from = page.indexWhere((view) => view.id == mutation.view);
        final to = page.indexWhere((view) => view.id == mutation.lastView);
        if (from < 0 || to < from) throw 'text position out of range';
        page.removeRange(from, to + 1);
        _viewsChanged(mutation.page);
        return _done();
      case BridgeMutationKind.renameView:
        final page = views[mutation.page]!;
        final at = page.indexWhere((view) => view.id == mutation.view);
        final shown = page[at];
        page[at] = _withView(shown, title: mutation.text!);
        _viewsChanged(mutation.page);
        if (shown.kind == BridgeBlockKind.database &&
            tables.any(
              (table) => table.id == shown.block && table.name.isEmpty,
            )) {
          _renameTable(shown.block, mutation.text!);
        }
        return _done();
      default:
        return null;
    }
  }

  void _firstTable(String page, String view) => _tablesMutation(
    mutation(
      BridgeMutationKind.addDatabaseBlock,
      page: page,
      id: view,
      text: '',
    ),
  );

  BridgeApplied _made(
    BridgeMutation mutation,
    String title,
    String icon, {
    required bool template,
    String? area,
  }) {
    final into = mutation.area ?? area!;
    final page = BridgePage(
      id: _idOr(mutation.id),
      parent: template ? null : mutation.parent,
      title: title,
      icon: icon,
      template: template,
      protected: false,
    );
    pages[into]!.add(page);
    views[page.id] = [];
    _changed(BridgeResource(kind: BridgeResourceKind.pages, area: into));
    if (template) {
      _changed(const BridgeResource(kind: BridgeResourceKind.templates));
    }
    return _done(page: page.id);
  }

  BridgeView _withView(
    BridgeView view, {
    String? title,
    BridgeBlockKind? kind,
    String? block,
    List<BridgeTab>? tabs,
    (BridgeTile?,)? tile,
  }) => BridgeView(
    id: view.id,
    block: block ?? view.block,
    title: title ?? view.title,
    kind: kind ?? view.kind,
    kindName: view.kindName,
    tabs: tabs ?? view.tabs,
    tile: tile == null ? view.tile : tile.$1,
  );

  String _areaOf(String page) => pages.entries
      .firstWhere((entry) => entry.value.any((shown) => shown.id == page))
      .key;

  BridgeView _newView(
    BridgeBlockKind kind, {
    String? id,
    String title = '',
    List<BridgeTab> tabs = const [],
  }) => BridgeView(
    id: id ?? _id(),
    block: _id(),
    title: title,
    kind: kind,
    tabs: tabs,
  );
  BridgeApplied _placeView(BridgeMutation mutation, BridgeView view) {
    final page = views.putIfAbsent(mutation.page!, () => []);
    page.insert(
      mutation.after == null
          ? 0
          : page.indexWhere((shown) => shown.id == mutation.after) + 1,
      view,
    );
    _viewsChanged(mutation.page);
    return _done(block: view.block, view: view.id);
  }

  void _viewsChanged(String? page) =>
      _changed(BridgeResource(kind: BridgeResourceKind.views, page: page));

  BridgeBlockKind? _kindOf(String page, String block) =>
      views[page]?.where((view) => view.block == block).firstOrNull?.kind;

  bool _isCode(String? block) => views.values.any(
    (page) => page.any(
      (view) => view.block == block && view.kind == BridgeBlockKind.code,
    ),
  );

  BridgeResource _blockResource(BridgeMutation mutation) => BridgeResource(
    kind: BridgeResourceKind.block,
    page: mutation.page,
    block: mutation.block,
  );

  bool _below(List<BridgePage> tree, BridgePage page, String parent) {
    for (var at = page.parent; at != null;) {
      if (at == parent) return true;
      at = tree.firstWhere((page) => page.id == at).parent;
    }
    return false;
  }
}
