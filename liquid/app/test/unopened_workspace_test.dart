import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/app.dart';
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

  Future<Workspaces> load() => Workspaces.load(root, (dir) {
    Directory(dir).createSync();
    return openWorkspace(dir, show: true);
  }, file: SettingsFile(File('$root/workspaces.json')));

  Future<Workspaces> show(WidgetTester tester) async {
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
        launch: ValueNotifier(Launch(SessionState(null), problem: null)),
        workspaces: workspaces,
      ),
    );
    await tester.pumpAndSettle();
    return workspaces;
  }

  Future<void> tryAgain(WidgetTester tester, Workspaces workspaces) async {
    await tester.tap(find.text('Try again'));
    await answer(tester, 'The Workspace', () => workspaces.current != null);
    await tester.pumpAndSettle();
    expectNone(find.text(title));
    addTearDown(() => workspaces.current!.workspace.dispose());
  }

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

  testWidgets('a file a newer Liquid saved says to update, and stays as it is; '
      'the Chat goes on', (tester) async {
    core.saveByAnotherLiquid(folder, newer: true);
    final file = File('$folder/replica.db');
    final before = file.readAsBytesSync();
    await show(tester);

    expectOne(find.text(title));
    expectOne(
      find.text(
        'It was last saved by a newer Liquid. Update Liquid to open it.',
      ),
    );
    expectOne(find.text(kept));
    expectNone(find.text('Try again'));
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
    expectOne(find.text(kept));
    expectNone(find.text('Try again'));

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

  testWidgets('a file another Liquid holds opens once that one is closed', (
    tester,
  ) async {
    final other = core.open(folder, rightKey);
    final workspaces = await show(tester);
    expectOne(
      find.text(
        'It is open in another Liquid. Close it there, then try again.',
      ),
    );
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
        problem: problem,
        onTryAgain: () {},
        onChoose: () {},
        onStartNew: () => started++,
      ),
    );
    return () => started;
  }

  testWidgets('a missing key and any other reason are told too', (
    tester,
  ) async {
    await card(
      tester,
      const .new(why: .noKey, text: 'no key', untouched: true),
    );
    expectOne(
      find.textContaining('did not find its key in the $keyStoreName.'),
    );
    expectOne(find.textContaining('choose New Workspace in the sidebar'));
    await card(
      tester,
      const .new(why: .other, text: 'disk I/O error', untouched: false),
    );
    expectOne(find.text('disk I/O error'));
    expectNone(find.text(kept));
    expectOne(retry);
  });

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
    expectOne(find.text(path));
    expectOne(find.text('The file was not taken'));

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
