import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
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
      await session.open('thread-1', root: acmeRoot);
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
  List<String?> renames() => [
    for (final mutation in kit.fake.applied)
      if (mutation.kind == BridgeMutationKind.renamePage) mutation.text,
  ];
  Finder inSidebar(String text) =>
      find.descendant(of: find.byType(Sidebar), matching: find.text(text));
  Finder header(String text) => find.descendant(
    of: find.byKey(const Key('page-header')),
    matching: find.text(text),
  );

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

  Future<void> composeNihon(WidgetTester tester) async {
    await tester.tap(title());
    await tester.pump();
    kit.fake.applied.clear();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'nihon',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 0, end: 5),
      ),
    );
    await tester.pump();
  }

  testWidgets('no agent: a blank Page, and one-line titles', (tester) async {
    await show(tester);
    expect(inSidebar('Private'), findsOneWidget);
    expect(inSidebar('Untitled'), findsOneWidget);
    expect(inSidebar('Threads'), findsOneWidget);
    expect(find.byType(ChatView), findsNothing);
    expect(tester.widget<TextField>(title()).focusNode!.hasFocus, isTrue);

    await typeTitle(tester, 'Trip to Lisbon');
    expect(storedTitle(), 'Trip to Lisbon');
    expect(inSidebar('Trip to Lisbon'), findsOneWidget);
    expect(header('Trip to Lisbon'), findsOneWidget);
    expect(header('Private'), findsOneWidget);

    await tester.enterText(title(), 'Plan\nnow');
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Plan now');
    kit.fake.refuse = readOnly;
    await typeTitle(tester, 'Plan now!');
    expect(shownTitle(tester), 'Plan now');
    expect(find.text(refusal), findsOneWidget);
  });

  testWidgets('the Explorer builds only the rows on screen', (tester) async {
    await show(tester);
    final area = kit.fake.areas.single.id;
    for (var number = 1; number <= 300; number++) {
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.createPage,
          area: area,
          text: 'Page $number',
        ),
      );
    }
    await tester.pumpAndSettle();
    expect(inSidebar('Page 1'), findsOneWidget);
    expect(inSidebar('Page 300'), findsNothing);
  });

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

  testWidgets('a Page row’s + adds a Page inside it, shown on hover or focus', (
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
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    expect(opacity(), 0);
    await mouse.moveTo(tester.getCenter(inSidebar('Trip')));
    await tester.pumpAndSettle();
    expect(opacity(), 1);
    await tester.tap(add);
    await tester.pumpAndSettle();
    final area = kit.fake.areas.single.id;
    final trip = kit.fake.pages[area]!.first.id;
    expect(kit.fake.pages[area]![1].parent, trip);
    expect(kit.workspace.open.value?.page, kit.fake.pages[area]![1].id);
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

  testWidgets('a Source dropped on a Page row nests inside it', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.fake.areas.single.id;
    final trip = kit.fake.pages[area]!.single.id;
    await kit.fake.addSource(area: area, path: '/Users/benni/bank.csv');
    await kit.fake.addSource(area: area, path: '/Users/benni/notes.md');
    await tester.pumpAndSettle();

    await dragRow(tester, inSidebar('notes.md'), inSidebar('Trip'));
    expect(parentsOf(area), {'bank.csv': null, 'notes.md': trip});
    expect(inSidebar('notes.md'), findsOneWidget);
  });

  Future<void> dragPageTo(WidgetTester tester, Finder from, Offset to) async {
    final drag = await tester.startGesture(
      tester.getCenter(from),
      kind: PointerDeviceKind.mouse,
    );
    await drag.moveBy(const Offset(0, -20));
    await tester.pump();
    await drag.moveTo(to);
    await tester.pump();
    await drag.up();
    await tester.pumpAndSettle();
  }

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

  testWidgets('a Page dropped on the lower edge of a row goes after it', (
    tester,
  ) async {
    final area = await twoPages(tester);
    final budget = kit.fake.pages[area]!.last.id;
    final edge = tester.getRect(find.byKey(ValueKey(budget)));
    await dragPageTo(
      tester,
      inSidebar('Trip'),
      Offset(edge.center.dx, edge.bottom - 2),
    );
    expect(
      [for (final page in kit.fake.pages[area]!) page.title],
      ['Budget', 'Trip'],
    );
    expect(kit.fake.pages[area]!.last.parent, isNull);
  });

  testWidgets('a Page dropped on its own subpage stays where it is', (
    tester,
  ) async {
    final area = await twoPages(tester);
    final trip = kit.fake.pages[area]!.first.id;
    await dragRow(tester, inSidebar('Budget'), inSidebar('Trip'));
    kit.fake.applied.clear();
    await dragRow(tester, inSidebar('Trip'), inSidebar('Budget'));
    expect(kit.fake.pages[area]!.first.id, trip);
    expect(kit.fake.pages[area]!.first.parent, isNull);
    expect(
      kit.fake.applied.where(
        (mutation) => mutation.kind == BridgeMutationKind.movePage,
      ),
      isEmpty,
    );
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

  testWidgets('Add a Source inside… under a Page row adds the file as its '
      'child and shows it', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.fake.areas.single.id;
    final trip = kit.fake.pages[area]!.single.id;
    SourcePlatform.pick = ({bool multiple = false}) async => [
      '/Users/benni/receipt.md',
    ];
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a Source inside…'));
    await tester.pumpAndSettle();

    expect(parentsOf(area), {'receipt.md': trip});
    expect(inSidebar('receipt.md'), findsOneWidget);
  });

  testWidgets('a Page and the agent session take turns', (tester) async {
    await show(tester, session: agent());
    expect(find.byType(ChatView), findsOneWidget);
    expect(find.byType(WorkspacePage), findsNothing);

    await tester.tap(inSidebar('Untitled'));
    await tester.pumpAndSettle();
    expect(find.byType(WorkspacePage), findsOneWidget);
    expect(find.byType(ChatView), findsNothing);

    await tester.tap(find.byKey(const Key('session-thread-1')));
    await tester.pumpAndSettle();
    expect(find.byType(ChatView), findsOneWidget);

    await tester.tap(inSidebar('Untitled'));
    await tester.pumpAndSettle();
    await shortcut(tester, LogicalKeyboardKey.digit1);
    expect(find.byType(ChatView), findsOneWidget);
  });

  testWidgets(
    'a refused change is an error notice, and a Workspace problem shows in the sidebar',
    (tester) async {
      final session = agent();
      await show(tester, session: session);
      kit.fake.refuse = readOnly;
      await shortcut(tester, LogicalKeyboardKey.keyN, shift: true);
      expectOne(find.text(refusal));
      expect(
        session.notice.value?.level,
        NoticeLevel.error,
        reason: 'a failure is an error notice',
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: AgentShell(
            state: agent(),
            workspaceProblem: 'another Liquid session holds this replica',
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        inSidebar('another Liquid session holds this replica'),
        findsOneWidget,
      );
    },
  );

  testWidgets('a title is renamed when its composition ends', (tester) async {
    await show(tester);
    await composeNihon(tester);
    await tester.pumpAndSettle();
    expect(renames(), isEmpty);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '日本',
        selection: TextSelection.collapsed(offset: 2),
      ),
    );
    await tester.pumpAndSettle();
    expect(renames(), ['日本']);
  });

  for (final (name, end) in <(String, Future<void> Function(WidgetTester))>[
    (
      'quitting',
      (tester) async {
        var drained = false;
        unawaited(kit.workspace.drain().then((_) => drained = true));
        await tester.pump();
        expect(drained, isTrue);
      },
    ),
    (
      'leaving the Page',
      (tester) async {
        await tester.tap(find.byTooltip('Settings'));
        await tester.pumpAndSettle();
      },
    ),
  ]) {
    testWidgets('$name writes an open composition', (tester) async {
      await show(tester);
      await composeNihon(tester);
      await end(tester);
      expect(renames(), ['nihon']);
    });
  }

  testWidgets('an older refused rename never wins', (tester) async {
    await show(tester);
    kit.fake.gate = Completer();
    await tester.enterText(title(), 'P');
    await tester.enterText(title(), 'Pl');
    kit.fake.refuseNext = 1;
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Pl');
    expect(shownTitle(tester), 'Pl');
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
}
