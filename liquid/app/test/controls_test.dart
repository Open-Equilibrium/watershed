import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/message_actions.dart';
import 'package:liquid/src/agent/ticking.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_reveal.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

void main() {
  final linux = TargetPlatformVariant.only(.linux);

  testWidgets(
    'every enabled button is a Tab stop with a ring that Enter or Space '
    'presses, and a disabled one says why',
    variant: linux,
    (tester) async {
      final pressed = <String>[];
      VoidCallback press(String name) =>
          () => pressed.add(name);
      await pumpApp(
        tester,
        Scaffold(
          body: Column(
            children: [
              GhostButton(label: 'Text', onPressed: press('Text')),
              TapButton(onTap: press('Tap'), child: const Text('Tap')),
              InkButton(onTap: press('Ink'), child: const Text('Ink')),
              const PrimaryButton(
                label: 'Save',
                onPressed: null,
                disabledReason: 'Offline',
              ),
            ],
          ),
        ),
      );
      for (final name in ['Text', 'Tap', 'Ink']) {
        expect(
          tester.getSemantics(find.text(name)),
          isSemantics(isButton: true, isEnabled: true),
        );
        await key(tester, .tab);
        expectOne(
          find.ancestor(
            of: find.text(name),
            matching: find.byWidgetPredicate((w) => w is FocusRing && w.shown),
          ),
        );
        await key(tester, .enter);
        await key(tester, .space);
      }
      expect(pressed, ['Text', 'Text', 'Tap', 'Tap', 'Ink', 'Ink']);
      expectOne(find.bySemanticsLabel(RegExp('Save.*Offline')));
    },
  );

  testWidgets(
    'a dialog tells its title once and Tab reaches its second action',
    variant: linux,
    (tester) async {
      final heard = heardAnnouncements();
      var picked = '';
      await pumpApp(
        tester,
        ActionDialog(
          title: 'Options',
          actions: [
            PrimaryButton(label: 'First', onPressed: () => picked = 'First'),
            SecondaryButton(
              label: 'Second',
              onPressed: () => picked = 'Second',
            ),
          ],
          children: const [],
        ),
      );
      expect(
        tester.getSemantics(find.text('Options')),
        isSemantics(isHeader: true, namesRoute: true),
      );
      await key(tester, .enter);
      expect(picked, 'First');
      await tabTo(tester, find.widgetWithText(SecondaryButton, 'Second'));
      await key(tester, .enter);
      expect(picked, 'Second');
      expect(heard, ['Options']);
    },
  );

  testWidgets(
    'finger hold opens the menu without stealing taps, drags or selection',
    variant: linux,
    (tester) async {
      final events = <String>[];
      await pumpApp(
        tester,
        Scaffold(
          body: ListView(
            children: [
              TapButton(
                onTap: () => events.add('tap'),
                onSecondaryTapUp: (_) => events.add('menu'),
                child: Column(
                  children: [
                    const Text('Row'),
                    GestureDetector(
                      onLongPress: () => events.add('select'),
                      child: const Text('Text'),
                    ),
                    GestureDetector(
                      onHorizontalDragStart: (_) => events.add('drag'),
                      child: const Text('Drag'),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 1500),
            ],
          ),
        ),
      );
      final row = find.text('Row');
      await tester.tap(row);
      await tester.longPress(find.text('Text'));
      await tester.drag(find.text('Drag'), const Offset(100, 0));
      await tester.longPress(row, kind: PointerDeviceKind.mouse);
      await tester.longPress(row);
      await tester.drag(row, const Offset(0, -120));
      await tester.pump();
      expect(
        tester.state<ScrollableState>(find.byType(Scrollable)).position.pixels,
        greaterThan(0),
      );
      expect(events, ['tap', 'select', 'drag', 'tap', 'menu']);
    },
  );

  testWidgets(
    'a finger tap reveals message actions until the pointer moves elsewhere',
    variant: linux,
    (tester) async {
      var pressed = false;
      await pumpApp(
        tester,
        Scaffold(
          body: HoverActions(
            end: false,
            message: const Text('Draft'),
            actions: [
              GhostButton(label: 'Revise', onPressed: () => pressed = true),
            ],
          ),
        ),
      );
      final action = find.text('Revise');
      await tester.tapAt(tester.getCenter(action));
      expect(pressed, isFalse);
      await tester.tapAt(const Offset(500, 300));
      await tester.pump();
      expectNone(action.hitTestable());
      await tester.tap(find.text('Draft'));
      await tester.pump();
      expectOne(action.hitTestable());
      await tester.tap(action);
      expect(pressed, isTrue);
      final mouse = await tester.createGesture(kind: .mouse);
      await mouse.addPointer(location: const Offset(500, 300));
      await mouse.moveTo(const Offset(510, 300));
      await tester.pump();
      expectNone(action.hitTestable());
      final draft = tester.getCenter(find.text('Draft'));
      await mouse.moveTo(draft);
      await tester.pump();
      expectOne(action.hitTestable());
      await tester.tapAt(const Offset(500, 300));
      await tester.pump();
      expectNone(action.hitTestable());
      await mouse.moveTo(draft + const Offset(1, 0));
      await tester.pump();
      expectOne(action.hitTestable());
      await mouse.removePointer();
    },
  );

  testWidgets('the actions of a message show once one has the focus', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: HoverActions(
          end: false,
          message: const Text('Draft'),
          actions: [GhostButton(label: 'Revise', onPressed: () {})],
        ),
      ),
    );
    expectOne(find.bySemanticsLabel('Revise'));
    expectNone(find.text('Revise').hitTestable());
    await key(tester, .tab);
    expectOne(find.text('Revise').hitTestable());
  });

  testWidgets('busy signs step together and rest outside the viewport', (
    tester,
  ) async {
    var minutes = 1;
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        scrollBehavior: const MaterialScrollBehavior().copyWith(
          scrollbars: false,
        ),
        home: Material(
          child: SingleChildScrollView(
            controller: scroll,
            child: Column(
              children: [
                const LoadingRow(),
                const LiquidIconButton(
                  icon: Icons.refresh,
                  tooltip: 'Refresh',
                  spinning: true,
                  onPressed: null,
                  disabledReason: 'Refreshing',
                ),
                Ticking(
                  every: const Duration(minutes: 1),
                  clock: () => DateTime(2026),
                  builder: (_) => Text('${minutes}m'),
                ),
                const SizedBox(height: 1200),
              ],
            ),
          ),
        ),
      ),
    );
    Future<int> frames() async {
      var count = 0;
      for (var i = 0; i < 60; i++) {
        final before = tester.binding.currentSystemFrameTimeStamp;
        await tester.pump(const Duration(milliseconds: 17));
        if (tester.binding.currentSystemFrameTimeStamp != before) count++;
      }
      return count;
    }

    await tester.pump(const Duration(seconds: 1));
    expect(await frames(), inInclusiveRange(11, 13));
    scroll.jumpTo(300);
    await tester.pump();
    expect(await frames(), 0);
    minutes = 9;
    scroll.jumpTo(0);
    await tester.pump();
    await tester.pump();
    expectOne(find.text('9m'));
    expect(await frames(), inInclusiveRange(11, 13));
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    await tester.pump();
    expect(await frames(), 0);
    expectOne(find.text('Loading…'));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a long Workspace name leaves both actions in view', (
    tester,
  ) async {
    final title = 'Delete the Workspace “${'Household ' * 80}”?';
    await pumpApp(
      tester,
      DangerDialog(
        title: title,
        action: 'Delete Workspace',
        cancelFirst: true,
        children: const [Text('This cannot be undone.')],
      ),
      size: const Size(400, 360),
    );
    await tester.pump(answerStands);
    expectOne(find.text(title));
    expectOne(find.text('Cancel').hitTestable());
    expectOne(find.text('Delete Workspace').hitTestable());
    final warning = find.text('This cannot be undone.');
    await tester.ensureVisible(warning);
    await tester.pumpAndSettle();
    expectOne(warning.hitTestable());
  });

  testWidgets(
    'holding the reveal key shows Enter on the main action of a dialog, and '
    'releasing hides it',
    (tester) async {
      await tester.pumpWidget(
        ShortcutReveal(
          child: MaterialApp(
            theme: liquidTheme(.light),
            home: Builder(
              builder: (context) => TextButton(
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (dialog) => ActionDialog(
                    title: 'Merge?',
                    actions: [PrimaryButton(label: 'Merge', onPressed: () {})],
                    children: const [],
                  ),
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tap(tester, find.text('Open'));
      expect(
        find.ancestor(of: find.text('Merge?'), matching: find.byType(Glass)),
        findsOneWidget,
      );
      final (lead, enter) = controlLeads
          ? (LogicalKeyboardKey.controlLeft, 'Enter')
          : (LogicalKeyboardKey.metaLeft, '⏎');
      await tester.sendKeyDownEvent(lead);
      await tester.pump(revealDelay);
      expectOne(find.text(enter));
      await tester.sendKeyUpEvent(lead);
      await tester.pumpAndSettle();
      expectNone(find.text(enter));
    },
    variant: const TargetPlatformVariant({.macOS, .linux}),
  );

  testWidgets('a quick second click answers nothing, a slow one does, and keys '
      'and screen readers are not delayed', (tester) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    var answers = 0;
    await pumpApp(
      tester,
      Scaffold(
        body: FocusableButtons(
          child: PrimaryButton(
            label: 'Add',
            focusNode: focus,
            onPressed: () => answers++,
          ),
        ),
      ),
    );
    final add = find.text('Add');
    await press(tester, add);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.tap(add);
    expect(answers, 1);
    focus.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    expect(answers, 2);
    tester.semantics.tap(find.semantics.byLabel('Add'));
    expect(answers, 3);
    await tester.pump(answerStands);
    await tester.tap(add);
    expect(answers, 4);

    final at = tester.getRect(add);
    for (final (place, close, again) in [
      (
        Rect.fromPoints(at.topLeft - const Offset(200, 200), at.center),
        at.topLeft,
        at.center,
      ),
      (at, at.center, at.center),
    ]) {
      late final OverlayEntry cover;
      cover = OverlayEntry(
        builder: (_) => Positioned.fromRect(
          rect: place,
          child: GestureDetector(
            onTap: () => cover.remove(),
            child: const ColoredBox(color: Color(0xFF000000)),
          ),
        ),
      );
      tester.state<OverlayState>(find.byType(Overlay).first).insert(cover);
      await tester.pump(answerStands);
      await tester.tapAt(close);
      await tester.pump(const Duration(milliseconds: 200));
      await tester.tapAt(again);
      expect(answers, 4, reason: 'the click closed what covered the button');
      await tester.pump();
      expect(cover.mounted, isFalse);
    }
    await tester.pump(answerStands);
    await tester.tap(add);
    expect(answers, 5);
    semantics.dispose();
  });
}
