import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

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
    expectOne(find.text('Every agent'));
    expectOne(find.text('This project'));
    expectNone(find.text('This agent'));
    expectNone(find.text(_changed));
  });

  testWidgets('a host without sets keeps the panel as it was', (tester) async {
    final host = FakeAgentHost()..agentList = [scoutOf()];
    host.session.instructionSources = _sources;
    await showThread(tester, host);
    expectNone(find.byKey(const Key('instruction list')));
    expectNone(find.text('Capability set'));
    expectOne(find.text('Instructions'));
  });

  testWidgets('a provider that gets no shared instructions is told', (
    tester,
  ) async {
    final host = SetsHost();
    host.session
      ..instructionSources = _sources.take(1).toList()
      ..chosen = const BridgeModelChoice(
        instance: 'cursor',
        model: 'auto',
        optionIds: [],
        values: [],
      );
    await showThread(tester, host, tools: toolsOf());
    expectOne(find.text('Claude Code and Codex only'));
  });
}
