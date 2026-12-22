import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'package:liquid/src/workspace/workspace_state.dart';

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
      inside(find.byType(Sidebar), find.text(text));
  Future<void> typeTitle(WidgetTester tester, String text) async {
    await typeInto(tester, title(), text);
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
    await tap(tester, find.text('Add a Page inside'));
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

  void renameElsewhere(String title) {
    final MapEntry(key: area, value: pages) = kit.fake.pages.entries.single;
    final page = pages.single;
    kit.fake.pages[area] = [
      BridgePage(
        id: page.id,
        parent: page.parent,
        title: title,
        icon: page.icon,
        template: page.template,
        protected: page.protected,
      ),
    ];
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.pages, area: area, page: page.id),
    );
  }

  Future<void> renameTripToPorto(WidgetTester tester) async {
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Rename…'));
    await tester.enterText(find.byKey(const Key('rename name')), 'Porto');
    await tap(tester, find.text('Rename'));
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

    await tap(tester, title());
    await undo(tester);
    expect(shownTitle(tester), 'Porto');
    expect(storedTitle(), 'Porto');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a Page read started before a title edit does not replace the '
      'title typed since', (tester) async {
    await show(tester);
    await tap(tester, title());
    kit.fake.deferReads(BridgeQueryKind.pages);
    unawaited(kit.workspace.readPages(kit.fake.areas.single.id));
    await typeTitle(tester, 'A');
    await typeTitle(tester, 'AB');

    kit.fake.deferred!.first.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'AB');
  });

  testWidgets('the area’s + and ⇧⌘N add Pages, which nest and are stored '
      'with their first character', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');

    await tap(
      tester,
      inside(find.byType(AreaHeading), find.byTooltip('New Page')),
    );
    await tester.pumpAndSettle();
    expect(inSidebar('Untitled'), findsNothing);
    expect(storedTitle(), 'Trip');
    expect(tester.widget<TextField>(title()).focusNode!.hasFocus, isTrue);
    await typeTitle(tester, 'Budget');
    expectOne(inSidebar('Budget'));

    await shortcut(tester, LogicalKeyboardKey.keyN, shift: true);
    final area = kit.fake.areas.single.id;
    Iterable<String> stored() =>
        kit.fake.pages[area]!.map((page) => page.title);
    expect(stored(), ['Trip', 'Budget']);
    await typeTitle(tester, 'Notes');
    expect(stored(), ['Trip', 'Budget', 'Notes']);

    await addPageInside(tester, 'Trip');
    expect(stored(), hasLength(3));
    await typeTitle(tester, 'Hotels');
    final trip = kit.fake.pages[area]!.first.id;
    expect(kit.fake.pages[area]![1].parent, trip);
    expect(kit.workspace.open.value?.page, kit.fake.pages[area]![1].id);
    expectOne(find.bySemanticsLabel('Collapse'));

    await tap(tester, find.bySemanticsLabel('Collapse'));
    expect(inSidebar('Hotels'), findsNothing);
    expectOne(find.bySemanticsLabel('Expand'));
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
    await kit.workspace.apply(
      mutation(BridgeMutationKind.createPage, area: area, text: ''),
    );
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
    expectOne(find.byType(ChatView));
    expectNone(find.byType(WorkspacePage));

    await tap(tester, inSidebar('Untitled'));
    expectOne(find.byType(WorkspacePage));
    expectNone(find.byType(ChatView));

    await tap(tester, find.bySemanticsLabel('Messages'));
    await tap(tester, find.byKey(const Key('session-thread-1')));
    expectOne(find.byType(ChatView));

    await tap(tester, find.bySemanticsLabel('Library'));
    await tap(tester, inSidebar('Untitled'));
    await shortcut(tester, LogicalKeyboardKey.digit1);
    expectOne(find.byType(ChatView));
  });

  testWidgets('a Page read issued after a title is queued, and answered before '
      'it commits, keeps the title typed in the field and the sidebar', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, title());
    kit.fake.gate = Completer<void>();
    kit.fake.gatedKinds = {BridgeMutationKind.renamePage};
    kit.fake.deferReads(BridgeQueryKind.pages);
    await tester.enterText(title(), 'Porto');
    await tester.pump();
    unawaited(kit.workspace.readPages(kit.fake.areas.single.id));
    await tester.pump();

    kit.fake.deferred!.single.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');
    expectOne(inSidebar('Porto'));

    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Porto');
  });

  testWidgets('a refused rename shows the stored title', (tester) async {
    await show(tester);
    kit.fake.deferReads(BridgeQueryKind.pages);
    await typeInto(tester, title(), 'P');
    kit.fake.refuseNext = 1;
    await typeInto(tester, title(), 'Pl');
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expect(storedTitle(), 'P');
    expect(shownTitle(tester), 'P');
  });

  testWidgets('a Page title another client stores while a local rename awaits '
      'its acknowledgement shows the stored title once the rename settles', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, title());
    kit.fake.ackGate = Completer<void>();
    await typeInto(tester, title(), 'Porto');
    expect(storedTitle(), 'Porto');

    renameElsewhere('Lisbon');
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');

    kit.fake.ackGate!.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Lisbon');
    expectOne(inSidebar('Lisbon'));
  });

  testWidgets('a Page read that another client’s change answers after the '
      'local rename settled shows the stored title', (tester) async {
    await show(tester);
    await tap(tester, title());
    kit.fake.ackGate = Completer<void>();
    await typeInto(tester, title(), 'Porto');

    kit.fake.deferReads(BridgeQueryKind.pages);
    renameElsewhere('Lisbon');
    await tester.pump();
    kit.fake.ackGate!.complete();
    await tester.pumpAndSettle();

    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Lisbon');
  });

  testWidgets('a Page row’s Rename… names the Page in a dialog', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    await renameTripToPorto(tester);
    expect(storedTitle(), 'Porto');
    expect(shownTitle(tester), 'Porto');
    expectOne(inSidebar('Porto'));
  });

  testWidgets('a Page row’s Rename… that the store refuses shows the stored '
      'title again and one notice', (tester) async {
    await show(tester);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await typeTitle(tester, 'Trip');
    kit.fake.refuseNext = 1;
    await renameTripToPorto(tester);
    expect(storedTitle(), 'Trip');
    expect(shownTitle(tester), 'Trip');
    expectOne(inSidebar('Trip'));
    expectNone(inSidebar('Porto'));
    expect(
      notices.where((text) => text.startsWith('Liquid did not')),
      hasLength(1),
    );
  });
}
