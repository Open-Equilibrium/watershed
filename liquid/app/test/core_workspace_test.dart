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
    addTearDown(core.dispose);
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

  testWidgets('answers and changes arrive with a pump, never by waiting', (
    tester,
  ) async {
    final seen = <BridgeChange>[];
    final pages = core.bridge
        .subscribe(
          subscription: 1,
          resource: BridgeResource(kind: .views, page: page),
        )
        .listen(seen.add);
    await tester.pump();
    final before = seen.length;
    BridgeApplied? added;
    unawaited(
      core.bridge.apply(mutation: section('One')).then((it) => added = it),
    );
    expect(added, isNull);
    await tester.pump();
    expect(added?.view, isNotNull);
    expect(seen.length, greaterThan(before));
    unawaited(core.bridge.close(subscription: 1));
    unawaited(pages.cancel());
    await tester.pump();
  });

  test('a Workspace opens again with its content', () async {
    await core.bridge.apply(mutation: section('One'));
    core.reopen();
    expect(core.sectionsOf(page), [
      ['One'],
    ]);
  });

  test('two Workspaces share nothing', () async {
    final other = CoreWorkspace();
    addTearDown(other.dispose);
    await core.bridge.apply(mutation: section('One'));
    expect(other.areas, isEmpty);
  });

  test('a refusal of the core is an error', () async {
    await expectLater(
      core.bridge.apply(mutation: mutation(.renamePage, page: 'nowhere')),
      throwsA(isA<String>()),
    );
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

  test('time passes for the core when a test says so, and for it alone', () {
    const hour = Duration(hours: 1);
    Duration ahead(CoreWorkspace core) {
      core.now(
        (bridge) => bridge.apply(mutation: mutation(.createArea, text: 'Home')),
      );
      final at = DateTime.fromMillisecondsSinceEpoch(core.entries().first.at);
      return at.difference(DateTime.now());
    }

    core.pass(hour);
    core.reopen();
    expect(ahead(core), greaterThan(hour ~/ 2));
    final next = CoreWorkspace();
    addTearDown(next.dispose);
    expect(ahead(next), lessThan(hour ~/ 2));
  });
}
