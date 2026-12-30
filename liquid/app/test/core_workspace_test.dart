import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';

void main() {
  late CoreWorkspace core;
  late String page;

  setUp(() {
    core = CoreWorkspace();
    final area = core.now(
      (bridge) => bridge.apply(mutation: mutation(.createArea, text: 'Home')),
    );
    page = core
        .now(
          (bridge) => bridge.apply(
            mutation: mutation(.createPage, area: area.area, text: 'Plan'),
          ),
        )
        .page!;
  });

  BridgeMutation section(String text) =>
      mutation(.addSection, page: page, text: text);

  test('a Workspace opens again with its content', () async {
    await core.bridge.apply(mutation: section('One'));
    core.reopen();
    expect(core.sectionsOf(page), [
      ['One'],
    ]);
  });

  test('two Workspaces share nothing', () async {
    final other = CoreWorkspace();
    await core.bridge.apply(mutation: section('One'));
    expect(other.areas, isEmpty);
  });

  test('held, refused and late answers are the core’s own', () async {
    core.gate = Completer();
    core.gatedKinds = {.addSection};
    final held = core.bridge.apply(mutation: section('Held'));
    await pumpEventQueue();
    expect(core.sectionsOf(page), isEmpty);
    core.gate!.complete();
    await held;
    expect(core.sectionsOf(page), [
      ['Held'],
    ]);

    core.refuseNext = 1;
    await expectLater(
      core.bridge.apply(mutation: section('Refused')),
      throwsA('refused'),
    );
    expect(core.sectionsOf(page), hasLength(1));

    core.deferReads(.views);
    BridgeAnswer? late;
    unawaited(
      core.bridge
          .query(query: query(.views, page: page))
          .then((it) => late = it),
    );
    await core.bridge.apply(mutation: section('After'));
    expect(late, isNull);
    core.resumeReads();
    await pumpEventQueue();
    expect(late!.views, hasLength(1));
  });

  test('the built-in agent asks first and then writes as itself', () {
    expect(() => core.agent('page new', {'title': 'Trips'}), throwsStateError);
    core.allowAgent();
    core.agent('page new', {'title': 'Trips'});
    expect(core.entries().first.actor.kind, BridgeActorKind.agent);
  });
}
