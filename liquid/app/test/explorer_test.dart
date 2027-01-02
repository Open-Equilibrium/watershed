import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/side_row.dart';
import 'package:liquid/src/controls.dart' show InkButton;
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/favorites.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> show(WidgetTester tester, {SessionState? session}) async {
    if (session != null) {
      await session.loadStart();
      await session.openThread('thread-1', root: acmeRoot);
    }
    await kit.show(tester, const [], fresh: true, session: session);
  }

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

  Future<void> dragRow(
    WidgetTester tester,
    Finder from,
    Finder onto, {
    bool edge = false,
  }) async {
    final drag = await tester.startGesture(
      tester.getCenter(from),
      kind: .mouse,
    );
    await drag.moveBy(const Offset(0, -20));
    await tester.pump();
    final box = tester.getRect(onto);
    await drag.moveTo(
      edge ? box.bottomCenter - const Offset(0, 3) : box.center,
    );
    await tester.pump();
    await drag.up();
    await tester.pumpAndSettle();
  }

  Future<void> renameTripToPorto(WidgetTester tester) async {
    await tester.tapAt(
      tester.getCenter(inSidebar('Trip')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Rename…'));
    await tester.enterText(find.byKey(const Key('Name field')), 'Porto');
    await tap(tester, find.text('Rename'));
  }

  testWidgets('Favorites keep a flat copy above the Areas until removed', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    await tester.tap(inSidebar('Trip'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Add to Favorites'));
    expect(inSidebar('Trip'), findsNWidgets(2));
    expect(
      tester.getBottomLeft(inSidebar('Pages')).dy,
      lessThan(tester.getTopLeft(inSidebar('Favorites')).dy),
    );
    expect(
      tester.getTopLeft(inSidebar('Trip').first).dy,
      lessThan(tester.getTopLeft(find.byType(AreaHeading).first).dy),
    );
    await tester.tap(inSidebar('Trip').first, buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Remove from Favorites'));
    expectNone(inSidebar('Favorites'));
    expectOne(inSidebar('Trip'));
  });

  testWidgets(
    'a Page dropped into Favorites stays in its Area and moves by keyboard',
    (tester) async {
      await show(tester);
      await typeTitle(tester, 'Trip');
      await tap(tester, find.byKey(const Key('page menu')));
      await tap(tester, find.text('Add to Favorites'));
      await shortcut(tester, .keyN, shift: true);
      await typeTitle(tester, 'Hotels');
      await dragRow(tester, inSidebar('Hotels'), inSidebar('Trip').first);
      expect(inSidebar('Hotels'), findsNWidgets(2));
      expect(kit.pages.every((page) => page.parent == null), isTrue);
      final first = inSidebar('Hotels').first;
      await dragRow(tester, first, inSidebar('Trip').last);
      expect(kit.pages.every((page) => page.parent == null), isTrue);
      await tabTo(
        tester,
        find.ancestor(of: first, matching: find.byType(InkButton)).first,
      );
      await shortcut(tester, .arrowUp, shift: true);
      expect(
        tester.getTopLeft(first).dy,
        lessThan(tester.getTopLeft(inSidebar('Trip').first).dy),
      );
      await tap(tester, first);
      expectOne(inside(find.byType(SoftStart), inSidebar('Hotels')));
      await tap(tester, find.bySemanticsLabel('Fold Favorites'));
      expectOne(inSidebar('Hotels'));
    },
    variant: TargetPlatformVariant.only(.macOS),
  );

  testWidgets('a Page opened while another is deleted stays open', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.core.areas.single.id;
    for (final title in ['Hotels', 'Notes']) {
      await kit.workspace.apply(mutation(.createPage, area: area, text: title));
    }
    await tester.pumpAndSettle();
    OpenPage named(String title) =>
        OpenPage(area, kit.pages.firstWhere((p) => p.title == title).id);
    kit.workspace.open.value = named('Trip');
    await tester.pumpAndSettle();
    final deleting = kit.workspace.deletePage(area, named('Trip').page);
    kit.workspace.open.value = named('Notes');
    await deleting;
    await tester.pumpAndSettle();
    expectNone(inSidebar('Trip'));
    expect(kit.workspace.open.value?.page, named('Notes').page);
  });

  testWidgets('a deleted favorite returns on Undo with its current title', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    kit.workspace.open.value = OpenPage(kit.core.areas.single.id, pageId());
    await tester.pumpAndSettle();
    await shortcut(tester, .keyK);
    final bar = find.byKey(const Key('command center'));
    await typeInto(tester, inside(bar, find.byType(TextField)), '>fav');
    await tap(tester, inside(bar, find.text('Add to Favorites')));
    await tap(tester, inSidebar('Trip').first);
    expectOne(
      find.ancestor(
        of: inSidebar('Trip').first,
        matching: find.byType(SoftStart),
      ),
    );
    await kit.workspace.rename(pageId(), 'Porto');
    await tester.pumpAndSettle();
    expect(inSidebar('Porto'), findsNWidgets(2));
    final trip = pageId();
    await shortcut(tester, .keyN, shift: true);
    await typeTitle(tester, 'Notes');
    await kit.workspace.deletePage(kit.core.areas.single.id, trip);
    await tester.pumpAndSettle();
    expectNone(inSidebar('Favorites'));
    expectOne(inSidebar('Notes'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.pages.map((p) => p.title), contains('Porto'));
    expect(inSidebar('Porto'), findsNWidgets(2));
  });

  testWidgets(
    'Favorites reopen a Table and a written row after reloading the list',
    (tester) async {
      final tickets = TicketKit();
      await tickets.showTickets(tester);
      await tap(tester, inSidebar('Tables'));
      await tester.tap(inSidebar('Tickets'), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Add to Favorites'));
      await tickets.workspace.openRow(tickets.tickets, tickets.id('t2'));
      await tester.pumpAndSettle();
      await place(tester, 0, (para: 0, offset: 0));
      await typeIn(tester, 'Notes');
      expect(tickets.placeOf('t2').written, isTrue);
      await tap(tester, find.byKey(const Key('page menu')));
      await tap(tester, find.text('Add to Favorites'));
      await tickets.workspace.settled;
      await tickets.workspace.favorites.load();
      await tester.pumpAndSettle();
      await tap(tester, inSidebar('Tickets').first);
      expect(tickets.workspace.open.value?.table, tickets.tickets);
      await tap(tester, inSidebar('Quotes are lost'));
      expect(tickets.titleShown(tester), 'Quotes are lost');
    },
  );

  testWidgets('Favorites outlast other settings and a failed read', (
    tester,
  ) async {
    await show(tester);
    await typeTitle(tester, 'Trip');
    final area = kit.core.areas.single.id;
    final trip = OpenPage(area, pageId());
    kit.workspace.favorites
      ..put(.table('a'))
      ..put(trip);
    await kit.workspace.settled;
    for (var at = 0; at < 10000; at++) {
      kit.core.now((bridge) => bridge.remember(key: 'height/$at', value: '1'));
    }
    Future<Favorites> restarted() async {
      final favorites = Favorites(kit.workspace);
      addTearDown(favorites.dispose);
      await favorites.load();
      return favorites;
    }

    final ids = ['page/${trip.page}', 'table/a'];
    expect((await restarted()).value.map((place) => place.id), ids);
    kit.core.failures['favorites'] = 'locked';
    final unread = await restarted();
    expect(kit.workspace.problem.value, contains('locked'));
    unread.put(.table('b'));
    await kit.workspace.settled;
    kit.core.failures.clear();
    final read = await restarted();
    expect(read.value.map((place) => place.id), containsAll(ids));
  });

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
    final add = find.byTooltip('Add inside Page');
    await tabTo(tester, add);
    final faded = find
        .ancestor(
          of: add,
          matching: find.byWidgetPredicate((w) => w is Opacity),
        )
        .first;
    expect(tester.widget<Opacity>(faded).opacity, 1);
    expectOne(add.hitTestable());
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('the area’s + and ⇧⌘N add Pages, which nest and are stored '
      'with their first character', (tester) async {
    await show(tester);
    await typeTitle(tester, 'Trip');

    await hoverTap(
      tester,
      inside(find.byType(AreaHeading), find.byTooltip('Add to Area')),
    );
    await tap(tester, find.byKey(const Key('new page')));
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
    await kit.workspace.apply(mutation(.createPage, area: area, text: 'Notes'));
    await tester.pumpAndSettle();
    final row = find
        .ancestor(of: inSidebar('Trip'), matching: find.byType(InkButton))
        .first;
    await dragRow(tester, inSidebar('Notes'), row, edge: true);
    expect(kit.core.pagesOf(area).map((page) => page.title), [
      'Trip',
      'Notes',
      'Budget',
    ]);
  });

  testWidgets(
    'Move to distinguishes equal names and Move after keeps keyboard focus',
    (tester) async {
      final area = await twoPages(tester);
      for (final parent in kit.core.pagesOf(area)) {
        await kit.workspace.apply(
          mutation(.createPage, area: area, parent: parent.id, text: 'Notes'),
        );
      }
      await kit.workspace.apply(
        mutation(.createPage, area: area, text: 'Vendors'),
      );
      await tester.pumpAndSettle();
      await tabTo(
        tester,
        find
            .ancestor(of: inSidebar('Trip'), matching: find.byType(InkButton))
            .first,
      );
      await key(tester, .arrowDown);
      await chord(tester, .shiftLeft, .f10);
      await tap(tester, find.text('Move after…'));
      await tap(
        tester,
        inside(find.byKey(const Key('move after')), find.text('Vendors')),
      );
      await key(tester, .enter);
      expect(shownTitle(tester), 'Budget');
      await tester.tap(inSidebar('Vendors'), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Move to…'));
      for (final name in ['Trip', 'Budget']) {
        expectOne(find.bySemanticsLabel(RegExp('^Notes\n.*$name')));
      }
    },
  );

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
    await choose('Trip', 'Move to Trash');
    expectNone(inSidebar('Trip'));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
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
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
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

  testWidgets('a Page read older than a title edit keeps the newer title', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, title());
    kit.core.deferReads(.pages);
    unawaited(kit.workspace.readPages(kit.core.areas.single.id));
    await typeTitle(tester, 'A');
    await typeTitle(tester, 'AB');
    await letArrive(tester, kit.core.deferred!.first);
    expect(shownTitle(tester), 'AB');
  });

  testWidgets('a Page read answered before a rename commits keeps the typed '
      'title', (tester) async {
    await show(tester);
    await tap(tester, title());
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.renamePage};
    kit.core.deferReads(.pages);
    await tester.enterText(title(), 'Porto');
    await tester.pump();
    unawaited(kit.workspace.readPages(kit.core.areas.single.id));
    await tester.pump();
    await letArrive(tester, kit.core.deferred!.single);
    expect(shownTitle(tester), 'Porto');
    await letArrive(tester, kit.core.gate!);
  });

  testWidgets('a title stored elsewhere during a local rename shows once that '
      'settles', (tester) async {
    await show(tester);
    await tap(tester, title());
    for (final (own, other, late) in [
      ('Porto', 'Lisbon', false),
      ('Graz', 'Linz', true),
    ]) {
      kit.core.ackGate = Completer<void>();
      await typeInto(tester, title(), own);
      if (late) kit.core.deferReads(.pages);
      kit.change(mutation(.renamePage, page: pageId(), text: other));
      await tester.pumpAndSettle();
      await letArrive(tester, kit.core.ackGate!);
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(shownTitle(tester), other);
    }
  });
}
