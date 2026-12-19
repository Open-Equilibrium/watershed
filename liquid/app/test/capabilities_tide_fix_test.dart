import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/capabilities/code_editor.dart';
import 'package:liquid/src/capabilities/tide_fix.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';

class CodeWorkspace extends FakeWorkspace {
  final codes = <String, String>{};
  final written = <String>[];
  final unkept = <(BridgeCodeReview, String)>[];

  @override
  Future<String> capabilitiesCodeText({required String code}) async =>
      codes[code]!;

  @override
  Future<void> capabilitiesSetCodeText({
    required String code,
    required String text,
  }) async {
    written.add(text);
    codes[code] = text;
  }

  @override
  Future<List<BridgeCodeReview>> capabilitiesCodeReviews() async => [
    for (final (review, _) in unkept) review,
  ];

  void changeByTide(String code, String text, int line) {
    unkept.add((
      BridgeCodeReview(code: code, action: 'a1', line: line),
      codes[code]!,
    ));
    codes[code] = text;
    pending.add(
      BridgePending(
        action: 'a1',
        at: DateTime(2026, 12, 19, 11, 26).millisecondsSinceEpoch,
        actor: BridgeActor(kind: BridgeActorKind.agent, id: builtInAgent()),
        title: 'Changed budget_check.py',
        pages: const [],
      ),
    );
    announce(const BridgeResource(kind: BridgeResourceKind.reviews));
  }

  @override
  Future<void> keep({required List<String> actions}) {
    unkept.removeWhere((held) => actions.contains(held.$1.action));
    return super.keep(actions: actions);
  }

  @override
  Future<BridgeReverted> revert({required List<String> actions}) async {
    for (final (review, before) in unkept) {
      if (actions.contains(review.action)) codes[review.code] = before;
    }
    unkept.removeWhere((held) => actions.contains(held.$1.action));
    pending.removeWhere((item) => actions.contains(item.action));
    announce(const BridgeResource(kind: BridgeResourceKind.reviews));
    return super.revert(actions: actions);
  }
}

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
  String shown(WidgetTester tester) =>
      tester.widget<TextField>(code).controller!.text;
  String markedForTide(WidgetTester tester) {
    final context = tester.element(code);
    final marked = StringBuffer();
    tester
        .widget<TextField>(code)
        .controller!
        .buildTextSpan(context: context, withComposing: false)
        .visitChildren((span) {
          if (span is TextSpan &&
              span.text != null &&
              span.style?.decorationColor == context.ws.tide) {
            marked.write(span.text);
          }
          return true;
        });
    return marked.toString();
  }

  late CodeWorkspace fake;
  late WorkspaceState state;
  late UnkeptCode unkept;
  late CodeChecks checks;
  late List<String> checked;
  late List<String> asked;

  Future<void> show(WidgetTester tester, {BridgeCheck answer = error}) async {
    fake = CodeWorkspace()..codes['f1'] = broken;
    state = WorkspaceState(fake);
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
            CheckSlot(checks: checks, item: 'f1'),
            Expanded(
              child: CodeEditor(
                documents: WorkspaceCodeDocuments(fake),
                checks: checks,
                code: 'f1',
                fileName: 'budget_check.py',
                workspace: state,
                askTide: (request) async => asked.add(request),
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('the editor reads and writes the Workspace’s Code document', (
    tester,
  ) async {
    await show(tester, answer: passing);
    expect(shown(tester), broken);

    await tester.tap(code);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: fixed,
        selection: TextSelection.collapsed(offset: 20),
      ),
    );
    await tester.pumpAndSettle();
    expect(fake.written, [fixed]);
    expect(fake.codes['f1'], fixed);
  });

  testWidgets('Fix with Tide sends the error, the file and its text at once', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(find.text('1 error'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('fix with tide')), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(asked, [
      "[budget_check.py](liquid://code/f1) line 3: expected ':'\n\n```\n$broken\n```",
    ]);
    expect(find.byKey(const Key('error popup')), findsNothing);
  });

  testWidgets('Tide’s change waits under its line until kept, then is sent', (
    tester,
  ) async {
    await show(tester);
    expect(checks.holdReason('f1'), 'Not sent until the error is fixed');

    fake.changeByTide('f1', fixed, 3);
    await tester.pumpAndSettle();
    expect(shown(tester), fixed);
    expect(markedForTide(tester), 'def main():');
    expect(checks.isHeldBack('f1'), isTrue);
    expect(checks.holdReason('f1'), 'Not sent until kept');
    expect(
      find.bySemanticsLabel('Review Tide’s change 1 of 1'),
      findsOneWidget,
    );
    expect(find.byKey(const Key('review revert')), findsOneWidget);
    expect(find.byKey(const Key('review keep all')), findsNothing);
    final keep = find.byKey(const Key('review keep'));
    expect(Focus.of(tester.element(find.text('Keep'))).hasFocus, isTrue);
    expect(
      tester.getTopLeft(keep).dy,
      greaterThan(tester.getTopLeft(code).dy + 2 * 18),
    );

    final before = checked.length;
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(fake.kept, [
      ['a1'],
    ]);
    expect(checked.length, greaterThan(before));
    expect(checked.last, fixed);
    expect(checks.isHeldBack('f1'), isFalse);
    expect(checks.holdReason('f1'), isNull);
    expect(find.byKey(const Key('code review')), findsNothing);
    expect(markedForTide(tester), isEmpty);
    expect(tester.takeAnnouncements().map((said) => said.message), [
      'budget_check.py: sent to agent hosts',
    ]);
  });

  testWidgets('⌫ reverts Tide’s change and restores the text', (tester) async {
    await show(tester);
    fake.changeByTide('f1', fixed, 3);
    await tester.pumpAndSettle();
    expect(shown(tester), fixed);

    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    await tester.pumpAndSettle();
    expect(fake.reverted, [
      ['a1'],
    ]);
    expect(shown(tester), broken);
    expect(checks.holdReason('f1'), 'Not sent until the error is fixed');
    expect(find.byKey(const Key('code review')), findsNothing);
    expect(tester.takeAnnouncements(), isEmpty);
  });
}
