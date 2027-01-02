import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'core_workspace.dart';
import 'focus_kit.dart' show typeInto;

void main() {
  late CoreWorkspace core;
  late WorkspaceState state;
  late String area;
  late String first;

  unsavedPageView();

  setUp(() async {
    core = CoreWorkspace();
    state = WorkspaceState(core.bridge);
    addTearDown(state.dispose);
    state.open.value = await state.start();
    first = state.open.value!.page;
    await pumpEventQueue();
    area = state.areas.value.single.id;
    await state.readPages(area);
    core.applied.clear();
    core.asked.clear();
  });

  List<BridgeMutationKind> applied() => [
    for (final change in core.applied) change.kind,
  ];

  String start({String? parent}) {
    state.newPage(area, parent: parent);
    return state.open.value!.page;
  }

  test('a new Page is open at once and stored with its first character, as one '
      'Action that holds the title', () async {
    final page = start(parent: first);
    expect((state.open.value!.fresh, state.unsaved.holds(page)), (true, true));
    await state.rename(page, '');
    final views = PageViews(state, page)..start();
    await views.viewAt(0);
    await pumpEventQueue();
    expect((views.count, views.ready.value), (0, true));
    expect(core.applied, isEmpty);
    expect(core.asked.where((asked) => asked.page == page), isEmpty);
    expect(state.recent.value, isNot(contains(page)));

    final stored = state.rename(page, 'L');
    expect(state.unsaved.holds(page), isFalse);
    await Future.wait([stored, state.rename(page, 'Li')]);
    await pumpEventQueue();
    expect(applied(), [
      BridgeMutationKind.createPage,
      BridgeMutationKind.renamePage,
    ]);
    final create = core.applied.first;
    expect((create.id, create.parent, create.text), (page, first, 'L'));
    expect(state.titleOf(page), 'Li');
    expect(state.recent.value.first, page);
    views.dispose();
    await state.addTable(start());
    expect(applied().skip(2), [BridgeMutationKind.createPage]);
    await state.apply(mutation(.addSection, page: start(), text: 'Pack'));
    expect(applied().skip(3), [
      BridgeMutationKind.createPage,
      BridgeMutationKind.addSection,
    ]);
  });

  testWidgets('the title typed stays while the Page is not stored', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const []);
    kit.workspace.newPage(kit.core.areas.single.id);
    await tester.pumpAndSettle();
    final title = find.byKey(const Key('page-title'));
    kit.core.refuseKinds = {.createPage};
    await typeInto(tester, title, 'L');
    expect(tester.widget<TextField>(title).controller!.text, 'L');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    kit.core.refuseKinds = {};
    await typeInto(tester, title, 'Li');
    expect(kit.workspace.titleOf(kit.workspace.open.value!.page), 'Li');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('New Page puts the caret into the title, also when the new Page '
      'is shown already', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const []);
    final field = find.byKey(const Key('page-title'));
    bool typing() => tester.widget<TextField>(field).focusNode!.hasFocus;
    expect(typing(), isFalse, reason: 'an existing Page');
    for (var press = 0; press < 2; press++) {
      kit.workspace.newPage(kit.core.areas.single.id);
      await tester.pumpAndSettle();
      expect(typing(), isTrue);
      await tester.tapAt(tester.getCenter(find.byKey(const Key('page-tail'))));
      await tester.pumpAndSettle();
      expect(typing(), isFalse);
    }
  });

  test('a new Page inside a deleted one lands in the Area', () async {
    final page = start(parent: first);
    await state.apply(mutation(.deletePage, page: first));
    await pumpEventQueue();
    await state.rename(page, 'L');
    expect(core.applied.last.parent, isNull);
  });

  test(
    'a new Page asked for again is the same one until it is stored',
    () async {
      final page = start();
      expect(start(parent: first), isNot(page));
      expect(start(), page);
      await state.rename(page, 'Lisbon');
      expect(start(), isNot(page));
    },
  );

  test('a Page that could not be stored stays unsaved, says so once and keeps '
      'the title for the next try', () async {
    final sent = <(NoticeLevel, String)>[];
    state.notify = (level, text, {undo, open, openLabel, until}) =>
        sent.add((level, text));
    final page = start();
    core.refuseKinds = {.createPage, .addSection};
    await expectLater(
      state.apply(mutation(.addSection, page: page, text: 'Pack')),
      throwsA(anything),
    );
    await expectLater(state.rename(page, 'L'), throwsA(anything));
    expect(sent, [
      for (var at = 0; at < 2; at++)
        (NoticeLevel.error, 'Liquid did not save this change: refused'),
    ]);
    expect(state.unsaved.holds(page), isTrue);
    core.refuseKinds = {};
    await state.rename(page, 'Li');
    expect(core.applied.last.text, 'Li');
  });

  test('imported Markdown and an added Source take over the unsaved Page, and '
      'are only offered when something else is shown', () async {
    final notices = <String>[];
    state.notify = (_, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    start(parent: first);
    await state.importMarkdown(
      area,
      parent: first,
      paths: [core.file('trips.md')],
    );
    final imported = state.open.value!.page;
    expect(core.pagesOf(area).byTitle('trips').id, imported);
    expect(core.pagesOf(area).byTitle('trips').parent, first);

    start();
    await state.addSource(area, path: core.file('plan.pdf'));
    expect(state.open.value!.source, core.sourcesOf(area).single.id);
    expect(notices, isEmpty);

    await state.addSource(area, path: core.file('bill.pdf'));
    expect(notices, ['Added “bill.pdf”.']);
    expect(
      state.open.value!.source,
      core.sourcesOf(area).byName('plan.pdf').id,
    );
    expect(applied(), everyElement(BridgeMutationKind.createPage));

    final page = start();
    final adding = state.addSource(area, path: core.file('list.pdf'));
    state.dropPendingPlacements();
    await adding;
    expect(notices.last, 'Added “list.pdf”.');
    expect(state.open.value!.page, page);
  });
}

void unsavedPageView() {
  testWidgets('letters typed while a new Page first enters its Area stay with '
      'the caret behind them', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const []);
    kit.workspace.newPage(kit.core.areas.single.id);
    final page = kit.workspace.open.value!.page;
    await tester.pumpAndSettle();
    final title = find.byKey(const Key('page-title'));
    final listing = kit.core.holds['sources'] = Completer<void>();
    await tester.enterText(title, 'Fir');
    await tester.pumpAndSettle();
    await tester.enterText(title, 'Firs');
    await tester.pumpAndSettle();
    kit.core.holds.remove('sources');
    await letArrive(tester, listing);
    final shown = tester.widget<TextField>(title).controller!;
    expect((shown.text, shown.selection.baseOffset), ('Firs', 4));
    expect(kit.workspace.titleOf(page), 'Firs');
  });
}

extension on List<BridgePage> {
  BridgePage byTitle(String title) =>
      singleWhere((page) => page.title == title);
}

extension on List<BridgeSource> {
  BridgeSource byName(String name) =>
      singleWhere((source) => source.name == name);
}
