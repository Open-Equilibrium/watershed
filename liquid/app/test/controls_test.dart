import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/shortcut_reveal.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

Future<void> openDialog(
  WidgetTester tester,
  Widget Function(BuildContext dialog) build,
) async {
  await pumpApp(
    tester,
    Builder(
      builder: (context) => TextButton(
        onPressed: () => showDialog<void>(context: context, builder: build),
        child: const Text('Open'),
      ),
    ),
  );
  await tap(tester, find.text('Open'));
}

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('⏎ runs the main action of a dialog and esc cancels it', (
    tester,
  ) async {
    final chosen = <String>[];
    Widget dialog(BuildContext context) => ActionDialog(
      title: 'Delete View?',
      actions: [
        PrimaryButton(
          label: 'Delete View',
          onPressed: () {
            chosen.add('delete');
            Navigator.of(context).pop();
          },
        ),
        SecondaryButton(
          label: 'Keep',
          onPressed: () {
            chosen.add('keep');
            Navigator.of(context).pop();
          },
        ),
      ],
      children: const [],
    );
    await openDialog(tester, dialog);
    await press(tester, LogicalKeyboardKey.enter);
    expect(chosen, ['delete']);
    expectNone(find.byType(Dialog));

    await tap(tester, find.text('Open'));
    await press(tester, LogicalKeyboardKey.escape);
    expect(chosen, ['delete']);
    expectNone(find.byType(Dialog));
  });

  testWidgets('⏎ in a multi-line field of a dialog runs no action', (
    tester,
  ) async {
    final chosen = <String>[];
    await openDialog(
      tester,
      (dialog) => ActionDialog(
        title: 'Instructions',
        actions: [
          PrimaryButton(
            label: 'Save',
            onPressed: () {
              chosen.add('save');
              Navigator.of(dialog).pop();
            },
          ),
        ],
        children: const [TextField(key: Key('lines'), maxLines: 4)],
      ),
    );
    await tester.tap(find.byKey(const Key('lines')));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.enter);
    expect(chosen, isEmpty);
    expectOne(find.byType(Dialog));
  });

  testWidgets(
    'holding ⌘ shows ⏎ on the main action of a dialog, and releasing hides it',
    (tester) async {
      await tester.pumpWidget(
        ShortcutReveal(
          liquid: false,
          child: MaterialApp(
            theme: liquidTheme(Brightness.light),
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
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump(revealDelay);
      expectOne(find.text('⏎'));
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expectNone(find.text('⏎'));
    },
  );

  testWidgets('⏎ does nothing while the main action is disabled', (
    tester,
  ) async {
    await openDialog(
      tester,
      (dialog) => ActionDialog(
        title: 'Merge?',
        actions: [
          PrimaryButton(
            label: 'Merge',
            onPressed: null,
            disabledReason: 'Mark the change ready first',
          ),
        ],
        children: const [],
      ),
    );
    await press(tester, LogicalKeyboardKey.enter);
    expectOne(find.byType(Dialog));
  });

  testWidgets('a disabled action says why in a tooltip', (tester) async {
    await pumpApp(
      tester,
      Center(
        child: PrimaryButton(
          label: 'Move',
          onPressed: null,
          disabledReason: 'Choose a host first',
        ),
      ),
    );
    expectOne(find.byTooltip('Choose a host first'));
  });

  testWidgets('a disabled icon button says why in its tooltip', (tester) async {
    await pumpApp(
      tester,
      Center(
        child: LiquidIconButton(
          icon: LucideIcons.undo2,
          tooltip: 'Undo',
          onPressed: null,
          disabledReason: 'Nothing to undo',
        ),
      ),
    );
    expectOne(find.byTooltip('Nothing to undo'));
    expectNone(find.byTooltip('Undo'));
  });

  testWidgets('an icon button exposes its on state to screen readers', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpApp(
      tester,
      Center(
        child: LiquidIconButton(
          icon: LucideIcons.slidersHorizontal,
          tooltip: 'Toggle details',
          on: true,
          onPressed: () {},
        ),
      ),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel('Toggle details')),
      isSemantics(
        label: 'Toggle details',
        isButton: true,
        isSelected: true,
        hasTapAction: true,
      ),
    );
    semantics.dispose();
  });
}
