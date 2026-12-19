import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';

import 'focus_kit.dart';

BridgeCheck failing(List<(int, String)> errors) => BridgeCheck(
  checked: true,
  diagnostics: [
    for (final (line, message) in errors)
      BridgeDiagnostic(line: line, message: message),
  ],
);

const passing = BridgeCheck(checked: true, diagnostics: []);

void main() {
  test(
    'asks the threads host first and the next one when it is gone',
    () async {
      final asked = <String>[];
      final checks = CodeChecks(
        hosts: () => [
          CheckHost('This Mac', (file, text, mcp) async {
            asked.add('This Mac');
            throw StateError('offline');
          }),
          CheckHost('Laptop', (file, text, mcp) async {
            asked.add('Laptop $file $mcp');
            return failing([(6, "expected ':'")]);
          }),
        ],
      );
      await checks.check('f1', 'budget_check.py', 'text', mcpServer: false);
      expect(asked, ['This Mac', 'Laptop budget_check.py false']);
      expect(checks.of('f1')!.diagnostics.single.message, "expected ':'");
      expect(checks.isHeldBack('f1'), isTrue);
      expect(checks.holdReason('f1'), 'Not sent until the error is fixed');
    },
  );

  test('no reachable host is "Not checked" and holds nothing back', () async {
    final checks = CodeChecks(hosts: () => const []);
    checks.edited('f1');
    expect(checks.isHeldBack('f1'), isTrue);
    await checks.check('f1', 'a.py', 'x', mcpServer: false);
    expect(checks.of('f1')!.checked, isFalse);
    expect(checks.of('f1')!.reason, 'No agent host reachable');
    expect(checks.isHeldBack('f1'), isFalse);
    expect(checks.holdReason('f1'), isNull);
  });

  test('an unkept change holds its item back until it is kept', () async {
    final unkept = ValueNotifier<List<BridgeCodeReview>>([
      const BridgeCodeReview(code: 'f1', action: 'a1', line: 6),
    ]);
    final checks = CodeChecks(hosts: () => const [], unkept: unkept);
    await checks.check('f1', 'a.py', 'x', mcpServer: false);
    expect(checks.isHeldBack('f1'), isTrue);
    expect(checks.holdReason('f1'), 'Not sent until kept');
    expect(checks.isHeldBack('f2'), isFalse);

    var told = 0;
    checks.addListener(() => told++);
    unkept.value = const [];
    expect(told, 1);
    expect(checks.isHeldBack('f1'), isFalse);
    expect(checks.holdReason('f1'), isNull);
  });

  test('an older answer never replaces the newer one', () async {
    final answers = <String, Completer<BridgeCheck>>{};
    final checks = CodeChecks(
      hosts: () => [
        CheckHost('This Mac', (file, text, mcp) {
          return (answers[text] = Completer<BridgeCheck>()).future;
        }),
      ],
    );
    final first = checks.check('f1', 'a.py', 'old', mcpServer: false);
    final second = checks.check('f1', 'a.py', 'new', mcpServer: false);
    answers['new']!.complete(passing);
    await second;
    answers['old']!.complete(failing([(1, 'bad')]));
    await first;
    expect(checks.of('f1')!.diagnostics, isEmpty);
    expect(checks.isHeldBack('f1'), isFalse);
  });

  Future<CodeChecks> slot(WidgetTester tester, BridgeCheck? result) async {
    final checks = CodeChecks(
      hosts: () => [
        if (result != null) CheckHost('This Mac', (_, _, _) async => result),
      ],
    );
    await checks.check('f1', 'a.py', 'x', mcpServer: false);
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: CheckSlot(checks: checks, item: 'f1'),
        ),
      ),
    );
    return checks;
  }

  testWidgets('a passing check leaves the slot empty', (tester) async {
    await slot(tester, passing);
    expect(find.byType(Text), findsNothing);
  });

  testWidgets('errors read "1 error" or "N errors" and open the popup', (
    tester,
  ) async {
    final checks = await slot(tester, failing([(6, "expected ':'")]));
    expect(find.text('1 error'), findsOneWidget);
    expect(
      find.bySemanticsLabel("1 error: line 6, expected ':'"),
      findsOneWidget,
    );
    await tester.tap(find.text('1 error'));
    expect(checks.opened.value, ('f1', 0));

    await slot(tester, failing([(1, 'a'), (2, 'b')]));
    expect(find.text('2 errors'), findsOneWidget);
  });

  testWidgets('no host reads "Not checked" with why on hover', (tester) async {
    await slot(tester, null);
    expect(find.text('Not checked'), findsOneWidget);
    final tip = tester.widget<Tooltip>(
      find.ancestor(
        of: find.text('Not checked'),
        matching: find.byType(Tooltip),
      ),
    );
    expect(tip.message, 'No agent host reachable');
  });
}
