import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/provider_mark.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

ProviderLabel _label(
  String instance,
  String name, {
  String driver = 'codex',
  bool toldApart = false,
}) => ProviderLabel(
  instance: instance,
  driver: driver,
  name: name,
  toldApart: toldApart,
  models: const [ModelLabel(id: 'gpt-6.3', name: 'GPT-6.3')],
);

void main() {
  testWidgets('a thread’s card shows its provider and the ones before it, and '
      'its hover card the model and the handoff', (tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [
        threadOf(
          'one',
          title: 'Fix login',
          provider: 'work',
          model: 'gpt-6.3',
          earlierProviders: const ['claude', 'gone'],
        ),
        threadOf('two', title: 'Old host'),
      ],
    );
    final card = find.byKey(const Key('session-one'));
    Iterable<String> marks() => tester
        .widgetList<ProviderMark>(inside(card, find.byType(ProviderMark)))
        .map((mark) => '${mark.instance} ${mark.name}');
    List<String> hover() => tester
        .widget<Tooltip>(
          find.ancestor(of: card, matching: find.byType(Tooltip)).first,
        )
        .richMessage!
        .toPlainText()
        .split('\n');
    expect(marks(), isEmpty);
    bench.host.noticeNews.add(
      BridgeHostNotices(
        updates: const [],
        providers: [
          _label('claude', 'Claude', driver: 'claudeAgent'),
          _label('work', 'Codex Work', toldApart: true),
        ],
      ),
    );
    await tester.pumpAndSettle();
    expect(marks(), ['claudeAgent Claude', 'codex Codex Work']);
    expectOne(inside(card, find.text('CW')));
    expect(
      hover(),
      containsAllInOrder([
        'GPT-6.3 · Codex Work',
        'Handed off from Claude, gone',
      ]),
    );
    bench.host.noticeNews.add(
      BridgeHostNotices(
        updates: const [],
        providers: [_label('work', 'Codex Work')],
      ),
    );
    await tester.pumpAndSettle();
    expectNone(inside(card, find.text('CW')));
    expect(hover(), contains('GPT-6.3'));
  });
}
