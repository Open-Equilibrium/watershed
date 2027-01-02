import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/appearance.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/unopened_workspace.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_library.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

const title = 'This Workspace did not open';
const kept = 'Liquid deleted nothing from this Workspace.';

class _Told() extends Fake implements Stdout {
  final lines = <String>[];

  @override
  void writeln([Object? line = '']) => lines.add('$line');
}

void main() {
  final core = CoreLibrary.instance;
  final retry = find.widgetWithText(PrimaryButton, 'Try again');
  final rightKey = core.keychain;
  late String root;
  late String folder;
  late _Told told;

  setUp(() {
    root = Directory.systemTemp.createTempSync('liquid-unopened-').path;
    folder = '$root/Workspace';
    Directory(folder).createSync();
    told = _Told();
    core.open(folder, rightKey).dispose();
    addTearDown(() {
      core.keychain = rightKey;
      Directory(root).deleteSync(recursive: true);
    });
  });

  Future<Workspaces> load() => Workspaces.load(root, (dir, create) {
    if (create) Directory(dir).createSync();
    return openWorkspace(dir, show: true, create: create);
  }, file: SettingsFile(File('$root/workspaces.json')));

  Future<Workspaces> show(
    WidgetTester tester, {
    AppearanceController? appearance,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    late final Workspaces workspaces;
    await IOOverrides.runZoned(
      () => tester.runAsync(() async {
        workspaces = await load();
        await workspaces.saved;
      }),
      stderr: () => told,
    );
    await tester.pumpWidget(
      LiquidApp(
        appearance: appearance,
        launch: ValueNotifier(Launch(SessionState(null), problem: null)),
        workspaces: workspaces,
      ),
    );
    await tester.pumpAndSettle();
    return workspaces;
  }

  Future<void> tryAgain(WidgetTester tester, Workspaces workspaces) async {
    await tabTo(tester, find.widgetWithText(InkWell, 'Try again'));
    await tester.sendKeyEvent(.enter);
    await answer(tester, 'The Workspace', () => workspaces.current != null);
    await tester.pumpAndSettle();
    expectNone(find.text(title));
    addTearDown(() => workspaces.current!.workspace.dispose());
  }

  testWidgets('a listed Workspace waits for its missing folder', (
    tester,
  ) async {
    File('$root/workspaces.json').writeAsStringSync(
      jsonEncode({
        'list': [
          {'dir': 'Workspace', 'name': 'Trip', 'icon': ''},
        ],
      }),
    );
    final away = Directory(folder).renameSync('$root/away');
    final spaces = await show(tester);
    expect(find.text(title), findsOneWidget);
    expect(spaces.unopened?.why, BridgeUnopenedWhy.missing);
    expect(Directory(folder).existsSync(), isFalse);
    final mount = Directory(folder)..createSync();
    await tester.runAsync(spaces.tryAgain);
    expect(spaces.unopened?.why, BridgeUnopenedWhy.missing);
    expect(mount.listSync(), isEmpty);
    mount.deleteSync();
    away.renameSync(folder);
    await tryAgain(tester, spaces);
  });

  for (final (locales, begins) in const [
    ([Locale('de', 'AT'), Locale('en', 'US')], 0),
    ([Locale('xx'), Locale('en', 'US')], 6),
  ]) {
    testWidgets('a Workspace opens with the week of the first language of '
        '$locales Liquid speaks', (tester) async {
      tester.platformDispatcher.localesTestValue = locales;
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      final state = await tester.runAsync(() async {
        final state = (await openWorkspace(folder, show: false)).state!;
        await state.dispose();
        state.workspace.dispose();
        return state;
      });
      expect((state!.weekBegins, core.weeksBegun.last), (begins, begins));
    });
  }

  testWidgets('a fast failed open keeps the chosen dark background', (
    tester,
  ) async {
    core.saveByAnotherLiquid(folder, newer: true);
    tester.platformDispatcher.platformBrightnessTestValue = Brightness.light;
    addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
    final appearance = AppearanceController(const Appearance(theme: .dark));
    await tester.pumpWidget(OpeningLiquid(appearance.value));
    await tester.pump(const Duration(milliseconds: 100));
    expectNone(find.text('Loading…'));
    final first = Theme.of(tester.element(find.byType(LoadingRow)))
        .scaffoldBackgroundColor;
    await show(tester, appearance: appearance);
    await tester.pump(const Duration(milliseconds: 600));
    expectNone(find.text('Loading…'));
    expectTexts([
      title,
      'It was last saved by a newer Liquid. Update Liquid to open it.',
    ]);
    final last = Theme.of(tester.element(find.byType(UnopenedWorkspace)))
        .scaffoldBackgroundColor;
    expect(first, last);
  });

  testWidgets('a file a newer Liquid saved says to update, and stays as it is; '
      'the Chat goes on', (tester) async {
    core.saveByAnotherLiquid(folder, newer: true);
    final file = File('$folder/replica.db');
    final before = file.readAsBytesSync();
    await show(tester);

    expectTexts([
      title,
      'It was last saved by a newer Liquid. Update Liquid to open it.',
      kept,
    ]);
    expectNone(find.text('Try again'));
    expectNone(find.text('Delete this Workspace'));
    expect(file.readAsBytesSync(), before);
    expect(told.lines.single, contains('newer than this Liquid'));

    await tap(tester, find.text(RailItem.messages.label));
    expectNone(find.text(title));
    await tap(tester, find.byKey(const Key('current workspace')));
    expectOne(find.text(title));
    await chord(tester, .meta, .keyT);
    expectNone(find.text(title));
  });

  testWidgets('a Workspace of an older Liquid stays as it is, and a new one '
      'opens in its place now and at the next start', (tester) async {
    core.saveByAnotherLiquid(folder, newer: false);
    final file = File('$folder/replica.db');
    final before = file.readAsBytesSync();
    final workspaces = await show(tester);

    expectOne(find.text(title));
    expectOne(
      find.textContaining(
        'This Workspace comes from an older version of Liquid',
      ),
    );
    expectOne(find.textContaining(folder));
    expectTexts([kept], none: ['Try again']);

    await tester.tap(
      find.widgetWithText(PrimaryButton, 'Start a new, empty Workspace'),
    );
    await answer(tester, 'The Workspace', () => workspaces.current != null);
    await tester.pumpAndSettle();
    expectNone(find.text(title));
    expect(file.readAsBytesSync(), before);
    final list = File('$root/workspaces.json');
    await answer(
      tester,
      'The list of Workspaces',
      () => list.readAsStringSync().contains('Workspace-'),
    );
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(() async {
      await workspaces.current!.dispose();
      workspaces.current!.workspace.dispose();
      final again = await load();
      await again.saved;
      expect((again.entries.length, again.at), (2, 1));
      await again.current!.dispose();
      again.current!.workspace.dispose();
    });
  });

  testWidgets('an older Workspace is deleted after a question that names it, '
      'and again if that was cut off', (tester) async {
    core.saveByAnotherLiquid(folder, newer: false);
    final next = '$root/Workspace-${'0a' * 16}';
    Directory(next).createSync();
    core.open(next, rightKey).dispose();
    final list = File('$root/workspaces.json')
      ..writeAsStringSync(
        jsonEncode({
          'open': 'Workspace',
          'list': [
            {'dir': 'Workspace', 'name': 'Household', 'icon': ''},
            {'dir': next.split('/').last, 'name': 'Trips', 'icon': ''},
          ],
        }),
      );
    final workspaces = await show(tester);
    final delete = find.widgetWithText(
      SecondaryButton,
      'Delete this Workspace',
    );
    Future<void> confirm(String verb) async {
      await tap(tester, delete);
      expectOne(find.text('Delete the Workspace “Household”?'));
      expectOne(
        find.textContaining(
          'and so is its key in the $keyStoreName, unless another Workspace '
          'may still need the key.',
        ),
      );
      expectOne(find.textContaining('This cannot be undone.'));
      if (verb != 'Cancel') await tabTo(tester, find.byType(DangerButton));
      await key(tester, .enter);
      await tester.pumpAndSettle();
      expectNone(find.text('Delete the Workspace “Household”?'));
    }

    await confirm('Cancel');
    expect(workspaces.problem, isNull);
    expect(File('$folder/replica.db').existsSync(), isTrue);

    await confirm('Delete Workspace');
    await answer(tester, 'The refusal', () => workspaces.problem != null);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Could not delete this Workspace: '));
    expect(File('$folder/replica.db').existsSync(), isTrue);

    File('$folder/replica.keyname').writeAsStringSync('0a' * 16);
    core.deleteOlder(folder);
    core.saveByAnotherLiquid(next, newer: false);
    var tried = false;
    unawaited(workspaces.tryAgain().whenComplete(() => tried = true));
    await answer(tester, 'The next try', () => tried);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('began to delete it and did not finish'));
    expectNone(find.text(kept));

    await confirm('Delete Workspace');
    await answer(tester, 'The end', () => !Directory(folder).existsSync());
    await tester.pumpAndSettle();
    expect(workspaces.entries.single.name, 'Trips');
    expect(list.readAsStringSync(), isNot(contains('Household')));
    expectOne(
      find.textContaining(
        'This Workspace comes from an older version of Liquid',
      ),
    );
    expectOne(find.textContaining(next));
    expectOne(find.textContaining('stays as it is until you delete it'));

    File('$next/replica.keyname').writeAsStringSync('0b' * 16);
    final own = File('$next/notes.txt')..writeAsStringSync('mine');
    await tap(tester, delete);
    await tap(tester, find.text('Delete Workspace'));
    await answer(
      tester,
      'The end',
      () =>
          !File('$next/replica.deleting').existsSync() &&
          workspaces.current != null,
    );
    await tester.pumpAndSettle();
    expectNone(find.text(title));
    expect(own.readAsStringSync(), 'mine');
    final left = workspaces.entries.single.dir;
    expect(left, isNot(next.split('/').last));
    final opened = workspaces.current;
    var refused = false;
    unawaited(workspaces.deleteOlder(left).whenComplete(() => refused = true));
    await answer(tester, 'The refusal', () => refused);
    expect(workspaces.current, same(opened));
    expect(workspaces.problem, isNull);
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(() async {
      await workspaces.current!.dispose();
      workspaces.current!.workspace.dispose();
    });
  });

  testWidgets('a file another Liquid holds opens once that one is closed', (
    tester,
  ) async {
    final other = core.open(folder, rightKey);
    final workspaces = await show(tester);
    expectOne(mentioning(['open in another Liquid', 'Close']));
    expectNone(find.text(kept));

    await tester.tap(retry);
    await tester.pumpAndSettle();
    expectOne(find.text(title));

    other.dispose();
    await tryAgain(tester, workspaces);
  });

  testWidgets('a wrong key says so, and the right one opens the file', (
    tester,
  ) async {
    core.keychain = Uint8List(32)..fillRange(0, 32, 9);
    final workspaces = await show(tester);
    expectOne(find.textContaining('its key in the $keyStoreName is wrong'));
    expectOne(find.text(kept));

    core.keychain = rightKey;
    await tryAgain(tester, workspaces);
  });

  Future<int Function()> card(
    WidgetTester tester,
    BridgeUnopened unopened, [
    String? problem,
  ]) async {
    var started = 0;
    await pumpApp(
      tester,
      UnopenedWorkspace(
        unopened: unopened,
        name: 'Household',
        problem: problem,
        onTryAgain: () {},
        onChoose: () {},
        onStartNew: () => started++,
        onDelete: () => fail('nobody asked to delete it'),
      ),
    );
    return () => started;
  }

  testWidgets('a wrong key or a damaged file shows its place and how to put a '
      'good copy in it', (tester) async {
    const path = '/Liquid/Workspace/replica.db';
    final started = await card(
      tester,
      const .new(why: .wrongKey, text: path, untouched: true),
    );
    expectOne(find.text(path));
    expectOne(find.textContaining('move this file and those beside it'));
    expectOne(find.textContaining('If you have a good copy'));
    expectOne(find.text(kept));
    expectOne(find.widgetWithText(SecondaryButton, 'Try again'));
    await tap(tester, find.text('Start a new, empty Workspace'));
    expect(started(), 1);
    await card(
      tester,
      const .new(why: .wrongKey, text: path, untouched: false),
    );
    expectNone(find.text(kept));
    expectNone(find.text('Delete this Workspace'));
    expectOne(find.text(path));
  });

  testWidgets('a missing file shows its place and why a chosen one was not '
      'taken; starting a new Workspace asks first', (tester) async {
    const path = '/Liquid/Workspace/replica.db';
    final started = await card(
      tester,
      const .new(why: .missing, text: path, untouched: false),
      'The file was not taken',
    );
    expectTexts([path, 'The file was not taken']);

    const start = 'Start a new, empty Workspace';
    await tap(tester, find.widgetWithText(SecondaryButton, start));
    expectOne(find.text('Start a new, empty Workspace?'));
    await tap(tester, find.text('Cancel'));
    expect(started(), 0);

    await tap(tester, find.widgetWithText(SecondaryButton, start));
    await tap(tester, find.widgetWithText(DangerButton, start));
    expect(started(), 1);
  });
}
