import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/server_config.dart';
import 'package:liquid/src/capabilities/server_editor.dart';
import 'package:liquid/src/capabilities/sidebar_row.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_host_fake.dart';
import 'capabilities_kit.dart';
import 'focus_kit.dart' show codeIn, enterCode, expectNone, expectOne, hoverTap;
import 'steps_kit.dart';

const _id = 'github.json';
const _pinned =
    '{\n  "command": "npx",\n  "args": ["-y", "@acme/github@1.4.2"],\n'
    '  "env": {"GITHUB_TOKEN": null}\n}';
final _slower = _pinned.replaceFirst('"env"', '"timeout": 30,\n  "env"');

final _target = find.byKey(const Key('server target'));
final _code = find.byKey(const Key('capability code'));

BridgeServerVersion _found({
  String current = '1.4.2',
  String? latest = '1.5.0',
  bool newer = true,
  int? releasedMs,
  int? checkedMs = 1,
  String? error,
}) => BridgeServerVersion(
  server: 'github',
  package: '@acme/github',
  current: current,
  latest: latest,
  newer: newer,
  releasedMs: releasedMs,
  checkedMs: checkedMs,
  error: error,
);

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await settle(tester);
}

void main() {
  final kit = ConnectedKit();

  Future<void> open(
    WidgetTester tester, {
    String text = githubJson,
    List<BridgeServerVersion> found = const [],
    void Function()? arrange,
    Size size = const Size(1400, 900),
  }) async {
    await kit.show(
      tester,
      size: size,
      arrange: (kit) {
        kit.core.setCode(_id, text);
        kit.links.versionsOn[null] = BridgeVersions(
          check: true,
          servers: found,
        );
        arrange?.call();
      },
    );
    await hoverTap(tester, inSidebar('github'));
    await settle(tester);
  }

  String saved() => kit.core.codeOf(_id);

  Future<void> type(WidgetTester tester, String line) async {
    await tester.enterText(_target, line);
    await tester.testTextInput.receiveAction(.done);
    await settle(tester);
  }

  Future<void> choose(WidgetTester tester, String item) async {
    await _tap(tester, moreActions);
    await _tap(tester, find.text(item));
  }

  testWidgets('an unanswered host makes set usage unknown', (tester) async {
    await open(tester, arrange: () => kit.links.following[build] = kit.mine);
    final threads = kit.connected.versions.threadsWith;
    kit.links.threadsOn[build] = {'hiring': 2};
    expect(await tester.runAsync(() => threads('hiring')), 2);
    kit.links.hosts[build]!.readSetsError = 'host busy';
    expect(await tester.runAsync(() => threads('hiring')), isNull);
  });

  testWidgets('an offline package update cannot change its replacement', (
    tester,
  ) async {
    await open(tester, text: _pinned, found: [_found()]);
    expectOne(find.text('Update'));
    kit.links.reach(null, online: false);
    await settle(tester);
    final replacement = _pinned.replaceFirst(
      '@acme/github@',
      '@acme/github-cli@',
    );
    kit.core.setCode(_id, replacement);
    await kit.connected.state.load();
    await settle(tester);
    expect(saved(), replacement);
    expectNone(find.text('Keep'));
    expectNone(find.text('Update'));
  });

  testWidgets('the update shown matches the command kept', (tester) async {
    final text = _pinned.replaceFirst('1.4.2"]', '1.4.2", "--api", "1.4.2"]');
    await open(tester, text: text, found: [_found()]);
    final preview = tester
        .widget<SelectableText>(find.byKey(const Key('server update')))
        .textSpan!
        .toPlainText();
    await _tap(tester, find.text('Keep'));
    expect(saved(), text.replaceFirst('1.4.2', '1.5.0'));
    expect(preview, ServerConfig.read(saved())!.line);
  });

  testWidgets('a command draft cannot become a URL', (tester) async {
    await open(tester, text: _pinned);
    await tester.enterText(_target, 'gh mcp');
    const remote = '{"url":"https://example.org/mcp"}';
    kit.core.setCode(_id, remote);
    await kit.connected.state.load();
    await settle(tester);
    expect(saved(), remote);
    await tester.testTextInput.receiveAction(.done);
    await settle(tester);
    expect(saved(), remote);
    await _tap(tester, inSidebar('budget-check'));
    await _tap(tester, inSidebar('github'));
    expect(tester.widget<TextField>(_target).controller!.text, 'gh mcp');
  });

  testWidgets('a server’s command is edited in a form that keeps every key it '
      'does not show, and only a finished line is saved', (tester) async {
    await open(tester, text: _slower);
    expect(
      tester.widget<TextField>(_target).controller!.text,
      'npx -y @acme/github@1.4.2',
    );
    expectOne(find.text('Set on This Mac'));
    expect(
      tester.getTopRight(find.text('Change…')).dx,
      moreOrLessEquals(
        tester.getTopRight(find.byKey(const Key('value GITHUB_TOKEN'))).dx,
        epsilon: 1,
      ),
    );

    await tester.enterText(_target, 'npx -y @acme/github@1.4.2 --read');
    await settle(tester);
    expect(saved(), _slower);
    await tester.testTextInput.receiveAction(.done);
    await settle(tester);
    expect(
      saved(),
      _slower
          .replaceFirst('1.4.2"]', '1.4.2", "--read-only"]')
          .replaceFirst('--read-only', '--read'),
    );
    expect(kit.links.hosts[null]!.blocks[github], saved());
  });

  testWidgets('a server switches between a command and an address, and an '
      'untouched switch changes nothing', (tester) async {
    await open(tester);
    await _tap(tester, find.text('URL'));
    expectTexts(['Headers', 'The server’s operator sets its version.']);
    await _tap(tester, find.text('Command'));
    expect(saved(), githubJson);
    expectOne(find.text('No fixed version'));

    await _tap(tester, find.text('URL'));
    await type(tester, 'https://mcp.example.com/');
    expect(jsonDecode(saved()), {'url': 'https://mcp.example.com/'});
    await _tap(tester, find.text('Add header…'));
    await tester.enterText(keyed('Name field'), 'Authorization');
    await tester.pump();
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Add'));
    expect(saved(), contains('"Authorization": null'));
    expectOne(find.text('No agent host has a value'));
  });

  testWidgets('a value is changed on the host with the command Liquid copies', (
    tester,
  ) async {
    await open(tester);
    await _tap(tester, find.text('Change…'));
    expectOne(find.text('Change GITHUB_TOKEN'));
    expectTextWith('meta config mcp set-env github GITHUB_TOKEN');
    await tester.sendKeyEvent(.escape);
    await settle(tester);
    expectNone(find.text('Change GITHUB_TOKEN'));
  });

  testWidgets('“Edit as JSON” opens the file, and “Edit as form” comes back', (
    tester,
  ) async {
    await open(tester);
    await choose(tester, 'Edit as JSON');
    expectNone(_target);
    expect(codeIn(tester, _code).text, startsWith('{"command":"gh"'));
    await choose(tester, 'Edit as form');
    expectOne(_target);
  });

  testWidgets('broken JSON opens as JSON with its error and stays there once '
      'it is right', (tester) async {
    await open(
      tester,
      text: '{"command":"gh" oops',
      size: const Size(700, 900),
    );
    expectNone(_target);
    expectOne(find.text('1 error'));
    await enterCode(tester, _code, githubJson);
    await settle(tester);
    expectNone(find.text('1 error'));
    expectOne(_code);
  });

  testWidgets('restoring the saved command withdraws the refused edit', (
    tester,
  ) async {
    await open(tester);
    String line() => tester.widget<TextField>(_target).controller!.text;
    final original = line();
    kit.core.failures['capabilities_set_code_text'] = 'locked';
    await type(tester, 'gh mcp');
    expect(saved(), githubJson);
    kit.core.failures.clear();
    await type(tester, original);
    await _tap(tester, inSidebar('budget-check'));
    await _tap(tester, inSidebar('github'));
    final shown = line();
    await _tap(tester, _target);
    FocusManager.instance.primaryFocus!.unfocus();
    await settle(tester);
    expect((shown, saved()), (original, githubJson));
    expect(await kit.connected.state.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a command that could not be saved stays typed, and ⏎ tries '
      'again', (tester) async {
    await open(tester);
    kit.core.failures['capabilities_set_code_text'] = 'the Workspace is locked';
    await type(tester, 'gh mcp');
    expect(saved(), githubJson);
    expect(tester.widget<TextField>(_target).controller!.text, 'gh mcp');
    expectOne(find.textContaining('Liquid did not save this MCP server'));

    kit.core.failures.clear();
    await type(tester, 'gh mcp');
    expect(jsonDecode(saved()), containsPair('args', ['mcp']));
  });

  group('the current version', () {
    const typed = '{"command": "npx", "args": ["-y", "@acme/github"]}';

    Future<void> start(WidgetTester tester, void Function() arrange) => open(
      tester,
      text: '{"command": ""}',
      arrange: () {
        kit.links.fixes[typed] = ['-y', '@acme/github@1.4.2'];
        arrange();
      },
    );

    testWidgets('goes into a new server’s first command', (tester) async {
      await start(tester, () {});
      await _tap(tester, find.text('1 error'));
      expect(tester.widget<TextField>(_target).focusNode!.hasFocus, isTrue);
      await type(tester, 'npx -y @acme/github');
      expect(kit.links.asked, [(null, typed)]);
      expect(
        saved(),
        '{"command": "npx", "args": ["-y", "@acme/github@1.4.2"]}',
      );
      expectOne(find.textContaining('Fixed at 1.4.2.'));

      await type(tester, 'npx -y @acme/github');
      expect(kit.links.asked, hasLength(1));
      expectOne(find.text('No fixed version'));
    });

    testWidgets('goes into a server first made for a URL', (tester) async {
      const seed = '{"url": "https://", "headers": {}}';
      const line = 'npx -y @acme/github';
      await open(
        tester,
        text: seed,
        arrange: () => kit.links.fixes[withCommand(seed, line)] = [
          '-y',
          '@acme/github@1.4.2',
        ],
      );
      await _tap(tester, find.text('Command'));
      await type(tester, line);
      expectOne(find.textContaining('Fixed at 1.4.2.'));
    });

    testWidgets('is asked of one host only, and stays open when that fails', (
      tester,
    ) async {
      await start(tester, () {
        kit.links.fixes.clear();
        kit.links.following[build] = kit.mine;
      });
      expect(kit.connected.sync.followers, [null, build]);
      await type(tester, 'npx -y @acme/github');
      expect(kit.links.asked, [(null, typed)]);
      expect(saved(), typed);
      expectOne(find.text('No fixed version'));
    });

    testWidgets('is dropped when the command changed meanwhile', (
      tester,
    ) async {
      final answer = Completer<void>();
      await start(tester, () => kit.links.stallFix = answer);
      await type(tester, 'npx -y @acme/github');
      expectOne(find.text('Finding the current version…'));
      await type(tester, 'npx -y @acme/other');
      final now = saved();
      answer.complete();
      await settle(tester);
      expect(saved(), now);
    });
  });

  group('a new version', () {
    final now = DateTime.now();
    final day = DateTime(now.year - 1, 9, 14);

    testWidgets('shows in the sidebar and on the page, and Keep changes only '
        'the version', (tester) async {
      await open(
        tester,
        text: _pinned,
        found: [_found(releasedMs: day.millisecondsSinceEpoch)],
      );
      expect(metaOf(tester), 'MCP server · 1 change to review');
      expectText(
        '1.4.2 → 1.5.0, released Sep 14, ${day.year}. Hosts stay on 1.4.2 '
        'until you keep it.',
      );
      expectTexts(['Update'], none: ['Couldn’t check']);
      expectOne(
        find.descendant(
          of: around(inSidebar('github'), find.byType(CapabilitySideRow)),
          matching: find.text('1'),
        ),
      );
      expectOne(find.bySemanticsLabel(RegExp('github, 1 change to review')));
      expect(kit.links.hosts[null]!.blocks[github], _pinned);

      await _tap(tester, find.text('Keep'));
      expect(saved(), _pinned.replaceFirst('1.4.2', '1.5.0'));
      expect(kit.links.hosts[null]!.blocks[github], saved());
      expectText(
        'Fixed at 1.5.0. This does not fix the packages it depends on.',
      );
      expect(metaOf(tester), startsWith('MCP server · edited'));
    });

    testWidgets('that is reverted is not proposed again', (tester) async {
      await open(tester, text: _pinned, found: [_found()]);
      await _tap(tester, find.text('Revert'));
      expectNone(find.text('Update'));
    });

    testWidgets('and a check that failed since show together', (tester) async {
      await open(
        tester,
        text: _pinned,
        found: [_found(error: 'The registry did not answer.')],
      );
      expectTexts(['Update', 'Last check failed']);
    });

    testWidgets('that is not newer or belongs to an earlier command is not '
        'offered', (tester) async {
      await open(
        tester,
        text: _pinned,
        found: [
          _found(latest: '1.4.0', newer: false),
          _found(current: '1.3.0', checkedMs: 5, error: 'old'),
        ],
      );
      expectNone(find.text('Update'));
      expectNone(find.text('Couldn’t check'));
    });

    testWidgets('that could not be looked up says so beside the version', (
      tester,
    ) async {
      await open(
        tester,
        text: _pinned,
        found: [_found(latest: null, newer: false, error: 'No answer.')],
      );
      expectOne(find.textContaining('Fixed at 1.4.2.'));
      expectOne(find.byTooltip('No answer.'));
    });
  });

  testWidgets(
    'the threads that use a set are counted on every connected host',
    (tester) async {
      await open(tester);
      final threads = kit.connected.versions.threadsWith;
      kit.links
        ..threadsOn[null] = {'hiring': 3}
        ..threadsOn[build] = {'hiring': 2};
      expect(await tester.runAsync(() => threads('hiring')), 3);
      expect(await tester.runAsync(() => threads('everyday')), 0);
      kit.links.up.clear();
      kit.connected.sync.edited();
      await settle(tester);
      expect(await tester.runAsync(() => threads('hiring')), isNull);
    },
  );

  test('a release names its year only when it is another one', () {
    final now = DateTime(2026, 12, 21);
    int at(int year) => DateTime(year, 7, 28).millisecondsSinceEpoch;
    expect(releasedOn(at(2026), now), 'Jul 28');
    expect(releasedOn(at(2025), now), 'Jul 28, 2025');
  });
}
