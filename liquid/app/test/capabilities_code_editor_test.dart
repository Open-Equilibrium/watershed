import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/capabilities/code_editor.dart';
import 'package:liquid/src/capabilities/value_chips.dart';
import 'package:liquid/src/pasted_keys/key_pastes.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/workspace/formula_text.dart' show chipMark;
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';
import 'steps_kit.dart';

class FakeDocuments(var String text) implements CodeDocuments {
  final writes = <String>[];
  final bases = <String?>[];
  String? failure;

  @override
  Future<String> codeText(String code) async => text;

  @override
  Future<void> setCodeText(String code, String text, {String? basedOn}) async {
    bases.add(basedOn);
    if (failure case final failure?) throw StateError(failure);
    writes.add(text);
    this.text = text;
  }
}

const script =
    'import sys\n'
    '\n'
    'RESERVE = 9600\n'
    '\n'
    'for row in rows(sys.argv[1]):\n'
    '    if row.planned > row.budget + RESERVE\n'
    '        print(row.name)';

const github =
    '{\n'
    '  "command": "github-mcp-server",\n'
    '  "env": {\n'
    '    "GITHUB_TOKEN": null,\n'
    '    "GITHUB_TOOLSETS": null,\n'
    '    "GITHUB_HOST": null\n'
    '  }\n'
    '}';

void main() {
  final code = find.byKey(const Key('capability code'));
  TextEditingController controller(WidgetTester tester) => codeIn(tester, code);

  late FakeDocuments documents;
  late List<String> checked;
  late List<String> notices;
  late BridgeCheck answer;

  CodeChecks checks0() => CodeChecks(
    hosts: () => [
      CheckHost('This Mac', (file, text, mcp) async {
        checked.add(text);
        return answer;
      }),
    ],
  );

  Future<CodeChecks> show(
    WidgetTester tester, {
    required String text,
    WorkspaceState? workspace,
    String fileName = 'budget_check.py',
    bool mcpServer = false,
    List<HostValueKeys> hosts = const [],
    BridgeCheck? result,
    ValueNotifier<int>? revision,
  }) async {
    documents = FakeDocuments(text);
    checked = [];
    notices = [];
    answer = result ?? const BridgeCheck(checked: true, diagnostics: []);
    final checks = checks0();
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            CheckSlot(checks: checks, item: 'f1'),
            Expanded(
              child: ValueListenableBuilder(
                valueListenable: revision ?? ValueNotifier(0),
                builder: (context, revision, _) => CodeEditor(
                  documents: documents,
                  workspace: workspace,
                  checks: checks,
                  code: 'f1',
                  fileName: fileName,
                  mcpServer: mcpServer,
                  values: ValueNotifier(hosts),
                  statusNotice: notices.add,
                  revision: revision,
                ),
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    return checks;
  }

  Future<void> type(WidgetTester tester, TextEditingValue value) async {
    tester.testTextInput.updateEditingValue(value);
    await tester.pump();
  }

  TextEditingValue at(String text, int offset) => TextEditingValue(
    text: text,
    selection: .collapsed(offset: offset),
  );

  final error = BridgeCheck(
    checked: true,
    diagnostics: [
      BridgeDiagnostic(line: 6, column: 42, message: "expected ':'"),
    ],
  );

  testWidgets('key lines pasted into an instruction are left out and said so', (
    tester,
  ) async {
    await show(tester, text: '', fileName: 'AGENTS.md');
    await pasteInto(tester, code, 'A=${fakeKey()}\nGo on');
    expect(controller(tester).text, 'Go on');
    expect(notices, [keyLeftOut]);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('edited code is held back until it is checked', (tester) async {
    final checks = await show(tester, text: script);
    await tester.tap(code);
    await type(tester, at('$script:', script.length + 1));
    expect(checks.isHeldBack('f1'), isTrue);
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('code that could not be saved stays typed and still names the '
      'text it was based on', (tester) async {
    final revision = ValueNotifier(0);
    addTearDown(revision.dispose);
    final workspace = WorkspaceState(CoreWorkspace().bridge);
    VoidCallback? leave;
    workspace.notify = (_, text, {undo, open, openLabel, until}) {
      if (openLabel == leaveUnsavedLabel) leave = open;
    };
    await show(tester, text: 'a = 1', revision: revision, workspace: workspace);
    await tester.tap(code);
    documents.failure = 'refused';
    await type(tester, at('a = 12', 6));
    expect(notices, hasLength(1));
    expect(await workspace.mayClose(() {}), isFalse);
    expect(leave, isNotNull);

    documents
      ..failure = null
      ..text = 'b = 1';
    revision.value++;
    await tester.pumpAndSettle();
    expect(controller(tester).text, 'a = 12');

    await type(tester, at('a = 123', 7));
    await type(tester, at('a = 1234', 8));
    await tester.pump(const Duration(seconds: 1));
    expect(documents.bases, ['a = 1', 'a = 1', 'a = 123']);
    expect(await workspace.mayClose(() {}), isTrue);

    documents.failure = 'refused';
    await type(tester, at('last', 4));
    await tester.pumpWidget(const SizedBox());
    await show(tester, text: documents.text, workspace: workspace);
    expect(controller(tester).text, 'last');
    var left = false;
    expect(await workspace.mayClose(() => left = true), isFalse);
    leave!();
    expect(left, isTrue);
    expect(await workspace.mayClose(() {}), isTrue);
  });

  test('a key quote typed at the end of a line is kept', () {
    final chips = ValueChipFormatter(onKept: (_) {});
    expect(
      chips.formatEditUpdate(at('{\n  ', 4), at('{\n  "', 5)).text,
      '{\n  "',
    );
  });

  testWidgets('an error marks its line, opens its popup and holds it back', (
    tester,
  ) async {
    final checks = await show(tester, text: script, result: error);
    expect(checks.holdReason('f1'), 'Not sent until the error is fixed');

    final marks = linesIn(tester, code).widget.marks;
    expect(
      [for (final mark in marks) (mark.range.textInside(script), mark.wave)],
      [('RESERVE', true)],
    );
    final semantics = tester.ensureSemantics();
    expect(
      find.semantics.byHint("Line 6: expected ':'"),
      isSemantics(isTextField: true, value: script),
    );
    semantics.dispose();

    await pressTold(tester, "Syntax error, line 6: expected ':'");
    expect(find.byKey(const Key('error popup')), findsOneWidget);
    expect(find.text("expected ':'"), findsOneWidget);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('error popup')), findsNothing);

    await tester.tap(find.text('1 error'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('error popup')), findsOneWidget);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    await tester.tap(code);
    controller(tester).selection = const .collapsed(offset: 0);
    await tester.pump();
    await tester.sendKeyEvent(.f8);
    await tester.pumpAndSettle();
    expect(
      controller(tester).selection.baseOffset,
      script.indexOf('RESERVE\n'),
    );
    expect(find.byKey(const Key('error popup')), findsOneWidget);
  });

  List<HostValueKeys> knowing(Map<String, List<String>> keys) => [
    for (final MapEntry(key: host, value: env) in keys.entries)
      HostValueKeys(host, [
        BridgeValueKeys(server: 'github', env: env, headers: const []),
      ]),
  ];

  final threeHosts = knowing({
    'This Mac': ['GITHUB_TOKEN', 'GITHUB_TOOLSETS'],
    'Build server': ['GITHUB_TOKEN', 'GITHUB_TOOLSETS'],
    'Laptop': ['GITHUB_TOKEN'],
  });

  Future<void> showGithub(WidgetTester tester) => show(
    tester,
    text: github,
    fileName: 'github.json',
    mcpServer: true,
    hosts: threeHosts,
  );

  testWidgets('values show as chips that say which hosts have them', (
    tester,
  ) async {
    await showGithub(tester);
    expect(controller(tester).text, isNot(contains('null')));
    expectTexts(['on host', 'on 2 of 3 hosts', 'not set']);
    final tip = tester.widget<Tooltip>(
      around(find.text('on 2 of 3 hosts'), find.byType(Tooltip)),
    );
    expect(tip.message, 'Set on This Mac and Build server · not set on Laptop');
    expect(checked, [github]);
  });

  testWidgets('⌫ on a chip selects its key, a second ⌫ removes the entry', (
    tester,
  ) async {
    await showGithub(tester);
    await tester.tap(code);
    final shown = controller(tester).text;
    final after = shown.indexOf(chipMark) + 1;
    controller(tester).selection = .collapsed(offset: after);
    await tester.pump();
    await keyAndPump(tester, .backspace);
    final key = shown.indexOf('"GITHUB_TOKEN"');
    expect(
      controller(tester).selection,
      TextSelection(baseOffset: key, extentOffset: after),
    );
    await keyAndPump(tester, .backspace);
    final saved = documents.writes.last;
    expect(saved, isNot(contains('GITHUB_TOKEN')));
    expect(jsonDecode(saved), {
      'command': 'github-mcp-server',
      'env': {'GITHUB_TOOLSETS': null, 'GITHUB_HOST': null},
    });
  });

  testWidgets('a new key and its colon get a "not set" chip', (tester) async {
    await showGithub(tester);
    await tester.tap(code);
    final shown = controller(tester).text;
    final end = shown.lastIndexOf(chipMark) + 1;
    final typed = shown.replaceRange(end, end, ',\n    "NEW"');
    await type(tester, at(typed, end + 11));
    await type(
      tester,
      at(typed.replaceRange(end + 11, end + 11, ':'), end + 12),
    );
    expect(
      controller(tester).text.substring(end + 11),
      startsWith(': $chipMark'),
    );
    expect(controller(tester).selection.baseOffset, end + 14);
    expect(documents.writes.last, contains('"NEW": null'));
    expect(find.text('not set'), findsNWidgets(2));
  });

  testWidgets('a pasted value never reaches the Workspace or the editor', (
    tester,
  ) async {
    await showGithub(tester);
    await tester.tap(code);
    final seen = <String>[];
    controller(tester).addListener(() => seen.add(controller(tester).text));
    final shown = controller(tester).text;
    final end = shown.lastIndexOf(chipMark) + 1;
    const pasted = ',\n    "A": "s3cret",\n    "B": 42';
    await type(
      tester,
      at(shown.replaceRange(end, end, pasted), end + pasted.length),
    );
    expect(notices, [
      'Liquid kept 2 values out of the Workspace. Set them on each agent host.',
    ]);
    expect(seen.where((text) => text.contains('s3cret')), isEmpty);
    expect(documents.writes.where((text) => text.contains('s3cret')), isEmpty);
    expect(documents.writes.where((text) => text.contains('42')), isEmpty);
    expect(jsonDecode(documents.writes.last)['env'], containsPair('A', null));
    expect(checked.where((text) => text.contains('s3cret')), isEmpty);
  });

  testWidgets('"not set" gives the command for the host, with Copy', (
    tester,
  ) async {
    final copied = <String>[];
    final writing = writeClipboard;
    writeClipboard = (text) async => copied.add(text);
    addTearDown(() => writeClipboard = writing);
    await showGithub(tester);
    await pressTold(tester, 'value not set on any agent host');
    expect(
      find.text('GITHUB_HOST has no value on any agent host'),
      findsOneWidget,
    );
    expect(
      find.text(
        'Run this on each agent host in a terminal outside Liquid and type '
        'the value. Liquid and the Workspace never see it.',
      ),
      findsOneWidget,
    );
    expect(
      find.text('meta config mcp set-env github GITHUB_HOST'),
      findsOneWidget,
    );
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'Copy command');
    await tester.tap(find.byKey(const Key('copy command')));
    await tester.pumpAndSettle();
    expect(copied, ['meta config mcp set-env github GITHUB_HOST']);
    expect(
      tester.takeAnnouncements().map((said) => said.message),
      contains('Command copied'),
    );
  });

  testWidgets('⏎ on a partly set header opens the set-header command and '
      'names the hosts that lack it', (tester) async {
    await show(
      tester,
      text: '{\n  "url": "https://x",\n  "headers": {\n    "Authorization": null\n  }\n}',
      fileName: 'linear.json',
      mcpServer: true,
      hosts: const [
        HostValueKeys('This Mac', [
          BridgeValueKeys(
            server: 'linear',
            env: [],
            headers: ['Authorization'],
          ),
        ]),
        HostValueKeys('Laptop', []),
        HostValueKeys('Build server', []),
      ],
    );
    expect(find.text('on 1 of 3 hosts'), findsOneWidget);
    await tester.tap(code);
    controller(tester).selection = .collapsed(
      offset: controller(tester).text.indexOf(chipMark),
    );
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expectOne(
      mentioning(['Authorization', 'no value', 'Laptop', 'Build server']),
    );
    expectOne(find.text('meta config mcp set-header linear Authorization'));
  });
}
