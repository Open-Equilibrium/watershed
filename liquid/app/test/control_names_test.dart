import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/theme.dart';

void main() {
  testWidgets('a screen reader hears menu rows as buttons with their state', (
    tester,
  ) async {
    final speech = tester.ensureSemantics();
    var pressed = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: Menu(
            entries: [
              const MenuHeading('Heading'),
              MenuRow(label: 'Plain', onTap: () => pressed++),
              MenuRow(label: 'Held', checked: true, onTap: () {}),
              const MenuRow(label: 'Off', disabledReason: 'Not now'),
              const MenuRow.submenu(
                label: 'More',
                submenu: [MenuRow(label: 'Inner')],
              ),
              MenuRow.custom(child: const Text('Own'), onTap: () {}),
              const MenuRow(label: 'Told'),
            ],
          ),
        ),
      ),
    );
    SemanticsNode row(String label) =>
        tester.getSemantics(find.bySemanticsLabel(label));
    expect(row('Plain'), isSemantics(isButton: true, hasTapAction: true));
    expect(row('Held'), isSemantics(isButton: true, isSelected: true));
    expect(
      row('Off'),
      isSemantics(isButton: true, hasEnabledState: true, tooltip: 'Not now'),
    );
    expect(row('More'), isSemantics(isButton: true, hasExpandedState: true));
    expect(row('Own'), isSemantics(isButton: true, hasTapAction: true));
    for (final told in ['Heading', 'Told']) {
      expect(row(told), isSemantics(isButton: false));
    }
    tester.semantics.tap(find.semantics.byLabel('Plain'));
    expect(pressed, 1);
    speech.dispose();
  });

  testWidgets('the area that closes a dialog or menu has an English name', (
    tester,
  ) async {
    final speech = tester.ensureSemantics();
    late BuildContext page;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        locale: const Locale('de'),
        supportedLocales: const [Locale('de')],
        localizationsDelegates: const [
          EnglishNames(),
          ...GlobalMaterialLocalizations.delegates,
        ],
        home: Builder(
          builder: (context) {
            page = context;
            return const SizedBox();
          },
        ),
      ),
    );
    final close = find.semantics.byLabel('Close');
    for (final open in <void Function()>[
      () => showDialog<void>(context: page, builder: (_) => const Text('in')),
      () => showContextMenu<int>(
        page,
        .zero,
        (choose) => [MenuRow(label: 'in', onTap: () => choose(1))],
      ),
    ]) {
      open();
      await tester.pumpAndSettle();
      expect(find.text('in'), findsOneWidget);
      tester.semantics.tap(close);
      await tester.pumpAndSettle();
      expect(find.text('in'), findsNothing);
    }
    var closed = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: LargeDialog(onClose: () => closed++, child: const Text('in')),
      ),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel('Close')),
      isSemantics(isButton: true),
    );
    tester.semantics.tap(close);
    expect(closed, 1);
    speech.dispose();
  }, variant: TargetPlatformVariant.only(.macOS));
}
