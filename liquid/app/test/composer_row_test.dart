import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/primary_action.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/start_page.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const smallestWindow = Size(1050, 640);

const _levels = [
  'none',
  'minimal',
  'low',
  'medium',
  'high',
  'xhigh',
  'max',
  'persistent',
];

const codexReasoning = BridgeModelOption(
  id: 'reasoningEffort',
  label: 'Reasoning',
  choices: _levels,
  labels: [
    'None',
    'Minimal',
    'Low',
    'Medium',
    'High',
    'Extra High',
    'Max',
    'persistent',
  ],
  default_: 'medium',
  current: 'medium',
);

const codexSpeed = BridgeModelOption(
  id: 'serviceTier',
  label: 'Service Tier',
  choices: ['default', 'priority', 'ultrafast'],
  labels: ['Standard', 'Fast', 'Ultrafast'],
  descriptions: ['', '1.5x speed', 'Fastest, at the highest usage'],
  default_: 'default',
  current: 'default',
);

BridgeModelOption toggleOf(String id, String label) => BridgeModelOption(
  id: id,
  label: label,
  choices: const [],
  labels: const [],
  toggle: true,
);

final claudeOptions = [
  const BridgeModelOption(
    id: 'effort',
    label: 'Reasoning',
    choices: ['low', 'medium', 'high', 'xhigh', 'max'],
    labels: ['Low', 'Medium', 'High', 'Extra High', 'Max'],
    default_: 'high',
  ),
  const BridgeModelOption(
    id: 'contextWindow',
    label: 'Context Window',
    choices: ['200k', '1m'],
    labels: ['200k', '1M'],
    default_: '200k',
  ),
  toggleOf('fastMode', 'Fast Mode'),
  toggleOf('ultracode', 'Ultracode'),
];

final severalOptions = [
  for (final (id, label) in const [
    ('profile', 'Execution profile for every delegated request'),
    ('sandbox', 'Sandbox'),
    ('verbosity', 'Verbosity'),
    ('approach', 'Approach'),
    ('mode', 'Mode'),
  ])
    BridgeModelOption(
      id: id,
      label: label,
      choices: const ['one', 'two'],
      labels: const [
        'Balanced for long running background work',
        'Thorough and careful',
      ],
      descriptions: const ['Keeps the usual pace.', 'Checks everything twice.'],
      default_: 'one',
    ),
  toggleOf('web', 'Search the web while it is working'),
  toggleOf('share', 'Share'),
];

BridgeProvider providerNamed(
  String instance,
  String name,
  List<BridgeModel> models, {
  bool available = true,
}) => BridgeProvider(
  instance: instance,
  driver: instance,
  name: name,
  available: available,
  models: models,
);

final codex = providerNamed('codex', 'Codex', const [
  BridgeModel(
    id: 'gpt-6-2-sol',
    name: 'GPT-6.2-Sol',
    shortName: '6.2 Sol',
    isNew: true,
    options: [codexReasoning, codexSpeed],
  ),
  BridgeModel(id: 'gpt-6-1', name: 'GPT-6.1', options: [codexReasoning]),
  BridgeModel(id: 'gpt-5', name: 'GPT-5', isLegacy: true, options: []),
]);

final claude = providerNamed('claudeAgent', 'Claude', [
  BridgeModel(
    id: 'claude-opus-5-5',
    name: 'Claude Opus 5.5',
    shortName: 'Opus 5.5',
    options: claudeOptions,
  ),
  const BridgeModel(
    id: 'claude-haiku-5-5',
    name: 'Claude Haiku 5.5',
    shortName: 'Haiku 5.5',
    options: [],
  ),
]);

final acp = providerNamed('acme', 'Acme', [
  BridgeModel(
    id: 'acme-1',
    name: 'Acme One',
    subProvider: 'Acme Cloud',
    options: severalOptions,
  ),
]);

final plain = providerNamed('pi', 'Pi', const [
  BridgeModel(id: 'pi-1', name: 'Pi One', options: []),
]);

final offline = providerNamed('cursor', 'Grok Build', const [
  BridgeModel(id: 'composer', name: 'Composer 2', options: []),
], available: false);

Finder get panel => find.byKey(const Key('model picker'));

Finder inPicker(Finder finder) => find.descendant(of: panel, matching: finder);

Finder level(String id) => find.byKey(Key('level $id'));

Finder option(String id) => find.byKey(Key('option $id'));

Finder segment(String label) => find.byKey(Key('segment $label'));

Finder modelRow(BridgeProvider provider, String id) =>
    find.byKey(Key('model ${provider.instance} $id'));

Finder get modelChip => find.descendant(
  of: find.byType(ComposerChips),
  matching: find.byWidgetPredicate(
    (widget) => widget is StartChip && widget.icon == LucideIcons.bot,
  ),
);

Finder get chatPermissions => find.byWidgetPredicate(
  (widget) => widget is PermissionsMenu && widget.group == null,
);

bool focusedOn(Finder finder) {
  final focus = FocusManager.instance.primaryFocus?.context;
  if (focus == null) return false;
  return find
      .descendant(of: finder, matching: find.byWidget(focus.widget))
      .evaluate()
      .isNotEmpty;
}

void expectNothingClipped(WidgetTester tester) {
  final bounds = tester.getRect(panel).inflate(0.5);
  final window = Offset.zero & tester.view.physicalSize;
  expect(window.contains(bounds.deflate(1).topLeft), isTrue);
  expect(window.contains(bounds.deflate(1).bottomRight), isTrue);
  for (final kind in [
    find.byType(InkWell),
    find.byType(Switch),
    find.byType(Text),
  ]) {
    for (final element in inPicker(kind).evaluate()) {
      final box = element.renderObject! as RenderBox;
      final rect = Rect.fromPoints(
        box.localToGlobal(Offset.zero),
        box.localToGlobal(box.size.bottomRight(Offset.zero)),
      );
      expect(rect.left, greaterThanOrEqualTo(bounds.left), reason: '$element');
      expect(rect.right, lessThanOrEqualTo(bounds.right), reason: '$element');
      final scrolls = Scrollable.maybeOf(element) != null;
      if (scrolls) continue;
      expect(rect.top, greaterThanOrEqualTo(bounds.top), reason: '$element');
      expect(rect.bottom, lessThanOrEqualTo(bounds.bottom), reason: '$element');
    }
  }
  for (final scroll in inPicker(find.byType(Scrollable)).evaluate().toList()) {
    final state = (scroll as StatefulElement).state as ScrollableState;
    if (state.context.findAncestorWidgetOfExactType<EditableText>() != null) {
      continue;
    }
    expect(state.axisDirection, AxisDirection.down);
  }
  expect(tester.takeException(), isNull);
}

void main() {
  late FakeAgentHost host;
  late SessionState state;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeProvider>? providers,
    List<BridgeModelFavorite> favorites = const [],
    List<BridgeTurn>? turns,
    BridgeModelChoice? choice,
    Size size = const Size(1600, 900),
    ChatSettingsController? chat,
  }) async {
    await tester.binding.setSurfaceSize(size);
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    chat ??= ChatSettingsController();
    host = FakeAgentHost()
      ..providerList = providers ?? [codex, claude, acp, plain, offline]
      ..favoriteList = favorites;
    state = SessionState(host, chatSettings: chat);
    await tester.pump();
    if (turns == null) {
      state.chooseStartRoot(acmeRoot);
      await state.loadStart();
    } else {
      host.session
        ..current = snapshotOf(
          transcript: [userMessage(1, 'Run it')],
          turns: turns,
        )
        ..turnList = turns
        ..chosen = choice ?? choiceOf('claude-opus-5-5')
        ..mode = BridgePermissions.fullAccess
        ..sessionTitle = 'Login work';
      await state.openThread('thread-1', root: acmeRoot);
    }
    await pumpApp(tester, AgentShell(state: state, chatSettings: chat));
  }

  Future<void> openPicker(WidgetTester tester) => tap(
    tester,
    find.descendant(
      of: find.byType(ComposerChips),
      matching: find.byTooltip('Model'),
    ),
  );

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('composer')), text);
    await tester.pumpAndSettle();
  }

  Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyEvent(key);
    await tester.pumpAndSettle();
  }

  BridgeTurn running(int number) =>
      turnOf(number, status: BridgeTurnStatus.running);

  SendButton sendButton(WidgetTester tester) =>
      tester.widget<SendButton>(find.byType(SendButton));

  List<String> sent() => [
    for (final call in host.session.calls)
      if (call.startsWith('send ') || call.startsWith('steer ')) call,
  ];

  group('the model picker', () {
    testWidgets('lists Codex’s levels in the Effort column, all eight, with '
        'its speed and the permissions in the footer', (tester) async {
      await show(tester, size: smallestWindow);
      await openPicker(tester);
      for (final id in _levels) {
        expectOne(level(id));
      }
      expectOne(
        find.descendant(
          of: level('persistent'),
          matching: find.text('Persistent'),
        ),
      );
      expectOne(
        find.descendant(
          of: level('medium'),
          matching: find.byIcon(LucideIcons.check),
        ),
      );
      for (final speed in ['Standard', 'Fast', 'Ultrafast']) {
        expectOne(segment(speed));
      }
      expectNothingClipped(tester);

      await tap(tester, level('high'));
      expectOne(
        find.descendant(of: level('medium'), matching: find.text('Default')),
      );
      await tap(tester, segment('Fast'));
      expect(state.thread.model.value?.optionIds, [
        'reasoningEffort',
        'serviceTier',
      ]);
      expect(state.thread.model.value?.values, ['high', 'priority']);
      expectOne(find.descendant(of: modelChip, matching: find.text('High')));
      expectOne(find.descendant(of: modelChip, matching: find.text('6.2 Sol')));
      expectOne(
        find.descendant(of: modelChip, matching: find.byIcon(LucideIcons.zap)),
      );
    });

    testWidgets('finds the levels by the role a provider gives an option it '
        'names itself', (tester) async {
      await show(
        tester,
        providers: [
          providerNamed('acme', 'Acme', const [
            BridgeModel(
              id: 'one',
              name: 'One',
              options: [
                BridgeModelOption(
                  id: 'depth',
                  label: 'Depth',
                  role: 'reasoning',
                  choices: ['shallow', 'deep'],
                  labels: ['shallow', 'deep'],
                  default_: 'deep',
                ),
              ],
            ),
          ]),
        ],
      );
      await openPicker(tester);
      expectOne(
        find.descendant(of: level('shallow'), matching: find.text('Shallow')),
      );
      expectOne(find.descendant(of: modelChip, matching: find.text('Deep')));
    });

    testWidgets('switches Claude’s fast mode and Ultracode in the footer and '
        'its context window in a row under the levels', (tester) async {
      await show(tester, providers: [claude], size: smallestWindow);
      await openPicker(tester);
      expectNothingClipped(tester);
      expect(
        tester.getTopLeft(option('contextWindow')).dy,
        greaterThan(tester.getBottomLeft(level('max')).dy),
      );
      await tap(tester, segment('Fast'));
      await tap(tester, segment('Ultracode'));
      await tap(tester, option('contextWindow'));
      await tap(tester, find.text('1M').last);
      expect(panel, findsOneWidget);
      final picked = state.thread.model.value!;
      expect(picked.optionIds, ['fastMode', 'ultracode', 'contextWindow']);
      expect(picked.values, ['true', 'true', '1m']);
      expect(picked.toggleIds, ['fastMode', 'ultracode']);
      expectOne(
        find.descendant(
          of: modelChip,
          matching: find.byIcon(LucideIcons.workflow),
        ),
      );
    });

    testWidgets('fits a provider’s many long options in the smallest window', (
      tester,
    ) async {
      await show(tester, providers: [acp], size: smallestWindow);
      await openPicker(tester);
      expectOne(find.text('Options'));
      expectNothingClipped(tester);

      await tester.ensureVisible(option('web'));
      await tap(tester, option('web'));
      expect(state.thread.model.value?.toggleIds, ['web']);
      await tester.ensureVisible(option('profile'));
      await tester.pumpAndSettle();
      await tap(tester, option('profile'));
      final menu = find.text('Checks everything twice.');
      expect(tester.getRect(menu).right, lessThan(smallestWindow.width));
      await tap(tester, menu);
      expect(state.thread.model.value?.values, ['true', 'two']);
      expectNothingClipped(tester);
    });

    testWidgets('says a model has no levels', (tester) async {
      await show(tester, providers: [plain], size: smallestWindow);
      await openPicker(tester);
      expectOne(find.text('No effort levels'));
      expectNothingClipped(tester);
    });

    testWidgets('keeps the permissions at the footer’s right edge, for mouse '
        'and keyboard', (tester) async {
      await show(tester, size: smallestWindow);
      await openPicker(tester);
      final permissions = inPicker(find.byKey(const Key('permissions')));
      final bounds = tester.getRect(panel);
      expect(tester.getRect(permissions).right, greaterThan(bounds.right - 24));
      expect(tester.getRect(permissions).right, lessThan(bounds.right));

      await tap(tester, permissions);
      await tap(tester, find.text('Supervised'));
      expect(state.thread.permissions.value, BridgePermissions.supervised);
      expectOne(panel);

      await tabTo(tester, permissions);
      await press(tester, LogicalKeyboardKey.enter);
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.enter);
      expect(state.thread.permissions.value, BridgePermissions.autoAcceptEdits);
      expectOne(panel);
    });

    testWidgets('reaches the levels from the search and moves between them by '
        'keyboard', (tester) async {
      await show(tester);
      await openPicker(tester);
      await press(tester, LogicalKeyboardKey.enter);
      expect(focusedOn(level('medium')), isTrue);
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.enter);
      expect(state.thread.model.value?.values, ['high']);
      await press(tester, LogicalKeyboardKey.keyP);
      expect(focusedOn(level('persistent')), isTrue);
      await press(tester, LogicalKeyboardKey.arrowLeft);
      expect(focusedOn(find.byKey(const Key('model search'))), isTrue);
      await press(tester, LogicalKeyboardKey.escape);
      expectNone(panel);
    });

    testWidgets('stays open on a new model and moves to its levels', (
      tester,
    ) async {
      await show(tester);
      await openPicker(tester);
      await tap(tester, find.byTooltip('Claude'));
      await tap(tester, modelRow(claude, 'claude-opus-5-5'));
      expectOne(panel);
      expect(state.thread.model.value?.model, 'claude-opus-5-5');
      expect(focusedOn(level('high')), isTrue);
      expectOne(
        find.descendant(
          of: modelRow(claude, 'claude-opus-5-5'),
          matching: find.byIcon(LucideIcons.check),
        ),
      );
    });

    testWidgets('opens on the favorites, hides older models behind Show more '
        'and finds them all by name or provider', (tester) async {
      await show(
        tester,
        favorites: const [
          BridgeModelFavorite(
            provider: 'claudeAgent',
            model: 'claude-haiku-5-5',
          ),
        ],
      );
      await openPicker(tester);
      expectOne(modelRow(claude, 'claude-haiku-5-5'));
      expectNone(modelRow(codex, 'gpt-6-1'));

      await tap(tester, find.byTooltip('Codex'));
      expectOne(inPicker(find.text('New')));
      expectNone(modelRow(codex, 'gpt-5'));
      await tap(tester, find.text('Show more'));
      expectOne(modelRow(codex, 'gpt-5'));

      await tester.enterText(find.byKey(const Key('model search')), 'gpt 5');
      await tester.pumpAndSettle();
      expectOne(modelRow(codex, 'gpt-5'));
      expectNone(modelRow(codex, 'gpt-6-1'));
      expectNone(find.byTooltip('Codex'));
      await tester.enterText(find.byKey(const Key('model search')), 'cloud');
      await tester.pumpAndSettle();
      expectOne(modelRow(acp, 'acme-1'));
    });
  });

  group('the composer row', () {
    testWidgets('leads with Attach and ends with the model, the permissions '
        'and Send, as T3’s does', (tester) async {
      await show(tester, turns: [turnOf(1)]);
      await state.thread.setPermissions(BridgePermissions.supervised);
      await tester.pumpAndSettle();
      final attach = tester.getRect(find.byTooltip('Attach files'));
      final model = tester.getRect(modelChip);
      final permissions = tester.getRect(chatPermissions);
      final send = tester.getRect(find.byType(SendButton));
      final card = tester.getRect(find.byType(InputCard));
      expect(attach.left - card.left, lessThan(24));
      expect(permissions.left - model.right, 2);
      expect(send.left - permissions.right, 8);
      expect(card.right - send.right, lessThan(16));
      expect(model.left - attach.right, greaterThan(100));
    });

    testWidgets('names the permissions under a new thread and in a thread only '
        'when they differ from the default', (tester) async {
      await show(tester, size: smallestWindow);
      final strip = find.descendant(
        of: find.byType(StartStrip),
        matching: find.byType(PermissionsMenu),
      );
      final chip = find.descendant(
        of: find.byType(ComposerChips),
        matching: find.byType(PermissionsMenu),
      );
      expectOne(find.descendant(of: strip, matching: find.text('Full access')));
      await tap(tester, strip);
      await tap(tester, find.text('Supervised'));
      expectOne(find.descendant(of: strip, matching: find.text('Supervised')));
      expectNone(chip);

      await show(tester, turns: [turnOf(1)]);
      expectNone(chip);
      expectNone(strip);
      await state.thread.setPermissions(BridgePermissions.supervised);
      await tester.pumpAndSettle();
      expectOne(chip);
    });

    testWidgets('keeps its picker inside the smallest window beside the '
        'permissions', (tester) async {
      await show(tester, turns: [turnOf(1)], size: smallestWindow);
      await state.thread.setPermissions(BridgePermissions.autoAcceptEdits);
      await tester.pumpAndSettle();
      await openPicker(tester);
      expectNothingClipped(tester);
      expect(
        tester.getRect(panel).bottom,
        lessThanOrEqualTo(tester.getRect(modelChip).top),
      );
    });
  });

  group('the primary button', () {
    testWidgets('is an arrow while nothing runs', (tester) async {
      await show(tester, turns: [turnOf(1)]);
      expect(sendButton(tester).icon, LucideIcons.arrowUp);
      expect(sendButton(tester).label, 'Submit message');
      expect(sendButton(tester).onPressed, isNull);
      expectNone(find.byType(StopButton));
    });

    testWidgets('is a round Stop while a turn runs and nothing is typed, and '
        'stops once', (tester) async {
      await show(tester, turns: [running(1)]);
      expectNone(find.byType(SendButton));
      expectNone(find.text('Stop generation'));
      expect(tester.getSize(find.byType(StopButton)), const Size(32, 32));
      expect(find.bySemanticsLabel('Stop generation'), findsOneWidget);
      expectOne(find.byTooltip('Interrupt (esc)'));

      await tester.tap(find.byType(StopButton));
      await tester.pump();
      expectOne(find.byTooltip('Stopping…'));
      await tester.tap(find.byType(StopButton));
      await tester.pump();
      expect(host.session.calls.where((call) => call == 'stop'), hasLength(1));

      await tester.pump(stopPendingLimit);
      expectOne(find.byTooltip('Interrupt (esc)'));
    });

    testWidgets('keeps Stop in place while it stops, and the action that '
        'follows ignores a repeated click', (tester) async {
      await show(tester, turns: [running(1)]);
      final at = tester.getCenter(find.byType(StopButton));
      await tester.tap(find.byType(StopButton));
      await tester.pump();
      await tester.enterText(find.byKey(const Key('composer')), 'Next');
      await tester.pump();
      expect(tester.getCenter(find.byType(StopButton)), at);
      expect(tester.getCenter(find.byType(SendButton)).dx, lessThan(at.dx));

      state.thread.turns.value = [turnOf(1)];
      state.thread.status.value = RunStatus.idle;
      await tester.pump();
      await tester.tapAt(at);
      await tester.pump();
      expect(sent(), isEmpty);

      await tester.pump(stopLandedGuard);
      await tester.tapAt(at);
      await tester.pumpAndSettle();
      expect(sent(), ['send Next']);
    });

    testWidgets('steers or queues by the follow-up setting, and ⌘ swaps the '
        'icon and the click', (tester) async {
      for (final (follow, plain, other, tooltip) in [
        (
          FollowUp.steer,
          (LucideIcons.cornerUpRight, 'Steer message', 'steer A'),
          (LucideIcons.listPlus, 'Queue message', 'send A'),
          'Click to steer, ⌘-click or ⌘⏎ to queue',
        ),
        (
          FollowUp.queue,
          (LucideIcons.listPlus, 'Queue message', 'send A'),
          (LucideIcons.cornerUpRight, 'Steer message', 'steer A'),
          'Click to queue, ⌘-click or ⌘⏎ to steer',
        ),
      ]) {
        await show(
          tester,
          turns: [running(1)],
          chat: ChatSettingsController(ChatSettings(followUp: follow)),
        );
        await type(tester, 'A');
        expect(sendButton(tester).icon, plain.$1);
        expect(sendButton(tester).label, plain.$2);
        expectOne(find.byTooltip(tooltip));

        await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
        await tester.pump();
        expect(sendButton(tester).icon, other.$1);
        expect(sendButton(tester).label, other.$2);
        await tester.tap(find.byType(SendButton));
        await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
        await tester.pumpAndSettle();
        expect(sent(), [other.$3]);

        await type(tester, 'A');
        expect(sendButton(tester).icon, plain.$1);
        await tap(tester, find.byType(SendButton));
        expect(sent(), [other.$3, plain.$3]);
        await tester.pumpWidget(const SizedBox());
      }
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('is a check while a queued message is edited', (tester) async {
      await show(
        tester,
        turns: [
          running(1),
          turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
        ],
      );
      await tap(tester, find.byTooltip('Edit in the composer'));
      expect(sendButton(tester).icon, LucideIcons.check);
      expect(sendButton(tester).label, 'Update queued message');
      expectNone(find.byType(StopButton));
    });

    testWidgets('spins while a message is on its way', (tester) async {
      await show(tester, turns: [turnOf(1)]);
      final sending = Completer<void>();
      host.session.gates['send'] = sending;
      await type(tester, 'Hello');
      await tester.tap(find.byType(SendButton));
      await tester.pump();
      expect(sendButton(tester).busy, isTrue);
      expect(sendButton(tester).disabledReason, 'Submitting message');
      sending.complete();
      await tester.pumpAndSettle();
      expect(sendButton(tester).busy, isFalse);
    });
  });
}
