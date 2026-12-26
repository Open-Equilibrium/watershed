import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'core_kit.dart';

const readOnly = 'the replica is read-only';
const refusal = 'Liquid did not save this change: the replica is read-only';

void main() {
  final kit = CoreKit(statusBar: true);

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
  String storedTitle() => kit.pages.single.title;
  String pageId() => kit.pages.single.id;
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
    await tester.sendKeyDownEvent(.metaLeft);
    if (shift) await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(keyPressed);
    if (shift) await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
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
      kind: .mouse,
    );
    await drag.moveBy(const Offset(0, -20));
    await tester.pump();
    await drag.moveTo(tester.getCenter(onto));
    await tester.pump();
    await drag.up();
    await tester.pumpAndSettle();
  }

  void renameElsewhere(String title) =>
      kit.change(mutation(.renamePage, page: pageId(), text: title));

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
    for (final source in kit.core.sourcesOf(area)) source.name: source.parent,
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
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a Page read started before a title edit does not replace the '
      'title typed since', (tester) async {
    await show(tester);
    await tap(tester, title());
    kit.core.deferReads(.pages);
    unawaited(kit.workspace.readPages(kit.core.areas.single.id));
    await typeTitle(tester, 'A');
    await typeTitle(tester, 'AB');

    kit.core.deferred!.first.complete();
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

    await shortcut(tester, .keyN, shift: true);
    final area = kit.core.areas.single.id;
    Iterable<String> stored() =>
        kit.core.pagesOf(area).map((page) => page.title);
    expect(stored(), ['Trip', 'Budget']);
    await typeTitle(tester, 'Notes');
    expect(stored(), ['Trip', 'Budget', 'Notes']);

    await addPageInside(tester, 'Trip');
    expect(stored(), hasLength(3));
    await typeTitle(tester, 'Hotels');
    final trip = kit.core.pagesOf(area).first.id;
    expect(kit.core.pagesOf(area)[1].parent, trip);
    expect(kit.workspace.open.value?.page, kit.core.pagesOf(area)[1].id);
    expectOne(find.bySemanticsLabel('Collapse'));

    await tap(tester, find.bySemanticsLabel('Collapse'));
    expect(inSidebar('Hotels'), findsNothing);
    expectOne(find.bySemanticsLabel('Expand'));

    await tabTo(tester, pressedBy(inSidebar('Trip')));
    await key(tester, .arrowRight);
    expectOne(inSidebar('Hotels'));
    await key(tester, .arrowRight);
    expectOne(inSidebar('Hotels'));
    await key(tester, .arrowLeft);
    expectNone(inSidebar('Hotels'));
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
    final area = kit.core.areas.single.id;
    await kit.workspace.apply(mutation(.createPage, area: area, text: ''));
    await tester.pumpAndSettle();
    await kit.workspace.rename(kit.core.pagesOf(area).last.id, 'Budget');
    await tester.pumpAndSettle();
    return area;
  }

  testWidgets('a Page dropped on a Page row nests inside it', (tester) async {
    final area = await twoPages(tester);
    final trip = kit.core.pagesOf(area).first.id;
    await dragRow(tester, inSidebar('Budget'), inSidebar('Trip'));
    expect(kit.core.pagesOf(area).last.parent, trip);
  });

  testWidgets('a Source dropped on another Source row goes after it', (
    tester,
  ) async {
    await show(tester);
    final area = kit.core.areas.single.id;
    kit.core.addSource('bank.csv');
    kit.core.addSource('notes.md');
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
    await shortcut(tester, .digit1);
    expectOne(find.byType(ChatView));
  });

  testWidgets('a Page read issued after a title is queued, and answered before '
      'it commits, keeps the title typed in the field and the sidebar', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, title());
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.renamePage};
    kit.core.deferReads(.pages);
    await tester.enterText(title(), 'Porto');
    await tester.pump();
    unawaited(kit.workspace.readPages(kit.core.areas.single.id));
    await tester.pump();

    kit.core.deferred!.single.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');
    expectOne(inSidebar('Porto'));

    kit.core.gate!.complete();
    await tester.pumpAndSettle();
    expect(storedTitle(), 'Porto');
  });

  testWidgets('a refused rename shows the stored title', (tester) async {
    await show(tester);
    kit.core.deferReads(.pages);
    await typeInto(tester, title(), 'P');
    kit.core.refuseNext = 1;
    await typeInto(tester, title(), 'Pl');
    kit.core.resumeReads();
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
    kit.core.ackGate = Completer<void>();
    await typeInto(tester, title(), 'Porto');
    expect(storedTitle(), 'Porto');

    renameElsewhere('Lisbon');
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Porto');

    kit.core.ackGate!.complete();
    await tester.pumpAndSettle();
    expect(shownTitle(tester), 'Lisbon');
    expectOne(inSidebar('Lisbon'));
  });

  testWidgets('a Page read that another client’s change answers after the '
      'local rename settled shows the stored title', (tester) async {
    await show(tester);
    await tap(tester, title());
    kit.core.ackGate = Completer<void>();
    await typeInto(tester, title(), 'Porto');

    kit.core.deferReads(.pages);
    renameElsewhere('Lisbon');
    await tester.pump();
    kit.core.ackGate!.complete();
    await tester.pumpAndSettle();

    kit.core.resumeReads();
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

  testWidgets('a Page row still names, saves and deletes its Page after its '
      'Area was folded and unfolded', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.core.areas.single.id;
    kit.change(
      mutation(.createPage, area: area, text: 'Day one', parent: pageId()),
    );
    await tester.pumpAndSettle();
    Future<void> foldAndUnfold(String title) async {
      for (final folded in [true, false]) {
        kit.workspace.toggleFold(area);
        await tester.pumpAndSettle();
        expect(inSidebar(title), folded ? findsNothing : findsOneWidget);
      }
    }

    Future<void> choose(String title, String act) async {
      await tester.tapAt(
        tester.getCenter(inSidebar(title)),
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text(act));
    }

    await foldAndUnfold('Trip');
    await choose('Trip', 'Delete');
    expectOne(find.text('Delete the Page “Trip”?'));
    await tap(tester, find.text('Cancel'));
    await renameTripToPorto(tester);
    expectOne(inSidebar('Porto'));
    await foldAndUnfold('Porto');
    await choose('Porto', 'Save as template');
    expect(kit.core.pagesOf(area).where((page) => page.template), hasLength(1));
  });

  testWidgets('a Page row’s Rename… that the store refuses shows the stored '
      'title again and one notice', (tester) async {
    await show(tester);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel}) =>
        notices.add(text);
    await typeTitle(tester, 'Trip');
    kit.core.refuseNext = 1;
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
