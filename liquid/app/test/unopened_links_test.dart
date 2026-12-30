import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

void main() {
  const url = 'https://example.com/';

  test('a link that no program opens is told, one that opens is not', () async {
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
  }, skip: !Platform.isLinux);

  testWidgets('the window names the link that no program could open', (
    tester,
  ) async {
    await showChat(tester);
    Links.unopened!(url);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('No program on this device could open $url'));
  });
}
