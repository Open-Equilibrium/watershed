import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/comment.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show agentName;

import 'page_clipboard.dart';
import 'pasted_keys_kit.dart' show pasteInto;
import 'comments_kit.dart';
import 'core_kit.dart';
import 'core_workspace.dart' show canView;
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart' show desk;

final _box = find.descendant(
  of: find.byKey(const Key('write comment')),
  matching: find.byType(TextField),
);

class _Asking() extends CommentKit {
  final host = FakeAgentHost()
    ..environment = desk
    ..agentList = [
      agentOf('builder', title: 'Builder of exports', thread: 'home'),
      agentOf('reviewer', thread: 'home-2'),
      agentOf('unnamed', named: false, thread: 'home-3'),
    ];
  late final SessionState session;

  late final ticket = pageOf('t1');

  List<String> known = [];

  @override
  LiquidWorkspace connect(Map<String, String> device) {
    final bridge = super.connect(device);
    core.onHost(desk);
    if (known.isNotEmpty) {
      core.now(
        (bridge) => bridge.knowAgents(
          agents: BridgeKnownAgents(
            host: desk,
            hostName: 'This Mac',
            agents: [
              for (final name in known)
                BridgeNamedAgent(id: 'agent-$name', name: name),
            ],
          ),
        ),
      );
    }
    return bridge;
  }

  Future<void> writeName(WidgetTester tester, String prefix) async {
    session = SessionState(host);
    addTearDown(session.dispose);
    await show(tester, [TextPart(prefix)], session: session);
    await session.agents.load();
    await place(tester, 0, (para: 0, offset: prefix.length));
    await typeIn(tester, '@builder');
  }

  Future<void> open(WidgetTester tester, {bool away = false}) async {
    session = SessionState(away ? null : host);
    addTearDown(session.dispose);
    await showTickets(tester, session: session);
    if (!away) await session.agents.load();
    await openRow(tester, 't1');
    await openComments(tester);
  }

  Iterable<String> get startCalls => core.calls
      .map((call) => call.name)
      .where({'send_starts', 'accept_mention'}.contains);

  List<String> get sent => [
    for (final call in host.session.calls)
      if (call.startsWith('send ')) call,
  ];

  Future<void> say(WidgetTester tester, String text) async {
    await tester.enterText(_box, text);
    await tester.pump();
    await tester.sendKeyEvent(.escape);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }
}

Finder _asked(String agent) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith('asked agent-$agent '),
    _ => false,
  },
);

void main() {
  testWidgets('Paste from the menu edits the open Ask box', (tester) async {
    await _Asking().writeName(tester, 'Check ');
    await key(tester, .enter);
    await pasteInto(tester, _box, 'details', fromMenu: true);
    expect(
      tester.widget<TextField>(_box).controller!.text,
      contains('details'),
    );
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('an Ask draft survives choosing a day and clicking outside', (
    tester,
  ) async {
    await _Asking().writeName(tester, 'Check ');
    await key(tester, .enter);
    await tester.enterText(_box, '@builder due @choose');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Choose a day…'));
    expectOne(_box);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    final draft = tester.widget<TextField>(_box).controller!.text;
    expect(draft, startsWith('@builder due liquid://date/'));
    await tap(tester, find.text('Builder of exports').last);
    expectNone(_box);
    await tap(tester, find.text('Ask Builder of exports…'));
    expect(tester.widget<TextField>(_box).controller!.text, draft);
    await key(tester, .escape);
    expectNone(_box);
  });

  testWidgets('a comment opens the linked Block', (tester) async {
    final kit = _Asking();
    await kit.open(tester);
    final state = kit.workspace;
    final target = kit.tickets;
    await kit.openRow(tester, 't1');
    await openComments(tester);
    await kit.say(tester, '[Visit report](liquid://page/${kit.page}/$target)');
    await tap(tester, find.text('Visit report'));
    expect(state.open.value?.page, kit.page);
    expect(state.currentPage.value!.selected.value, kit.views.first.id);
  });

  testWidgets('a quoted Page follows its title and deletion', (tester) async {
    final kit = _Asking();
    await kit.writeName(tester, 'Check ');
    await key(tester, .enter);
    await key(tester, .escape);
    final state = kit.workspace;
    final area = state.open.value!.area;
    await state.apply(mutation(.createPage, area: area, text: 'Price list'));
    await state.readPages(area);
    final page = state
        .pages(area)
        .value
        .firstWhere((p) => p.title == 'Price list')
        .id;
    await typeIn(tester, ' @price li');
    await key(tester, .enter);
    await tap(tester, find.text('Builder of exports').last);
    await tap(tester, find.text('Ask Builder of exports…'));
    await tester.enterText(_box, '@builder check it');
    await chord(tester, .metaLeft, .enter);
    expect(find.text('“Check Builder of exports Price list”'), findsOneWidget);
    await state.apply(mutation(.renamePage, page: page, text: 'Costs'));
    await tester.pumpAndSettle();
    expect(find.text('“Check Builder of exports Costs”'), findsOneWidget);
    await state.apply(mutation(.deletePage, page: page));
    await tester.pumpAndSettle();
    expect(find.text('“Check Builder of exports deleted”'), findsOneWidget);
  });

  testWidgets('Undo leaves both comments sent from the same name', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.writeName(tester, 'Check with ');
    await key(tester, .enter);
    for (final task in ['one', 'two']) {
      if (task == 'two') {
        await tap(tester, find.text('Builder of exports').first);
        await tap(tester, find.text('Ask Builder of exports…'));
      }
      await tester.enterText(_box, '@builder $task');
      await chord(tester, .metaLeft, .enter);
    }
    await undo(tester);
    expect(kit.commentsOn(kit.page), hasLength(2));
    expect(kit.core.sectionsOf(kit.page).single.single, 'Check with ');
  });

  testWidgets('a matching Page cannot replace a task on send', (tester) async {
    final kit = _Asking();
    await kit.open(tester);
    final state = kit.workspace;
    await state.apply(
      mutation(
        .createPage,
        area: state.open.value!.area,
        text: 'Builder price list',
      ),
    );
    await tester.pumpAndSettle();
    const task = '@builder price list';
    await tester.enterText(_box, task);
    await tester.pumpAndSettle();
    await chord(tester, .metaLeft, .enter);
    expect(kit.sent, hasLength(1));
    expect(kit.commentsOn(kit.ticket).single.text, task);
  });

  testWidgets(
    'a restricted name warns before sending and a removed one stays readable',
    (tester) async {
      final kit = _Asking();
      await kit.writeName(tester, 'Ask ');
      kit.change(
        mutation(.setAgentRole, agent: 'agent-builder', role: canView),
      );
      await key(tester, .enter);
      expect(find.textContaining('its Role does not allow'), findsOneWidget);
      await tester.enterText(_box, '@builder do it');
      await chord(tester, .metaLeft, .enter);
      expect(kit.commentsOn(kit.page), isEmpty);
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '@builder き',
          selection: TextSelection.collapsed(offset: 10),
          composing: TextRange(start: 9, end: 10),
        ),
      );
      await key(tester, .escape);
      expect(_box, findsOneWidget);
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();
      expect(_box, findsNothing);
      kit.host.agentList = [
        agentOf('builder', title: 'New name', thread: 'home'),
      ];
      await kit.session.agents.load();
      await tester.pumpAndSettle();
      expect(find.text('New name'), findsWidgets);
      kit.host.agentList = [];
      await kit.session.agents.load();
      await tester.pumpAndSettle();
      await tap(tester, find.text('Builder of exports').last);
      expect(find.text('This agent was removed'), findsOneWidget);
      expect(find.text('Open Chat'), findsNothing);
      await tap(tester, find.text('Remove'));
      expect(kit.core.sectionsOf(kit.page).single.single, 'Ask ');
      expect(kit.sent, isEmpty);
    },
  );

  testWidgets('Undo in text removes just the name and Redo asks nobody', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.writeName(tester, '');
    await key(tester, .tab);
    await tester.enterText(_box, '@builder check it');
    await chord(tester, .metaLeft, .enter);
    expect(kit.commentsOn(kit.page).single.quote, isNull);
    await undo(tester);
    expect(
      kit.core.sectionsOf(kit.page).single.single,
      isNot(contains('\uFFFC')),
    );
    expect(kit.commentsOn(kit.page), hasLength(1));
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    expect(kit.core.sectionsOf(kit.page).single.single, '\uFFFC');
    expect(tester.widget<TextField>(_box).controller!.text, isEmpty);
    expect(kit.sent, hasLength(1));
    String? plain;
    pageClipboard((value) => plain = value.text);
    await place(tester, 0, (para: 0, offset: 1));
    await chord(tester, .metaLeft, .keyA);
    await chord(tester, .metaLeft, .keyC);
    expect(plain, 'Builder of exports');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a name pasted beside its copy is a name of its own', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.writeName(tester, 'Ask ');
    await key(tester, .enter);
    await key(tester, .escape);
    pageClipboard((_) {});
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 4), (para: 0, offset: 5));
    await chord(tester, .metaLeft, .keyC);
    editor.place((para: 0, offset: 5));
    await chord(tester, .metaLeft, .keyV);
    await tester.pumpAndSettle();
    final names = [
      for (final span in editor.model.paras.single.marks)
        if (span.mark.kind == .mention) agentName(span.mark.url!),
    ];
    expect(names.map((name) => name.id), ['agent-builder', 'agent-builder']);
    expect(names.map((name) => name.key).toSet(), hasLength(2));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a quoted task and the Page draft stay separate at 400 × 360', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.writeName(tester, 'Check ');
    await key(tester, .enter);
    await key(tester, .escape);
    await openComments(tester);
    await tester.enterText(_box, 'For the team');
    await tap(tester, find.text('Builder of exports').last);
    await tap(tester, find.text('Ask Builder of exports…'));
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    expect(_box.hitTestable(), findsOneWidget);
    expect(tester.getSemantics(_box).label, 'Comment to @builder');
    await tester.enterText(_box, '@builder first');
    await key(tester, .enter);
    expect(kit.sent, isEmpty);
    await key(tester, .escape);
    expect(tester.widget<TextField>(_box).controller!.text, 'For the team');
  });

  testWidgets('a name opens a draft and only the task names recipients', (
    tester,
  ) async {
    final kit = _Asking();
    const prefix = 'Check with @reviewer and ';
    await kit.writeName(tester, prefix);
    await tap(tester, find.text('Opens a comment'));
    expect(find.text('“${prefix}Builder of exports”'), findsOneWidget);
    TextField field() => tester.widget<TextField>(_box);
    expect(field().focusNode!.hasFocus, isTrue);
    expect(field().controller!.text, '@builder ');
    expect(field().controller!.selection.extentOffset, 9);
    await chord(tester, .metaLeft, .enter);
    expect(kit.commentsOn(kit.page), isEmpty);
    await tester.enterText(_box, '@builder check it');
    await key(tester, .escape);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(_box, findsNothing);
    expect(kit.sent, isEmpty);
    await typeIn(tester, ' today');
    expect(kit.core.sectionsOf(kit.page).single.single, '$prefix\uFFFC today');
    await tap(tester, find.text('Builder of exports').last);
    expect(find.text('Draft'), findsOneWidget);
    await tap(tester, find.text('Ask Builder of exports…'));
    expect(field().controller!.text, '@builder check it');
    await chord(tester, .controlLeft, .enter);
    expect(kit.commentsOn(kit.page).single.text, '@builder check it');
    expect(kit.sent, hasLength(1));
    expect(_asked('reviewer'), findsNothing);
    await undo(tester);
    expect(kit.commentsOn(kit.page), hasLength(1));
    expect(kit.core.sectionsOf(kit.page).single.single, '$prefix\uFFFC');
    await undo(tester);
    expect(kit.commentsOn(kit.page), hasLength(1));
    expect(
      kit.core.sectionsOf(kit.page).single.single,
      isNot(contains('\uFFFC')),
    );
    await kit.workspace.redo();
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    await tap(tester, find.text('“${prefix}Builder of exports today”'));
    await typeIn(tester, '!');
    expect(kit.core.sectionsOf(kit.page).single.single, '$prefix\uFFFC! today');
  });

  testWidgets(
    'a comment offers agents first and draws the chosen date and links',
    (tester) async {
      final kit = _Asking();
      await kit.open(tester);
      await tester.enterText(_box, '@');
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text('Agents')).dy,
        lessThan(tester.getTopLeft(find.text('Dates')).dy),
      );
      await tester.enterText(_box, 'See @Quotes are');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Quotes are lost').last);
      await tester.pumpAndSettle();
      final row = tester.widget<TextField>(_box).controller!.text;
      expect(row, contains('liquid://page/${kit.pageOf('t2')}'));
      await tester.enterText(_box, '${row}on @next Friday');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(.tab);
      await tester.pumpAndSettle();
      final date = tester.widget<TextField>(_box).controller!.text.trim();
      expect(date, contains('liquid://date/'));
      await kit.say(tester, '$date [report](https://example.org) @builder');
      expect(
        find.textContaining('liquid://date/', findRichText: true),
        findsNothing,
      );
      expect(find.textContaining('report', findRichText: true), findsWidgets);
      expect(kit.sent, hasLength(1));
    },
  );

  testWidgets('@ offers the named agents of this computer and starts the one '
      'the comment names', (tester) async {
    final kit = _Asking();
    await kit.open(tester);
    await tester.enterText(_box, '@');
    await tester.pumpAndSettle();
    final menu = find.byType(MentionMenu);
    expect(menu, findsOneWidget);
    expect(find.text('unnamed'), findsNothing);
    await tester.enterText(_box, '@bui');
    await tester.pumpAndSettle();
    expect(find.text('reviewer'), findsNothing);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(menu, findsNothing);
    final written = tester.widget<TextField>(_box).controller!;
    expect(written.text, '@builder ');

    await kit.say(tester, '@builder fix the export');
    expect(kit.commentsOn(kit.ticket).single.text, '@builder fix the export');
    expect(kit.sent, hasLength(1));
    expect(kit.startCalls, ['send_starts', 'accept_mention']);
    expect(_asked('builder'), findsOneWidget);
    expect(_asked('reviewer'), findsNothing);

    final id = kit.commentsOn(kit.ticket).single.id;
    await tester.tap(find.byKey(ValueKey('comment menu $id')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('edit comment')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.descendant(
        of: find.byKey(ValueKey('edit $id')),
        matching: find.byType(TextField),
      ),
      '@bui',
    );
    await tester.pumpAndSettle();
    expect(menu, findsNothing);

    await kit.say(tester, '@bulider fix the export');
    expect(kit.commentsOn(kit.ticket), hasLength(2));
  });

  testWidgets('a comment written while this computer’s agent host is away '
      'starts its agent once it is back', (tester) async {
    final kit = _Asking()..known = ['builder'];
    await kit.open(tester, away: true);
    await kit.say(tester, '@builder fix the export');
    await kit.session.addHost(null, kit.host);
    await tester.pumpAndSettle();
    expect(kit.sent, hasLength(1));
  });

  testWidgets(
    'a comment in any script asks the agent it names, also after a failed list, and the agents are kept for the next start',
    (tester) async {
      final kit = _Asking();
      await kit.open(tester);
      await kit.say(tester, 'जी@builder देखो');
      expect(kit.commentsOn(kit.ticket), hasLength(1));
      expect(kit.sent, isEmpty);
      for (final text in ['สวัสดี@builderช่วยแก้', '请@builder看']) {
        kit.host.session.calls.clear();
        await kit.say(tester, text);
        expect(kit.sent, hasLength(1), reason: text);
      }

      kit.host.session.calls.clear();
      kit.host.failures['agents'] = 'busy';
      await kit.session.agents.load();
      await tester.pumpAndSettle();
      expect(kit.session.agents.list.value, hasLength(3));
      await kit.say(tester, '@builder fix the export');
      expect(kit.sent, hasLength(1));

      kit.host.failures.remove('agents');
      List<String>? kept() => [
        ...?kit.core
            .now((bridge) => bridge.knownAgents())
            ?.agents
            .map((agent) => agent.name),
      ];
      expect(kept(), ['builder', 'reviewer']);
      kit.host.agentList = [agentOf('reviewer', thread: 'home-2')];
      await kit.session.agents.load();
      await tester.pumpAndSettle();
      expect(kept(), ['reviewer']);
    },
  );
}
