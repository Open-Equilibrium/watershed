import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/server_config.dart';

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
      withValue(_own, .env, 'PORT'),
      _own.replaceFirst('null}', 'null, "PORT": null}'),
    );
    expect(withValue(_own, .env, 'TOKEN'), _own);
    expect(withUrl(_own, 'https://a.example/'), contains('"timeout": 30'));
  });

  test('Command lines, forms and version bumps lose and invent nothing', () {
    expect(shellWords("echo ''"), ['echo', '']);
    expect(ServerConfig.read('{"command": "a", "url": "b"}'), isNull);
    expect(withVersion(['docs@1.2.4'], 'docs', '1.2.3', '2.0.0'), isNull);
  });
}
