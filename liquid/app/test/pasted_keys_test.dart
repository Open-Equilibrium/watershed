import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/pasted_keys/pasted_keys.dart';

import 'pasted_keys_kit.dart';

void main() {
  test('a line that is a key, or gives one to a name, is taken out of the '
      'pasted text', () {
    for (final (pasted, names, rest) in [
      (fakeKey(), ['GITHUB_TOKEN'], ''),
      ('  ${fakeKey()}\n', ['GITHUB_TOKEN'], ''),
      ('DEPLOY_TOKEN=${fakeKey()}', ['DEPLOY_TOKEN'], ''),
      ('export TOKEN="${fakeKey()}" # push', ['TOKEN'], ''),
      ("token = '${fakeKey()}'", ['token'], ''),
      (
        'Use this\n${fakeKey()}\nto push',
        ['GITHUB_TOKEN'],
        'Use this\nto push',
      ),
      ('${fakeKey()}\n${fakeKey('b')}\n', ['GITHUB_TOKEN', 'GITHUB_TOKEN'], ''),
      ('${'sk-ant-'}oat01-${fakeBody(90)}', ['CLAUDE_CODE_OAUTH_TOKEN'], ''),
      ('${'hf'}_${fakeLetters(34)}', ['HF_TOKEN'], ''),
    ]) {
      final split = splitPastedKeys(pasted)!;
      expect([for (final key in split.keys) key.name], names);
      expect(split.text, rest);
    }
  });

  test('text around a key, a public name, a placeholder and other text stay '
      'text', () {
    for (final pasted in [
      'my token is ${fakeKey()}',
      'VITE_TOKEN=${fakeKey()}',
      '${'ghp'}_${'x' * 36}',
      '${fakeKey()}${'a' * 480}',
      'A plain sentence that is longer than any key would need to be.',
    ]) {
      expect(
        splitPastedKeys(pasted),
        isNull,
        reason: 'length ${pasted.length}',
      );
    }
  });

  test('a reference is found by its secret file and shows as its name', () {
    final file = '/home/me/.t3/secrets/files/${'0a' * 16}';
    final text = 'Use ${securedKeyReference('TOKEN', file)} to push';
    final (:name, file: found, :start, :end) = securedKeysIn(text).single;
    expect((name, found), ('TOKEN', file));
    expect(text.replaceRange(start, end, '-'), 'Use - to push');
    expect(withSecuredKeyNames(text), 'Use TOKEN to push');
    expect(securedKeysIn(securedKeyReference('TOKEN', '/etc/passwd')), isEmpty);
  });

  test('a key shows its value in no text of its own', () {
    final key = pastedKeyIn(fakeKey())!;
    expect('$key ${[key]} ${PastedKeys()..add([key])}', isNot(contains('ghp')));
  });
}
