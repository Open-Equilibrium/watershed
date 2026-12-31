import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'focus_kit.dart';
import 'sets_kit.dart';
import 'steps_kit.dart';

const _changed = 'Changed since this thread started';

BridgeInstructionSource _source(
  InstructionOrigin origin,
  String name, {
  bool changed = false,
}) => BridgeInstructionSource(origin: origin, name: name, changed: changed);

final _sources = [
  _source(.everyAgent, 'Code review', changed: true),
  _source(.everyAgent, 'Tone'),
  _source(.project, 'AGENTS.md'),
  _source(.agent, 'instructions.md'),
];

void main() {
  testWidgets('a thread without an agent lists its two origins, and one from '
      'before the upgrade carries no mark', (tester) async {
    final host = SetsHost();
    host.session.instructionSources = [_sources[1], _sources[2]];
    await showThread(tester, host, tools: toolsOf());
    expectTexts(['Every agent', 'This project'], none: ['This agent']);
    expectNone(find.text(_changed));
  });
}
