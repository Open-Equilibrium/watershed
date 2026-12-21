import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/value_chips.dart';
import 'package:liquid/src/capabilities/value_slots.dart';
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

  test('a key quote typed at the end of a line or the text does not throw', () {
    final chips = ValueChipFormatter(onKept: (_) {});
    const typed = '{\n  "\n}';
    expect(chips.formatEditUpdate(at('{\n  \n}', 4), at(typed, 5)).text, typed);
    expect(
      chips.formatEditUpdate(at('{\n  ', 4), at('{\n  "', 5)).text,
      '{\n  "',
    );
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
    expect(partly.unset, ['Laptop']);
    expect(everywhere.opens, isFalse);
    expect(partly.opens, isTrue);

    final nowhere = of([]);
    expect(nowhere.label, 'not set');
    expect(nowhere.notSet, isTrue);
    expect(nowhere.semantics, 'value not set on any agent host');
  });
}
