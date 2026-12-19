import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/value_chips.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/workspace/formula_text.dart' show chipMark;

void main() {
  const stored =
      '{\n'
      '  "command": "github-mcp-server",\n'
      '  "args": ["stdio"],\n'
      '  "env": {\n'
      '    "GITHUB_TOKEN": null,\n'
      '    "GITHUB_TOOLSETS": null\n'
      '  }\n'
      '}';

  TextEditingValue at(String text, int offset) => TextEditingValue(
    text: text,
    selection: TextSelection.collapsed(offset: offset),
  );

  test('stored nulls under env show as chips and store back unchanged', () {
    final shown = displayOf(stored);
    expect(chipMark.allMatches(shown).length, 2);
    expect(shown, contains('"command": "github-mcp-server"'));
    expect(storedOf(shown), stored);
    expect(
      [for (final slot in valueSlots(shown)) slot.key],
      ['GITHUB_TOKEN', 'GITHUB_TOOLSETS'],
    );
  });

  test('a paste keeps the keys and turns every value into a chip', () {
    final kept = <int>[];
    final chips = ValueChipFormatter(onKept: kept.add);
    const before = '{\n  "url": "https://x",\n  "headers": {\n  }\n}';
    const pasted =
        '\n    "Authorization": "Bearer s3cret",\n    "X-Team": "blue"';
    final offset = before.indexOf('{\n  }') + 1;
    final after = chips.formatEditUpdate(
      at(before, offset),
      at(before.replaceRange(offset, offset, pasted), offset + pasted.length),
    );
    expect(after.text, isNot(contains('s3cret')));
    expect(after.text, isNot(contains('blue')));
    expect(chipMark.allMatches(after.text).length, 2);
    expect(after.selection.isValid, isTrue);
    expect(kept, [2]);
    expect(
      keptNotice(2),
      'Liquid kept 2 values out of the Workspace. '
      'Set them on each agent host.',
    );
    final saved = storedOf(after.text);
    expect(saved, contains('"Authorization": null'));
    expect(saved, contains('"X-Team": null'));
  });

  test('typing a new key and its colon inside env inserts a chip', () {
    final chips = ValueChipFormatter(onKept: (_) {});
    final shown = displayOf(stored).replaceFirst(
      '"GITHUB_TOOLSETS": $chipMark',
      '"GITHUB_TOOLSETS": $chipMark,\n    "GITHUB_HOST"',
    );
    final colon = shown.indexOf('"GITHUB_HOST"') + '"GITHUB_HOST"'.length;
    final after = chips.formatEditUpdate(
      at(shown, colon),
      at(shown.replaceRange(colon, colon, ':'), colon + 1),
    );
    expect(after.text.substring(colon), startsWith(': $chipMark'));
    expect(after.selection.baseOffset, colon + 3);
    expect(storedOf(after.text), contains('"GITHUB_HOST": null'));
  });

  test('a colon outside env and headers inserts nothing', () {
    final chips = ValueChipFormatter(onKept: (_) {});
    const text = '{\n  "command"\n}';
    final colon = text.indexOf('"command"') + 9;
    final after = chips.formatEditUpdate(
      at(text, colon),
      at(text.replaceRange(colon, colon, ':'), colon + 1),
    );
    expect(after.text, '{\n  "command":\n}');
  });

  test('the chip says where the value is set', () {
    List<HostValueKeys> hosts(List<String> withValue) => [
      for (final host in ['This Mac', 'Build server', 'Laptop'])
        HostValueKeys(host, [
          BridgeValueKeys(
            server: 'github',
            env: withValue.contains(host) ? ['GITHUB_TOOLSETS'] : [],
            headers: const [],
          ),
        ]),
    ];
    ChipStatus of(List<String> withValue) => chipStatus(
      hosts(withValue),
      server: 'github',
      section: ValueSection.env,
      key: 'GITHUB_TOOLSETS',
    );

    final everywhere = of(['This Mac', 'Build server', 'Laptop']);
    expect(everywhere.label, 'on host');
    expect(everywhere.warning, isFalse);
    expect(
      everywhere.semantics,
      'value on host, set on This Mac, Build server and Laptop',
    );

    final partly = of(['This Mac', 'Build server']);
    expect(partly.label, 'on 2 of 3 hosts');
    expect(partly.warning, isTrue);
    expect(
      partly.tooltip,
      'Set on This Mac and Build server · not set on Laptop',
    );
    expect(partly.semantics, 'value on 2 of 3 agent hosts, not set on Laptop');

    final nowhere = of([]);
    expect(nowhere.label, 'not set');
    expect(nowhere.notSet, isTrue);
    expect(nowhere.semantics, 'value not set on any agent host');
  });

  test('the command sets env or headers on the host', () {
    expect(
      setCommand('github', ValueSection.env, 'GITHUB_HOST'),
      'meta config mcp set-env github GITHUB_HOST',
    );
    expect(
      setCommand('linear', ValueSection.headers, 'Authorization'),
      'meta config mcp set-header linear Authorization',
    );
  });
}
