import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart';
import 'package:liquid/src/agent/card_automations.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/appearance.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/theme/font_probe.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/installed_fonts.dart';
import 'package:liquid/src/theme/look.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  test('keeps the chosen appearance across restarts', () async {
    final dir = Directory.systemTemp.createTempSync('liquid-appearance');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = SettingsFile(File('${dir.path}/appearance.json'));
    final first = await AppearanceController.load(file);
    first.change(first.value.copyWith(theme: .light));
    await first.change(first.value.copyWith(textSize: .compact));
    await first.change(
      first.value.copyWith(
        showUsageConsumed: true,
        look: const Look(separateFonts: true),
      ),
    );
    final again = await AppearanceController.load(file);
    expect(
      (again.value.theme, again.value.textSize),
      (ThemeChoice.light, TextSize.compact),
      reason: 'quick changes are saved one after another',
    );
    expect(
      (again.value.showUsageConsumed, again.value.look.separateFonts),
      (true, true),
    );
  });

  Future<void> pumpApp(
    WidgetTester tester, {
    SessionState? state,
    AppearanceController? appearance,
    DiffSettingsController? diff,
    SessionCardSettingsController? cards,
    List<SavedSettings<Object?>> otherSettings = const [],
  }) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    await tester.pumpWidget(
      LiquidApp(
        launch: ValueNotifier(Launch(state ?? SessionState(FakeAgentHost()))),
        appearance: appearance ?? AppearanceController(),
        diffSettings: diff,
        cardSettings: cards,
        otherSettings: otherSettings,
      ),
    );
    await tester.pumpAndSettle();
  }

  test('automations and agents say their times in the chosen time format', () {
    addTearDown(() => clockIs24Hour = true);
    final at = DateTime(2026, 12, 8, 14, 5);
    String once() => scheduleLabel(
      BridgeSchedule(
        kind: .once,
        runAt: at.toUtc().toIso8601String(),
        weekdays: const [],
      ),
    );
    String daily() => scheduleLabel(
      BridgeSchedule(kind: .fixedTime, timeOfDay: '07:30', weekdays: const []),
    );
    String next() =>
        nextRun(at.millisecondsSinceEpoch, DateTime(2026, 12, 8, 9));
    expect(
      (next(), once(), daily()),
      ('14:05', 'Once, Dec 8, 2026, 14:05', 'Daily at 07:30'),
    );
    clockIs24Hour = false;
    expect(
      (next(), once(), daily()),
      ('2:05 PM', 'Once, Dec 8, 2026, 2:05 PM', 'Daily at 7:30 AM'),
    );
  });

  testWidgets('the rail\'s gear opens Settings, where theme and text size '
      'apply at once, and the thread details rows are set', (tester) async {
    final appearance = AppearanceController();
    final cards = SessionCardSettingsController();
    await pumpApp(tester, appearance: appearance, cards: cards);
    double sidebar() => tester.getRect(find.byType(Sidebar)).width;
    expect(sidebar(), WsMetrics.widthSide, reason: 'the default size');
    expect(
      tester.getSize(find.byKey(const Key('sidebar usage'))).height,
      WsMetrics.rowSide,
      reason: 'sidebar rows at the default size',
    );

    await tap(tester, find.byTooltip('Settings'));
    expect(find.text('Appearance'), findsWidgets);
    await tap(tester, find.text('Dark'));
    expect(
      Theme.of(tester.element(find.byType(Sidebar))).brightness,
      Brightness.dark,
    );
    await tap(tester, find.text('Large'));
    expect(
      sidebar(),
      closeTo(WsMetrics.widthSide * 16 / 14, 1),
      reason: 'text and rows grow together',
    );
    expect(appearance.value.textSize, TextSize.large);

    expectOne(find.text('Thread details'));
    expectOne(
      find.text(
        'Choose what the thread details card shows. You can also right-click the card.',
      ),
    );
    expectOne(find.bySemanticsLabel('Thread details: 11 of 14 on'));
    await tap(tester, find.text('11 of 14 on'));
    expectOne(find.text('Show in thread details'));
    await tap(
      tester,
      find.descendant(
        of: find.byType(Menu),
        matching: find.text('Usage limits'),
      ),
    );

    expect(cards.value.shows(.usage), isTrue);
    expectOne(find.text('12 of 14 on'));
  });

  test('contrast moves text and borders, and 100% leaves the tokens', () {
    const light = WsPalette.light;
    expect(const Look().contrasted(light, dark: false), same(light));
    final strong = const Look(contrast: 200).contrasted(light, dark: false);
    expect(strong.textMuted, const Color(0xFF000000));
    expect(strong.accent, light.accent);
    final soft = const Look(contrast: 50).contrasted(light, dark: false);
    expect(
      soft.text.computeLuminance(),
      greaterThan(light.text.computeLuminance()),
    );
    expect(soft.border.a, closeTo(0.5, 0.01));
    final dark = const Look(contrast: 200).contrasted(.dark, dark: true);
    expect(dark.text, const Color(0xFFFFFFFF));
  });

  testWidgets('Appearance sets contrast, chat width and fonts, and keeps a '
      'font that is missing or not fixed-width out', (tester) async {
    final (installed, monospace) = (FontProbe.installed, FontProbe.monospace);
    FontProbe.installed = (family) => family != 'Nope';
    FontProbe.monospace = (family) => family == 'Monaco';
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMessageHandler(
      InstalledFonts.channel.name,
      (_) async => null,
    );
    addTearDown(() {
      FontProbe.installed = installed;
      FontProbe.monospace = monospace;
      messenger.setMockMessageHandler(InstalledFonts.channel.name, null);
    });
    final appearance = AppearanceController();
    await pumpApp(tester, appearance: appearance);
    Look look() => appearance.value.look;
    BuildContext app() => tester.element(find.byType(Sidebar));
    await tap(tester, find.byTooltip('Settings'));

    await tester.ensureVisible(find.byKey(const Key('contrast')));
    await tester.drag(find.byKey(const Key('contrast')), const Offset(400, 0));
    await tester.pumpAndSettle();
    expect(look().contrast, contrastMax);
    expect(app().ws.text, const Color(0xFF000000));
    await tap(tester, find.byTooltip('Reset contrast to default'));
    expect(look().contrast, contrastDefault);

    await tap(tester, find.text('Wide'));
    expect(app().look.chatWidth, ChatWidth.wide);

    Future<void> enter(String field, String family) async {
      final text = find.descendant(
        of: find.byKey(Key(field)),
        matching: find.byType(TextField),
      );
      await tester.ensureVisible(text);
      await tester.enterText(text, family);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    await enter('Interface font family', 'Nope');
    expectOne(find.text('This font is not installed on this computer.'));
    expect(look().interfaceFont, isEmpty);
    await enter('Interface font family', 'Avenir');
    expect(Theme.of(app()).textTheme.bodyMedium!.fontFamily, 'Avenir');

    await enter('Monospace font family', 'Avenir');
    expectOne(find.text('Code and terminal need a fixed-width font.'));
    await enter('Monospace font family', 'Monaco');
    final size = find.bySemanticsLabel('Monospace font size: 13 px');
    await tester.ensureVisible(size);
    await tap(tester, size);
    await tap(tester, find.text('16 px'));
    final code = monoStyle(app());
    expect((code.fontFamily, code.fontSize), ('Monaco', 16));
    expect(look().terminalFonts.first, 'Monaco');

    final separate = find.byKey(const Key('separate fonts'));
    await tester.ensureVisible(separate);
    await tap(tester, separate);
    expectOne(find.text('Prompt font'));
    expect(look().terminalFonts, isNot(contains('Monaco')));
    expect(look().codeFonts.first, 'Monaco');
  });

  testWidgets('Increase Contrast already on at start is followed', (
    tester,
  ) async {
    const channel = MethodChannel('liquid/accessibility');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      channel,
      (call) async => call.method == 'increaseContrast',
    );
    addTearDown(() {
      messenger.setMockMethodCallHandler(channel, null);
      increaseContrast.value = false;
    });
    await watchAccessibility();
    expect(increaseContrast.value, isTrue);
  });

  testWidgets('says when other settings could not be saved', (tester) async {
    final inks = SavedSettings<int>(
      0,
      (_) async => throw const FileSystemException('disk full'),
      'the Whiteboard colors',
    );
    final state = SessionState(FakeAgentHost());
    await pumpApp(tester, state: state, otherSettings: [inks]);
    await inks.change(1);
    await tester.pumpAndSettle();
    expect(state.notices.value.map((notice) => notice.text), [
      'Could not save the Whiteboard colors: disk full',
    ]);
  });

  testWidgets('a font is chosen from the fonts installed on this Mac, and a '
      'proportional one is refused for code', (tester) async {
    final monospace = FontProbe.monospace;
    FontProbe.monospace = (family) => family == 'Monaco';
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      InstalledFonts.channel,
      (call) async => ['Monaco', '.Hidden', 'avenir', 'Zapfino', 'Avenir'],
    );
    addTearDown(() {
      FontProbe.monospace = monospace;
      messenger.setMockMethodCallHandler(InstalledFonts.channel, null);
    });
    final appearance = AppearanceController();
    await pumpApp(tester, appearance: appearance);
    Look look() => appearance.value.look;
    await tap(tester, find.byTooltip('Settings'));

    Future<void> open(String label) async {
      final button = find.bySemanticsLabel(label);
      await tester.ensureVisible(button);
      await tap(tester, button);
    }

    await open('Interface font family: System default');
    expectOne(find.text('default'));
    expect(find.text('.Hidden'), findsNothing);
    expect(
      tester.widget<Text>(find.text('Zapfino')).style!.fontFamily,
      'Zapfino',
    );
    await tester.enterText(find.byKey(const Key('font search')), 'zap');
    await tester.pump();
    expect(find.text('Monaco'), findsNothing);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(look().interfaceFont, 'Zapfino');
    expect(find.byKey(const Key('font search')), findsNothing);

    await open('Interface font family: Zapfino');
    await tester.enterText(find.byKey(const Key('font search')), 'nothing');
    await tester.pump();
    expectOne(find.text('No fonts found.'));
    await tester.enterText(find.byKey(const Key('font search')), 'default');
    await tester.pump();
    await tap(tester, find.text('System default').last);
    expect(look().interfaceFont, isEmpty);

    await open('Monospace font family: System monospace');
    await tap(tester, find.text('Zapfino'));
    expectOne(find.textContaining('“Zapfino” isn’t monospace.'));
    expect(look().picks, isEmpty);
    await open('Monospace font family: System monospace');
    await tap(tester, find.text('Monaco'));
    expect(look().codeFonts.first, 'Monaco');
    expect(find.textContaining('isn’t monospace'), findsNothing);
  });
}
