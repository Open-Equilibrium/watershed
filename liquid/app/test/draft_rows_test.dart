import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/draft_rows.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';

Finder _row(String text) => inside(find.byType(DraftRows), find.text(text));

void main() {
  Future<ChatBench> showDrafts(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    await bench.type('Plan the release\nwith all steps');
    bench.state.newSession(start: (address: null, root: '/work/web'));
    await tester.pumpAndSettle();
    await bench.type('Build the page');
    await bench.open('one');
    return bench;
  }

  testWidgets('review removing an alias after restart while original offline', (
    tester,
  ) async {
    final store = FakePrivateText();
    final texts = PrivateText(() async => store);
    final chat = await showChat(
      tester,
      open: null,
      privateText: texts,
      prepare: (host) => host.environment = 'local',
    );
    await texts.load();
    await chat.state.addHost('original', FakeAgentHost());
    await chat.state.openThread(
      'thread-1',
      address: 'original',
      root: acmeRoot,
    );
    await tester.pumpAndSettle();
    await chat.type('Only here');
    chat.state.newSession(start: (address: 'original', root: acmeRoot));
    await tester.pumpAndSettle();
    await chat.type('other draft');
    await chat.state.finish();
    final after = PrivateText(() async => store);
    final next = await showChat(
      tester,
      open: null,
      privateText: after,
      prepare: (host) => host.environment = 'local',
    );
    next.state.failHost('original', 'offline');
    await after.load();
    await next.state.addHost('another', FakeAgentHost());
    await next.state.removeHost('another');
    await tester.pumpAndSettle();
    await next.state.addHost('original', FakeAgentHost());
    await next.state.openThread(
      'thread-1',
      address: 'original',
      root: acmeRoot,
    );
    await tester.pumpAndSettle();
    expect(next.draft.text, 'Only here');
  });

  testWidgets('unsent drafts are listed above the threads and open again', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    expectOne(_row('Plan the release'));
    expectOne(_row('acme-api'));
    expectOne(_row('web'));
    expect(
      tester.getTopLeft(_row('Build the page')).dy,
      lessThan(tester.getTopLeft(_row('Plan the release')).dy),
    );

    await tap(tester, _row('Plan the release'));
    expect(bench.draft.text, 'Plan the release\nwith all steps');
    expectOne(_row('Plan the release'));
    await bench.type('Plan it all');
    expectOne(_row('Plan the release'));

    await bench.press(.digit1);
    expect(bench.draft.text, 'Build the page');
    await bench.press(.digit3);
    expect(bench.host.calls.last, 'open one');
    expectOne(_row('Plan it all'));
  });

  testWidgets('unsent text of drafts and threads comes back after a restart, '
      'without its files', (tester) async {
    final pickFiles = MediaPlatform.pickFiles;
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    MediaPlatform.pickFiles = () async => [.bytes('notes.txt', Uint8List(3))];
    final store = FakePrivateText();
    Future<ChatBench> start() async {
      final texts = PrivateText(() async => store);
      final bench = await showChat(
        tester,
        open: null,
        threads: [threadOf('one', title: 'Fix login')],
        privateText: texts,
      );
      unawaited(texts.load());
      await tester.pumpAndSettle();
      return bench;
    }

    final before = await start();
    await before.type('Plan the release');
    await before.attachFiles();
    await before.open('one');
    before.session.sendError = 'The host closed before it answered.';
    await before.submit('Then test it');
    await before.state.finish();

    final after = await start();
    await after.open('one');
    expect(after.draft.text, 'Then test it');
    await after.type('Changed');
    await after.type('Then test it');
    await after.submit();
    expect(after.session.sendIds.single, before.session.sendIds.single);
    await tap(tester, _row('Plan the release'));
    expect(after.draft.text, 'Plan the release');
    expectOne(find.text('notes.txt'));
    expect(after.state.composerDrafts.attachments.lost, isTrue);
    expect(after.submitButton.disabledReason, isNotNull);
  });

  testWidgets('removing a host clears its saved thread text', (tester) async {
    final store = FakePrivateText();
    final texts = PrivateText(() async => store);
    final chat = await showChat(tester, privateText: texts);
    await texts.load();
    await chat.type('Only here');
    String saved() =>
        String.fromCharCodes(store.files['composer-drafts'] ?? []);
    expect(saved(), contains('Only here'));
    await chat.state.addHost('another', FakeAgentHost());
    chat.state.failHost(null, 'offline');
    await chat.state.removeHost('another');
    await tester.pumpAndSettle();
    expect(saved(), contains('Only here'));
    await chat.state.removeHost(null);
    await tester.pumpAndSettle();
    expect(saved(), isNot(contains('Only here')));
    await chat.state.addHost(null, FakeAgentHost());
    await chat.open('thread-1');
    await chat.type('After adding it back');
    expect(saved(), contains('After adding it back'));
  });

  testWidgets('a stashed prompt leaves the open draft without a row', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    await tap(tester, _row('Build the page'));
    await bench.press(.keyS);
    expect(bench.draft.text, isEmpty);
    expectNone(_row('Build the page'));
    expectOne(_row('Plan the release'));

    await bench.press(.keyS);
    expect(bench.draft.text, 'Build the page');
    await bench.open('one');
    expectOne(_row('Build the page'));
  });

  testWidgets('a discarded draft comes back with undo unless a new one was '
      'written in its place', (tester) async {
    final bench = await showDrafts(tester);
    final row = find.ancestor(
      of: _row('Build the page'),
      matching: find.byWidgetPredicate(
        (widget) => '${widget.key}'.contains('draft-thread-'),
      ),
    );
    final discard = inside(row, find.byTooltip('Discard draft'));
    await tap(tester, discard);
    expectNone(_row('Build the page'));
    expectOne(find.text('Discarded 1 draft'));
    await tap(tester, find.byKey(const Key('status undo')));
    expectOne(_row('Build the page'));

    await tap(tester, _row('Build the page'));
    await tap(tester, discard);
    expect(bench.draft.text, isEmpty);
    await bench.type('Something else');
    await tap(tester, find.byKey(const Key('status undo')));
    expect(bench.draft.text, 'Something else');
    expectOne(mentioning(['restore draft', 'new content']));
  });
}
