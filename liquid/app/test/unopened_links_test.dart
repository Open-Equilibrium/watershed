import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/system_open.dart' show systemOpen;
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

void main() {
  const url = 'https://example.com/';

  if (Platform.isLinux) {
    test('links and files use the same desktop launcher', () async {
      const channel = MethodChannel('liquid/window');
      final messenger =
          TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
      final targets = <Object?>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'open');
        targets.add(call.arguments);
        return [3, 'no handler'];
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      expect((await systemOpen(url)).exitCode, 3);
      expect(await runOpener(('xdg-open', ['/a file'])), 'no handler');
      expect(targets, [url, '/a file']);
    });

    test(
      'a link that no program opens is told, one that opens is not',
      () async {
        final told = <String>[];
        final run = SystemOpener.run;
        Links.unopened = told.add;
        addTearDown(() {
          SystemOpener.run = run;
          Links.unopened = null;
        });
        SystemOpener.run = (_, _) async => ProcessResult(0, 0, '', '');
        await Links.browse(url);
        expect(told, isEmpty);
        SystemOpener.run = (_, _) async => ProcessResult(0, 3, '', 'no method');
        await Links.browse(url);
        await Links.dial('+4930901820');
        SystemOpener.run = (program, arguments) =>
            throw ProcessException(program, arguments, 'not found');
        await Links.browse(url);
        expect(told, [url, 'tel:+4930901820', url]);
      },
    );

    test('Linux selects the file in the file manager, or opens its folder when '
        'none answers', () async {
      const channel = MethodChannel('liquid/window');
      final messenger =
          TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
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
    });
  }

  testWidgets('the window names the link that no program could open', (
    tester,
  ) async {
    await showChat(tester);
    Links.unopened!(url);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('No program on this device could open $url'));
  });
}
