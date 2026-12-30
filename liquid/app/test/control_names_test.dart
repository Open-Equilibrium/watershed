import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/theme/theme.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart' show key, tap;

List<String> _untold() => [
  for (final node in find.semantics.byPredicate((_) => true).evaluate())
    if (_missing(node.getSemanticsData()) case final missing?)
      '$missing: ${node.getSemanticsData().label} ${node.rect.size}',
];

String? _missing(SemanticsData told) {
  final flags = told.flagsCollection;
  final field = flags.isTextField;
  final tapped = told.hasAction(.tap);
  final shownText = field && flags.isReadOnly && told.value.isNotEmpty;
  if (flags.isHidden || shownText || told.label == 'Dismiss') return null;
  if (flags.isExpanded != .none && !tapped) return 'open or closed, no action';
  if (flags.isButton && !tapped && flags.isEnabled != .isFalse) {
    return 'button, no action';
  }
  if (!field && !tapped && flags.isSelected == .none) return null;
  final named = [
    told.label,
    told.tooltip,
    told.hint,
    if (!field) told.value,
  ].any((name) => name.trim().isNotEmpty);
  final role =
      field ||
      flags.isButton ||
      flags.isLink ||
      flags.isSlider ||
      flags.isChecked != .none ||
      flags.isToggled != .none;
  return named && (role || !tapped && !field)
      ? null
      : '${named ? '' : 'no name '}${role ? '' : 'no role'}';
}

void main() {
  testWidgets('a screen reader hears role and name of every control of a Page '
      'with a Table, Messages, Settings and an open thread', (tester) async {
    readPlainMarkdown();
    final speech = tester.ensureSemantics();
    final kit = CoreKit();
    final session = SessionState(FakeAgentHost());
    await session.loadStart();
    await kit.show(tester, [
      const TextPart('Hello'),
      TablePart(expenses),
    ], session: session);
    final untold = <String, List<String>>{'Page': _untold()};
    Future<void> see(String name, Finder opens) async {
      await tap(tester, opens);
      untold[name] = _untold();
    }

    SemanticsNode told(String label) =>
        tester.getSemantics(find.bySemanticsLabel(label).first);
    expect(told('Library'), isSemantics(isButton: true, isSelected: true));
    expect(told('Messages'), isSemantics(isButton: true, isSelected: false));
    expect(told('Filter'), isSemantics(isButton: true, isExpanded: false));
    await see('Filter', find.text('Filter'));
    expect(told('Filter'), isSemantics(isButton: true, isExpanded: true));
    await key(tester, .escape);
    const day = 'Date\nNov 1, 2026';
    expect(told(day), isSemantics(isButton: true, isSelected: false));
    await see('cell', find.text('Nov 1, 2026'));
    expect(told(day), isSemantics(isButton: true, isSelected: true));
    await see('date', find.text('Nov 1, 2026'));
    await key(tester, .escape);
    await see('History', find.text('History').first);
    await key(tester, .escape);
    await see('Messages', find.bySemanticsLabel('Messages'));
    await see('Settings', find.byTooltip('Settings'));
    for (final section in SettingsSection.values) {
      final row = find.byKey(Key('settings ${section.name}'));
      if (row.evaluate().isNotEmpty) await see(section.name, row);
      if (section == .general) {
        expect(told('More actions'), isSemantics(isButton: true));
        expect(told('Workspace name'), isSemantics(isTextField: true));
      }
      if (section == .threads) {
        expect(told('Snooze option 1'), isSemantics(isTextField: true));
      }
      if (section == .worktrees) {
        expect(
          told('Semantic prefix'),
          isSemantics(isInMutuallyExclusiveGroup: true),
        );
      }
    }

    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Fix login'),
        chatItem(
          item(13, .taskList, steps: [step('Explore', .running)]),
          1,
          '',
        ),
        reply(1, 'Done.'),
        userMessage(2, 'Again'),
        command(22, 2, 'pwd'),
        command(23, 2, 'ls'),
      ],
      turns: [
        turnOf(1, prompt: 'Fix login', endedMs: 5000),
        runningTurn(2, prompt: 'Again'),
      ],
      prepare: (host) => host.session.files['lib/main.dart'] = '',
    );
    untold['thread'] = _untold();
    expect(
      tester.getSemantics(find.byKey(const Key('status'))).label,
      isNot(contains(' out')),
    );
    expect(told('Move section'), isSemantics(isButton: true));
    expect(told('Running command'), isSemantics(isExpanded: false));
    await see('steps', find.byKey(const Key('tool group')));
    await chat.press(.keyM, shift: true);
    expect(find.byKey(const Key('model picker')), findsOneWidget);
    untold['models'] = _untold();
    await key(tester, .escape);
    await chat.openPanel('Files');
    await see('folder', find.text('lib'));
    await chat.togglePanel();
    await chat.emit(
      .requestOpened,
      request: questionsOf('q', [
        questionOf('which', 'Which one?', options: ['A', 'B']),
      ]),
    );
    untold['question'] = _untold();
    expect(
      told('A'),
      isSemantics(isChecked: false, isInMutuallyExclusiveGroup: true),
    );
    await see('branches', find.byKey(const Key('branch-row')));
    expect(told('main\ncurrent'), isSemantics(isSelected: true));
    await key(tester, .escape);
    expect(untold.length, greaterThan(20));
    expect({
      for (final MapEntry(:key, :value) in untold.entries)
        if (value.isNotEmpty) key: value,
    }, isEmpty);
    speech.dispose();
  });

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
