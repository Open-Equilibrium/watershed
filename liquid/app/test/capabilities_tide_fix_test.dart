import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/capabilities/code_editor.dart';
import 'package:liquid/src/capabilities/tide_fix.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const broken =
    'import sys\n'
    '\n'
    'def main()\n'
    '    return 0';

const fixed =
    'import sys\n'
    '\n'
    'def main():\n'
    '    return 0';

const error = BridgeCheck(
  checked: true,
  diagnostics: [BridgeDiagnostic(line: 3, message: "expected ':'")],
);

const passing = BridgeCheck(checked: true, diagnostics: []);

void main() {
  final code = find.byKey(const Key('capability code'));
  String shown(WidgetTester tester) => codeIn(tester, code).text;
  String markedForTide(WidgetTester tester) {
    final context = tester.element(code);
    final marked = StringBuffer();
    for (final line in tester.widgetList<RichText>(
      find.descendant(of: code, matching: find.bySubtype<RichText>()),
    )) {
      line.text.visitChildren((span) {
        if (span is TextSpan &&
            span.text != null &&
            span.style?.decorationColor == context.ws.tide) {
          marked.write(span.text);
        }
        return true;
      });
    }
    return marked.toString();
  }

  final scout = HostAgent(
    host: FakeAgentHost(),
    address: null,
    agent: agentOf('Scout', id: '36a4c724-681d-495c-91f7-1564990b5f25'),
  );
  late CoreWorkspace core;
  late String file;
  late WorkspaceState state;
  late UnkeptCode unkept;
  late CodeChecks checks;
  late List<String> checked;
  late List<String> asked;

  Future<void> show(WidgetTester tester, {BridgeCheck answer = error}) async {
    core = CoreWorkspace()..seed();
    core.setCode('scripts/budget_check.py', broken);
    file = core.idOf('scripts/budget_check.py');
    state = WorkspaceState(core.bridge);
    await state.start(show: false);
    unkept = UnkeptCode(state);
    checked = [];
    asked = [];
    checks = CodeChecks(
      hosts: () => [
        CheckHost('This Mac', (file, text, mcp) async {
          checked.add(text);
          return text == fixed ? passing : answer;
        }),
      ],
      unkept: unkept,
    );
    addTearDown(() {
      checks.dispose();
      unkept.dispose();
    });
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            CheckSlot(checks: checks, item: file),
            Expanded(
              child: CodeEditor(
                documents: WorkspaceCodeDocuments(core.bridge),
                checks: checks,
                code: file,
                fileName: 'budget_check.py',
                workspace: state,
                agents: [scout],
                askTide: (request) async => asked.add(request),
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  void changeByTide([String? profile]) {
    core.allowAgent(profile: profile);
    final read =
        core.agent('code read', {'code': file}, profile: profile)! as Map;
    core.agent('code set', {
      'code': file,
      'text': fixed,
      'version': read['version'],
    }, profile: profile);
  }

  testWidgets('code review identifies the author of the change', (
    tester,
  ) async {
    await show(tester);
    changeByTide(scout.agent.id);
    await tester.pumpAndSettle();
    expectOne(find.text(scout.name));
  });

  testWidgets('Fix with Tide sends the error, the file and its text at once', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(find.text('1 error'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('fix with tide')), findsOneWidget);

    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(asked, [
      "[budget_check.py](liquid://code/$file) line 3: expected ':'\n\n```\n$broken\n```",
    ]);
    expect(find.byKey(const Key('error popup')), findsNothing);
  });

  testWidgets('Tide’s change waits under its line until kept, then is sent', (
    tester,
  ) async {
    await show(tester);
    expect(checks.holdReason(file), 'Not sent until the error is fixed');

    changeByTide();
    await tester.pumpAndSettle();
    expect(shown(tester), fixed);
    expect(markedForTide(tester), 'def main():');
    expect(checks.isHeldBack(file), isTrue);
    expect(checks.holdReason(file), 'Not sent until kept');
    expect(find.byKey(const Key('code seam')), findsOneWidget);
    expectOne(find.bySemanticsLabel('Review Tide’s change 1 of 1'));
    expect(find.byKey(const Key('review revert')), findsOneWidget);
    expect(find.byKey(const Key('review keep all')), findsNothing);
    final keep = find.byKey(const Key('review keep'));
    expect(Focus.of(tester.element(find.text('Keep'))).hasFocus, isTrue);
    expect(
      tester.getTopLeft(keep).dy,
      greaterThan(tester.getTopLeft(code).dy + 2 * 18),
    );

    final before = checked.length;
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(core.called('keep'), hasLength(1));
    expect(checked.length, greaterThan(before));
    expect(checked.last, fixed);
    expect(checks.isHeldBack(file), isFalse);
    expect(checks.holdReason(file), isNull);
    expect(find.byKey(const Key('code seam')), findsNothing);
    expect(find.byKey(const Key('code review')), findsNothing);
    expect(markedForTide(tester), isEmpty);
    expect(tester.takeAnnouncements().map((said) => said.message), [
      'budget_check.py: sent to agent hosts',
    ]);
  });

  testWidgets('⌫ reverts Tide’s change and restores the text', (tester) async {
    await show(tester);
    changeByTide();
    await tester.pumpAndSettle();
    expect(shown(tester), fixed);

    await tester.sendKeyEvent(.backspace);
    await tester.pumpAndSettle();
    expect(core.called('revert'), hasLength(1));
    expect(core.codeOf('scripts/budget_check.py'), broken);
    expect(shown(tester), broken);
    expect(checks.holdReason(file), 'Not sent until the error is fixed');
    expect(find.byKey(const Key('code review')), findsNothing);
    expect(tester.takeAnnouncements(), isEmpty);
  });
}
