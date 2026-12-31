import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/rust/api/capabilities.dart';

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

  test('no reachable host is "Not checked" and holds the code back', () async {
    final checks = CodeChecks(hosts: () => const []);
    checks.edited('f1');
    expect(checks.isHeldBack('f1'), isTrue);
    await checks.check('f1', 'a.py', 'x', mcpServer: false);
    expect(checks.of('f1')!.checked, isFalse);
    expect(checks.of('f1')!.reason, 'No agent host reachable');
    expect(checks.isHeldBack('f1'), isTrue);
    expect(checks.holdReason('f1'), 'Not sent until it is checked');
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
  });
}
