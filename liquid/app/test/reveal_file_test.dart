import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/reveal_file.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  test('Linux selects the file in the file manager, or opens its folder when '
      'none answers', () async {
    const channel = MethodChannel('liquid/window');
    final messenger = binding.defaultBinaryMessenger;
    final asked = <Object?>[];
    final opened = <String>[];
    final run = SystemOpener.run;
    SystemOpener.run = (program, arguments) async {
      opened.addAll([program, ...arguments]);
      return ProcessResult(0, 0, '', '');
    };
    addTearDown(() {
      SystemOpener.run = run;
      messenger.setMockMethodCallHandler(channel, null);
    });
    var selects = true;
    messenger.setMockMethodCallHandler(channel, (call) async {
      asked.add((call.method, call.arguments));
      return selects;
    });
    expect(await revealFile('/tmp/a b/plan.md'), isNull);
    expect(asked, [('showFile', '/tmp/a b/plan.md')]);
    expect(opened, isEmpty);

    selects = false;
    expect(await revealFile('/tmp/a b/plan.md'), isNull);
    expect(opened, ['xdg-open', '/tmp/a b']);

    opened.clear();
    messenger.setMockMethodCallHandler(channel, null);
    expect(await revealFile('/tmp/a b/plan.md'), isNull);
    expect(opened, ['xdg-open', '/tmp/a b']);
  }, skip: !Platform.isLinux);
}
