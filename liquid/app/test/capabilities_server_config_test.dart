import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/server_config.dart';
import 'package:liquid/src/capabilities/value_chips.dart' show ValueSection;

const _own = '''
{
  "note": "keep {me}",
  "command": "npx",
  "args": [
    "-y",
    "@acme/docs@1.2.3"
  ],
  "env": {"TOKEN": null},
  "timeout": 30
}
''';

void main() {
  test('A command is one line of shell words, quoted only where needed', () {
    for (final (line, words) in [
      ('npx -y @acme/docs@1.2.3', ['npx', '-y', '@acme/docs@1.2.3']),
      ("run 'a b' --name=it", ['run', 'a b', '--name=it']),
      (r"echo 'it'\''s' ''", ['echo', "it's", '']),
      (r"run 'C:\docs'", ['run', r'C:\docs']),
    ]) {
      expect(shellWords(line), words);
      final text = withCommand('{"command": "", "args": []}', line);
      expect(ServerConfig.read(text)!.line, line);
    }
    expect(shellWords(r'  a\ b "c \"d\"" C:\x '), ['a b', 'c "d"', r'C:\x']);
  });

  test('An edit changes only its own part of the person’s JSON', () {
    expect(
      withCommand(_own, 'npx -y @acme/docs@1.3.0'),
      _own.replaceFirst('1.2.3', '1.3.0'),
    );
    expect(
      withCommand(_own, 'bunx -y @acme/docs@1.2.3'),
      _own.replaceFirst('"npx"', '"bunx"'),
    );
    expect(
      withCommand(_own, 'npx docs'),
      _own.replaceFirst(RegExp(r'\[[\s\S]*?\]'), '["docs"]'),
    );
    expect(
      withValue(_own, ValueSection.env, 'PORT'),
      _own.replaceFirst('null}', 'null, "PORT": null}'),
    );
    expect(withValue(_own, ValueSection.env, 'TOKEN'), _own);
  });

  test(
    'Connecting the other way keeps every key that is not the old way’s',
    () {
      const url = '''
{
  "note": "keep {me}",
  "timeout": 30,
  "url": "https://mcp.example.com/"
}
''';
      final byUrl = withUrl(_own, ' https://mcp.example.com/ ');
      expect(byUrl, url);
      expect(ServerConfig.read(byUrl)!.url, isTrue);
      final back = withCommand(byUrl, 'docs --stdio');
      expect(
        back,
        url.replaceFirst(
          '"url": "https://mcp.example.com/"',
          '"command": "docs",\n  "args": ["--stdio"]',
        ),
      );
      expect(
        withUrl('{"command": "docs"}', 'https://a.example/'),
        '{\n  "url": "https://a.example/"\n}',
      );
      expect(
        withValue(
          '{"url": "https://a.example/"}',
          ValueSection.headers,
          'X-Key',
        ),
        '{"url": "https://a.example/", "headers": {"X-Key": null}}',
      );
    },
  );

  test('Only JSON a form can show in full is read', () {
    for (final text in [
      '{ broken',
      '[]',
      '{}',
      '{"command": 1}',
      '{"command": "a", "url": "b"}',
      '{"command": "a", "args": "b"}',
      '{"command": "a", "args": [1]}',
      '{"command": "a", "env": []}',
      '{"url": "a", "headers": 1}',
    ]) {
      expect(ServerConfig.read(text), isNull, reason: text);
    }
    expect(ServerConfig.read('{"command": "a"}')!.args, isEmpty);
  });

  test('A new version replaces only the pinned one', () {
    expect(
      withVersion(
        ['-y', '@acme/docs@1.2.3', '1.2.3'],
        '@acme/docs',
        '1.2.3',
        '2.0.0',
      ),
      ['-y', '@acme/docs@2.0.0', '1.2.3'],
    );
    expect(withVersion(['docs==1.2'], 'docs', '1.2', '1.3'), ['docs==1.3']);
    expect(withVersion(['docs@1.2.4'], 'docs', '1.2.3', '2.0.0'), isNull);
  });
}
