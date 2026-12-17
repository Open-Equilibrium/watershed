import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const readOnly = 'the replica is read-only';
const refusal = 'Liquid did not save this change: the replica is read-only';

void main() {
  final kit = PageKit(statusBar: true);

  Future<void> show(WidgetTester tester, {SessionState? session}) async {
    if (session != null) {
      await session.loadStart();
      await session.openThread('thread-1', root: acmeRoot);
    }
    await kit.show(tester, const [], fresh: true, session: session);
  }

  SessionState agent() => SessionState(
    FakeAgentHost()..threadList = [threadOf('thread-1', title: 'Fix login')],
  );

  Finder title() => find.byKey(const Key('page-title'));
  String shownTitle(WidgetTester tester) =>
      tester.widget<TextField>(title()).controller!.text;
  String storedTitle() => kit.fake.pages.values.single.single.title;
  String pageId() => kit.fake.pages.values.single.single.id;
  Finder inSidebar(String text) =>
      find.descendant(of: find.byType(Sidebar), matching: find.text(text));
  Future<void> typeTitle(WidgetTester tester, String text) async {
    await tester.enterText(title(), text);
    await tester.pumpAndSettle();
    await tester.pumpAndSettle();
  }

  Future<void> shortcut(
    WidgetTester tester,
    LogicalKeyboardKey keyPressed, {
    bool shift = false,
  }) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(keyPressed);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> addPageInside(WidgetTester tester, String row) async {
    await tester.tapAt(
      tester.getCenter(inSidebar(row)),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a Page inside'));
    await tester.pumpAndSettle();
  }

  Future<void> dragRow(WidgetTester tester, Finder from, Finder onto) async {
    final drag = await tester.startGesture(
      tester.getCenter(from),
      kind: PointerDeviceKind.mouse,
    );
    await drag.moveBy(const Offset(0, -20));
    await tester.pump();
    await drag.moveTo(tester.getCenter(onto));
    await tester.pump();
    await drag.up();
    await tester.pumpAndSettle();
  }

  Map<String, String?> parentsOf(String area) => {
    for (final source in kit.fake.sourceList[area]!) source.name: source.parent,
  };

  testWidgets('a ⌘Z after Liquid renames keeps the new title', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');

    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    await kit.workspace.rename(pageId(), 'Porto');
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');

    await tester.tap(title());
    await tester.pumpAndSettle();
    await undo(tester);
    expect(shownTitle(tester), 'Porto');
    expect(storedTitle(), 'Porto');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a Page read started before a title edit does not replace the '
      'title typed since', (tester) async {
    await show(tester);
    await tester.tap(title());
    await tester.pumpAndSettle();
    kit.fake.deferredKinds = {BridgeQueryKind.pages};
    kit.fake.deferred = [];
    unawaited(kit.workspace.readPages(kit.fake.areas.single.id));
    await typeTitle(tester, 'A');
    await typeTitle(tester, 'AB');

    kit.fake.deferred!.first.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'AB');
  });

  testWidgets('the area’s + and ⇧⌘N add Pages, which nest', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');

    await tester.tap(find.byTooltip('New Page or Source'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('new page')));
    await tester.pumpAndSettle();
    await tester.pumpAndSettle();
    expect(inSidebar('Untitled'), findsOneWidget);
    expect(tester.widget<TextField>(title()).focusNode!.hasFocus, isTrue);
    await typeTitle(tester, 'Budget');

    await shortcut(tester, LogicalKeyboardKey.keyN, shift: true);
    await tester.pumpAndSettle();
    final area = kit.fake.areas.single.id;
    expect(kit.fake.pages[area]!.map((page) => page.title), [
      'Trip',
      'Budget',
      '',
    ]);

    await addPageInside(tester, 'Trip');
    await tester.pumpAndSettle();
    final trip = kit.fake.pages[area]!.first.id;
    expect(kit.fake.pages[area]![1].parent, trip);
    expect(kit.workspace.open.value?.page, kit.fake.pages[area]![1].id);
    expect(find.bySemanticsLabel('Collapse'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Collapse'));
    await tester.pumpAndSettle();
    expect(inSidebar('Untitled'), findsOneWidget);
    expect(find.bySemanticsLabel('Expand'), findsOneWidget);
  });

  testWidgets('a Page row’s + shows while keyboard focus is on it', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final add = find.byTooltip('Add a Page inside');
    double opacity() => tester
        .widget<Opacity>(
          find.ancestor(of: add, matching: find.byType(Opacity)).first,
        )
        .opacity;
    expect(opacity(), 0);
    await tabTo(tester, add);
    expect(opacity(), 1);
  });

  Future<String> twoPages(WidgetTester tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.fake.areas.single.id;
    await kit.workspace.newPage(area, show: false);
    await tester.pumpAndSettle();
    await kit.workspace.rename(kit.fake.pages[area]!.last.id, 'Budget');
    await tester.pumpAndSettle();
    return area;
  }

  testWidgets('a Page dropped on a Page row nests inside it', (tester) async {
    final area = await twoPages(tester);
    final trip = kit.fake.pages[area]!.first.id;
    await dragRow(tester, inSidebar('Budget'), inSidebar('Trip'));
    expect(kit.fake.pages[area]!.last.parent, trip);
  });

  testWidgets('a Source dropped on another Source row goes after it', (
    tester,
  ) async {
    await show(tester);
    final area = kit.fake.areas.single.id;
    await kit.fake.addSource(area: area, path: '/Users/benni/bank.csv');
    await kit.fake.addSource(area: area, path: '/Users/benni/notes.md');
    await tester.pumpAndSettle();

    await dragRow(tester, inSidebar('bank.csv'), inSidebar('notes.md'));
    expect(parentsOf(area), {'bank.csv': null, 'notes.md': null});
    expect(
      tester.getCenter(inSidebar('notes.md')).dy,
      lessThan(tester.getCenter(inSidebar('bank.csv')).dy),
    );
  });

  testWidgets('a Page and the agent session take turns', (tester) async {
    await show(tester, session: agent());
    expect(find.byType(ChatView), findsOneWidget);
    expect(find.byType(WorkspacePage), findsNothing);

    await tester.tap(inSidebar('Untitled'));
    await tester.pumpAndSettle();
    expect(find.byType(WorkspacePage), findsOneWidget);
    expect(find.byType(ChatView), findsNothing);

    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('session-thread-1')));
    await tester.pumpAndSettle();
    expect(find.byType(ChatView), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Library'));
    await tester.pumpAndSettle();
    await tester.tap(inSidebar('Untitled'));
    await tester.pumpAndSettle();
    await shortcut(tester, LogicalKeyboardKey.digit1);
    expect(find.byType(ChatView), findsOneWidget);
  });

  testWidgets('a Page read issued after a title is queued, and answered before '
      'it commits, keeps the title typed in the field and the sidebar', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(title());
    await tester.pumpAndSettle();
    kit.fake.gate = Completer<void>();
    kit.fake.gatedKinds = {BridgeMutationKind.renamePage};
    kit.fake.deferredKinds = {BridgeQueryKind.pages};
    kit.fake.deferred = [];
    await tester.enterText(title(), 'Porto');
    await tester.pump();
    unawaited(kit.workspace.readPages(kit.fake.areas.single.id));
    await tester.pump();

    kit.fake.deferred!.single.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');
    expect(inSidebar('Porto'), findsOneWidget);

    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Porto');
  });

  testWidgets('a refused rename shows the stored title', (tester) async {
    await show(tester);
    kit.fake.deferredKinds = {BridgeQueryKind.pages};
    kit.fake.deferred = [];
    await tester.enterText(title(), 'P');
    await tester.pumpAndSettle();
    kit.fake.refuseNext = 1;
    await tester.enterText(title(), 'Pl');
    await tester.pumpAndSettle();
    kit.fake.deferredKinds = {};
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
    expect(storedTitle(), 'P');
    expect(shownTitle(tester), 'P');
  });

  testWidgets('a Page title another client stores while a local rename awaits '
      'its acknowledgement shows the stored title once the rename settles', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(title());
    await tester.pumpAndSettle();
    kit.fake.ackGate = Completer<void>();
    await tester.enterText(title(), 'Porto');
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Porto');

    final area = kit.fake.pages.keys.single;
    final page = kit.fake.pages[area]!.single;
    kit.fake.pages[area] = [
      BridgePage(
        id: page.id,
        parent: page.parent,
        title: 'Lisbon',
        icon: page.icon,
        template: page.template,
        protected: page.protected,
      ),
    ];
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.pages, area: area, page: page.id),
    );
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');

    kit.fake.ackGate!.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Lisbon');
    expect(inSidebar('Lisbon'), findsOneWidget);
  });

  testWidgets('a Page read that another client’s change answers after the '
      'local rename settled shows the stored title', (tester) async {
    await show(tester);
    await tester.tap(title());
    await tester.pumpAndSettle();
    kit.fake.ackGate = Completer<void>();
    await tester.enterText(title(), 'Porto');
    await tester.pumpAndSettle();

    final area = kit.fake.pages.keys.single;
    final page = kit.fake.pages[area]!.single;
    kit.fake.pages[area] = [
      BridgePage(
        id: page.id,
        parent: page.parent,
        title: 'Lisbon',
        icon: page.icon,
        template: page.template,
        protected: page.protected,
      ),
    ];
    kit.fake.deferredKinds = {BridgeQueryKind.pages};
    kit.fake.deferred = [];
    kit.fake.announce(
      BridgeResource(
        kind: BridgeResourceKind.pages,
        area: area,
        page: page.id,
      ),
    );
    await tester.pump();
    kit.fake.ackGate!.complete();
    await tester.pumpAndSettle();

    kit.fake.deferredKinds = {};
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Lisbon');
  });

  testWidgets('a Page row’s Rename… names the Page in a dialog', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename…'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Porto');
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Porto');
    expect(shownTitle(tester), 'Porto');
    expect(inSidebar('Porto'), findsOneWidget);
  });

  testWidgets('a Page row’s Rename… that the store refuses shows the stored '
      'title again', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    kit.fake.refuseNext = 1;
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename…'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Porto');
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Trip');
    expect(shownTitle(tester), 'Trip');
    expectOne(inSidebar('Trip'));
    expectNone(inSidebar('Porto'));
  });

  testWidgets('a Page row’s Rename… that the store refuses shows one notice', (
    tester,
  ) async {
    await show(tester);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await typeTitle(tester, 'Trip');
    kit.fake.refuseNext = 1;
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename…'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Porto');
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    expect(
      notices.where((text) => text.startsWith('Liquid did not')),
      hasLength(1),
    );
  });
}
