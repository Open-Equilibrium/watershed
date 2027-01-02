import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/comment_draft.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/comments.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_kit.dart';
import 'core_library.dart';
import 'core_workspace.dart';
import 'fake_private_text.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';

void main() {
  late Directory dir;
  late Map<String, CoreWorkspace> opened;
  final loaded = <Workspaces>[];
  Map<String, Object?>? model;
  final told = <String>[];
  SettingsFile? sidebar;

  setUp(() async {
    CoreLibrary.instance;
    dir = await .systemTemp.createTemp('liquid-workspaces');
    opened = {};
    model = null;
    told.clear();
    sidebar = null;
  });
  tearDown(() async {
    for (final workspaces in loaded) {
      await workspaces.saved;
    }
    loaded.clear();
    await dir.delete(recursive: true);
  });

  SettingsFile file() =>
      SettingsFile(File('${dir.path}/workspaces.json'), told.add);

  Future<WorkspaceOpened> open(String path, bool create) async {
    await Directory(path).create();
    final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new)
      ..model = model;
    if (core.bridge.isDisposed) core.reopen();
    final state = WorkspaceState(
      core.bridge,
      layout: path.endsWith('/Workspace') ? sidebar : null,
    );
    state.open.value = await state.start();
    await pumpEventQueue();
    return (state: state, problem: null, unopened: null);
  }

  Future<WorkspaceOpened> openReplica(String path, bool create) async {
    final core = CoreLibrary.instance;
    if (create) {
      await Directory(path).create();
      final key = File('$path/replica.keyname');
      if (!await key.exists()) await key.writeAsString(newId());
    }
    try {
      final state = WorkspaceState(
        core.open(path, core.keychain, create: create),
      );
      state.open.value = await state.start();
      return (state: state, problem: null, unopened: null);
    } on BridgeUnopened catch (error) {
      return (state: null, problem: null, unopened: error);
    }
  }

  Future<void> close(WorkspaceState state) async {
    await state.dispose();
    state.workspace.dispose();
  }

  Future<Workspaces> load({PageDrafts? drafts}) async {
    final workspaces = await Workspaces.load(
      dir.path,
      drafts == null ? open : openReplica,
      file: file(),
      drafts: drafts,
    );
    loaded.add(workspaces);
    return workspaces;
  }

  test(
    'Show folder selects only the Trash folder and refuses a replacement link',
    () async {
      final folder = await Directory('${dir.path}/Trash-123-Workspace')
          .create();
      final spaces = await load();
      final run = SystemOpener.run;
      const channel = MethodChannel('liquid/window');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final shown = <Object?>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        shown.add(call.arguments);
        return true;
      });
      SystemOpener.run = (_, args) async {
        shown.add(args.last);
        return ProcessResult(0, 0, '', '');
      };
      addTearDown(() {
        SystemOpener.run = run;
        messenger.setMockMethodCallHandler(channel, null);
      });
      await spaces.showFolder(spaces.trashed.single);
      await folder.delete();
      await Link(folder.path).create(dir.parent.path);
      await expectLater(
        spaces.showFolder(spaces.trashed.single),
        throwsStateError,
      );
      expect(shown, [
        Platform.isWindows ? '/select,${folder.path}' : folder.path,
      ]);
    },
  );

  Future<void> replica(String name) async {
    final folder = await Directory('${dir.path}/$name').create();
    final core = CoreLibrary.instance;
    core.open(folder.path, core.keychain).dispose();
    await File('${folder.path}/replica.keyname').writeAsString(newId());
  }

  test(
    'a folder swap cannot give the open Workspace someone else’s drafts',
    () async {
      final texts = PrivateText(() async => FakePrivateText());
      await texts.load();
      for (final name in ['Workspace', 'second']) {
        final opened = await openReplica('${dir.path}/$name', true);
        final workspace = opened.state!.workspace;
        texts.pageDrafts.of(await workspace.localId())['page'] = CommentDraft(
          name,
        );
        await close(opened.state!);
      }
      final spaces = await Workspaces.load(
        dir.path,
        (path, create) async {
          final opened = await openReplica(path, create);
          await Directory(path).rename('${dir.path}/moved');
          await Directory('${dir.path}/second').rename(path);
          return opened;
        },
        file: file(),
        drafts: texts.pageDrafts,
      );
      loaded.add(spaces);
      expect(spaces.current!.commentDrafts['page']?.text, 'Workspace');
      await close(spaces.current!);
    },
  );

  Future<Workspaces> failedCreation({required bool first}) async {
    if (!first) await file().save({'list': []});
    var refuse = true;
    final spaces = await Workspaces.load(dir.path, (path, create) async {
      if (!refuse) return openReplica(path, create);
      refuse = false;
      await Directory(path).create();
      await File('$path/replica.creating').create();
      const error = BridgeUnopened(
        why: .other,
        text: 'locked',
        untouched: false,
      );
      return (state: null, problem: null, unopened: error);
    }, file: file());
    loaded.add(spaces);
    if (!first) await spaces.create('Trip');
    await spaces.saved;
    expect((await file().load())?['list'] ?? [], isEmpty);
    return spaces;
  }

  test('retry keeps the name of a replacement Workspace', () async {
    final spaces = await failedCreation(first: false);
    final path = '${dir.path}/${spaces.selected!.dir}';
    await Directory(path).rename('${dir.path}/unfinished');
    final replacement = (await openReplica(path, true)).state!;
    await replacement.renameWorkspace('Existing');
    await close(replacement);
    await spaces.tryAgain();
    await close(spaces.current!);
    final reopened = (await openReplica(path, false)).state!;
    expect((await reopened.read(query(.workspace))).text, 'Existing');
    await close(reopened);
  });

  test('retry never recreates a Workspace another window saved', () async {
    final spaces = await failedCreation(first: true);
    final other = await Workspaces.load(dir.path, openReplica, file: file());
    await other.saved;
    expect((await file().load())?['list'], hasLength(1));
    await close(other.current!);
    final folder = Directory('${dir.path}/Workspace');
    await folder.rename('${dir.path}/away');
    await spaces.tryAgain();
    expect(spaces.unopened?.why, BridgeUnopenedWhy.missing);
    expect(await folder.exists(), isFalse);
  });

  for (final first in [true, false]) {
    test(
      'a failed creation can be retried on ${first ? 'first launch' : 'New Workspace'}',
      () async {
        final spaces = await failedCreation(first: first);
        await spaces.tryAgain();
        await spaces.saved;
        expect(spaces.current, isNotNull);
        expect((await file().load())?['list'], hasLength(1));
        if (!first) expect(spaces.current!.named.value.name, 'Trip');
        await close(spaces.current!);
      },
    );
  }

  test(
    'a rename interrupted before saving the list never opens a replacement',
    () async {
      var spaces = await load();
      await spaces.saved;
      await close(spaces.current!);
      final live = '${dir.path}/Workspace';
      final gone = '${dir.path}/Trash-123-Workspace';
      await Directory(live).rename(gone);
      spaces = await load();
      expect(spaces.entries, isEmpty);
      expect(spaces.current, isNull);
      expect(spaces.trashed.single.dir, 'Trash-123-Workspace');
      await spaces.saved;
      await Directory(gone).rename(live);
      spaces = await load();
      expect(spaces.entries.single.dir, 'Workspace');
      expect(spaces.trashed, isEmpty);
      expect(spaces.current, isNotNull);
    },
  );

  test(
    'startup finishes a confirmed deletion after the last file went',
    () async {
      const gone = 'Trash-123-Workspace';
      final folder = await Directory('${dir.path}/$gone').create();
      await file().save({
        'list': [
          {'dir': gone, 'name': 'Trip', 'icon': ''},
        ],
      });
      final spaces = await load();
      await spaces.recover();
      expect(spaces.trashed, isEmpty);
      expect(spaces.entries, isEmpty);
      expect(await folder.exists(), isFalse);
    },
  );

  test(
    'a failed website deletion is retried before Trash disappears',
    () async {
      const gone = 'Trash-123-Workspace';
      const store = '6C697175-6964-7765-abcd-0123456789ab';
      final folder = await Directory('${dir.path}/$gone').create();
      await File('${folder.path}/replica.deleting').writeAsString('a' * 32);
      final id = (await LiquidWorkspace.deleteTrashedWorkspace(
        dir: folder.path,
        resume: true,
      ))!.workspace;
      await File('${folder.path}/replica.web').writeAsString('$id $store');
      await file().save({
        'list': [
          {'dir': gone, 'name': 'Trip', 'icon': ''},
        ],
      });
      final stored = FakePrivateText();
      final before = PrivateText(() async => stored);
      await before.load();
      before.pageDrafts.of(id)['page'] = CommentDraft('left');
      await before.pageDrafts.keep();
      final texts = PrivateText(() async => stored);
      final attempts = <Object?>[];
      const channel = MethodChannel('liquid/web');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method != 'remove') throw MissingPluginException();
        attempts.add(call.arguments);
        if (attempts.length == 1) throw PlatformException(code: 'busy');
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final first = await load();
      await first.recover();
      expect(first.trashed, hasLength(1));
      final spaces = await load(drafts: texts.pageDrafts);
      expect(attempts, hasLength(1));
      await Future.wait([spaces.recover(), spaces.recover()]);
      expect(spaces.trashed, isEmpty);
      expect(await folder.exists(), isFalse);
      expect(attempts, List.filled(2, {'store': store}));
      await texts.load();
      expect(texts.pageDrafts.of(id), isEmpty);
      expect(stored.files, isEmpty);
    },
  );

  test(
    'recovery waits for a successful read and keeps a reused folder’s drafts',
    () async {
      await replica('Workspace');
      final folder = await Directory('${dir.path}/Trash-123-Workspace')
          .create();
      await File('${folder.path}/replica.deleting').writeAsString('a' * 32);
      final id = (await LiquidWorkspace.deleteTrashedWorkspace(
        dir: folder.path,
        resume: true,
      ))!.workspace;
      await file().save({
        'list': [
          for (final name in ['Workspace', 'Trash-123-Workspace'])
            {'dir': name, 'name': name, 'icon': ''},
        ],
      });
      final store = FakePrivateText();
      final saved = utf8.encode(
        jsonEncode({
          'drafts': [
            [id, 'page', 'gone'],
            ['Workspace', 'page', 'keep me'],
          ],
        }),
      );
      store.files['page-comments'] = saved;
      store.failures['read page-comments'] = 'temporary';
      final gate = store.gates['read page-comments'] = Completer<void>();
      final first = await load(
        drafts: PrivateText(() async => store).pageDrafts,
      );
      final recovery = first.recover();
      expect(first.current, isNotNull);
      gate.complete();
      await recovery;
      expect(first.trashed, hasLength(1));
      expect(store.files['page-comments'], saved);
      await first.saved;
      await close(first.current!);
      store.failures.clear();
      final next = await load(
        drafts: PrivateText(() async => store).pageDrafts,
      );
      await next.recover();
      expect(next.trashed, isEmpty);
      expect(jsonDecode(utf8.decode(store.files['page-comments']!)), {
        'drafts': [
          ['Workspace', 'page', 'keep me'],
        ],
      });
      await next.saved;
      await close(next.current!);
      final after = PrivateText(() async => store);
      await after.load();
      final restarted = await load(drafts: after.pageDrafts);
      expect(restarted.current!.commentDrafts, isEmpty);
      await close(restarted.current!);
    },
  );

  test('every Workspace stays when their list cannot be read', () async {
    var workspaces = await load();
    await workspaces.create();
    await workspaces.current!.setWorkspaceIcon('🏡');
    await pumpEventQueue();
    await workspaces.saved;
    final made = workspaces.entries.last.dir;
    for (final name in ['Workspace', made, 'browser-artifacts']) {
      await replica(name);
    }
    await workspaces.switchTo(0);
    await workspaces.saved;
    await close(workspaces.current!);
    final list = File('${dir.path}/workspaces.json');
    await list.writeAsString('{"open":');

    workspaces = await load();
    expect(workspaces.entries.map((entry) => entry.dir), ['Workspace', made]);
    expect(told.single, startsWith('Could not read workspaces.json: '));
    await workspaces.switchTo(1);
    await workspaces.saved;
    expect(workspaces.entries.last.icon, '🏡');
    expect(await File('${list.path}.unread').readAsString(), '{"open":');
  });

  test('a Workspace another Liquid added stays in the saved list', () async {
    final workspaces = await load();
    await workspaces.create();
    await workspaces.saved;
    final list = file().file;
    final json = jsonDecode(await list.readAsString()) as Map<String, Object?>;
    final other = 'Workspace-${newId()}';
    (json['list']! as List<Object?>).add({
      'dir': other,
      'name': 'Elsewhere',
      'icon': '',
    });
    await list.writeAsString(jsonEncode(json));
    await workspaces.create();
    await workspaces.saved;
    final saved = await file().load();
    expect(
      [
        for (final entry in saved!['list']! as List<Object?>)
          (entry! as Map<String, Object?>)['dir'],
      ],
      unorderedEquals([
        for (final entry in workspaces.entries) entry.dir,
        other,
      ]),
    );
  });

  test('another Workspace rename survives restarting the switcher', () async {
    final first = await load();
    await first.create('Trip');
    await first.saved;
    final trip = first.selected!.dir;
    await first.switchTo(0);
    await first.saved;
    final other = await Workspaces.load(dir.path, (path, create) async {
      if (path.endsWith('/Workspace')) {
        return (state: null, problem: 'Already open', unopened: null);
      }
      return open(path, create);
    }, file: file());
    loaded.add(other);
    await other.switchTo(1);
    await other.current!.renameWorkspace('Holiday');
    await pumpEventQueue();
    await other.saved;
    Future<String> inSwitcher() async {
      final next = await Workspaces.load(
        dir.path,
        (_, _) async => (state: null, problem: 'Already open', unopened: null),
        file: file(),
      );
      loaded.add(next);
      return next.entries.singleWhere((entry) => entry.dir == trip).name;
    }

    expect(await inSwitcher(), 'Holiday');
    await first.current!.renameWorkspace('Home');
    await pumpEventQueue();
    await first.saved;
    expect(await inSwitcher(), 'Holiday');
  });

  test('a Workspace another Liquid deleted never comes back', () async {
    final workspaces = await load();
    await workspaces.create();
    await workspaces.create();
    await workspaces.saved;
    final [first, moved, open] = workspaces.entries;
    final gone = (dir: 'Trash-5-${moved.dir}', name: 'Trip', icon: '');
    final other = (dir: 'Workspace-${newId()}', name: 'Elsewhere', icon: '');
    Future<void> elsewhere(List<WorkspaceEntry> list) => file().save({
      'open': first.dir,
      'list': [
        for (final (:dir, :name, :icon) in list)
          {'dir': dir, 'name': name, 'icon': icon},
      ],
    });
    Future<Set<Object?>> listed() async => {
      for (final entry in (await file().load())!['list']! as List<Object?>)
        (entry! as Map<String, Object?>)['dir'],
    };

    await elsewhere([first, open, other, gone]);
    await workspaces.current!.renameWorkspace('Home');
    await pumpEventQueue();
    await workspaces.saved;
    final left = {first.dir, open.dir, other.dir};
    expect(await listed(), {...left, gone.dir});

    final opens = opened.length;
    await workspaces.switchTo(1);
    expect(opened, hasLength(opens));
    expect(workspaces.selected!.dir, open.dir);
    expect(workspaces.entries, isNot(contains(moved)));
    expect(workspaces.trashed, [gone]);
    expect(told, ['Another open Liquid deleted this Workspace.']);

    await workspaces.switchTo(0);
    await workspaces.saved;
    await elsewhere([first, open, other]);
    await workspaces.switchTo(1);
    await workspaces.saved;
    expect(await listed(), left);
  });

  for (final leaves in [true, false]) {
    test('${leaves ? 'leaving a Workspace' : 'trying again'} never opens one '
        'another Liquid purged', () async {
      final workspaces = await load();
      await workspaces.create();
      await workspaces.saved;
      final [purged, mine] = workspaces.entries;
      await close(workspaces.current!);
      Future<void> listed(List<WorkspaceEntry> list) => file().save({
        'open': leaves ? mine.dir : purged.dir,
        'list': [
          for (final entry in list) {'dir': entry.dir, 'name': '', 'icon': ''},
        ],
      });
      final core = CoreLibrary.instance;
      final paths = <String>[];
      Future<WorkspaceOpened> real(String path, bool _) async {
        paths.add(path.split('/').last);
        if (paths.last == purged.dir) {
          const missing = BridgeUnopened(
            why: .missing,
            text: 'replica.db',
            untouched: false,
          );
          return (state: null, problem: null, unopened: missing);
        }
        await Directory(path).create();
        final state = WorkspaceState(core.open(path, core.keychain));
        state.open.value = await state.start();
        await File('$path/replica.keyname').writeAsString(newId());
        return (state: state, problem: null, unopened: null);
      }

      await listed([purged, mine]);
      final spaces = await Workspaces.load(dir.path, real, file: file());
      loaded.add(spaces);
      expect(paths, [leaves ? mine.dir : purged.dir]);
      paths.clear();
      await listed([mine]);
      await (leaves ? spaces.moveToTrash(mine.dir) : spaces.tryAgain());
      await spaces.saved;
      expect(paths, leaves ? isEmpty : [mine.dir]);
      expect(spaces.selected?.dir, leaves ? null : mine.dir);
      expect(told, ['Another open Liquid deleted this Workspace.']);
    });
  }

  test('an unreadable list still exposes a missing replica', () async {
    final made = 'Workspace-${newId()}';
    await replica('Workspace');
    await replica(made);
    await File('${dir.path}/$made/replica.db').delete();
    await file().file.writeAsString('{');
    final restarted = await load();
    expect(restarted.entries.map((entry) => entry.dir), ['Workspace', made]);
    expect(await File('${dir.path}/$made/replica.db').exists(), isFalse);
  });

  test('a failed list save warns and restart finds the Workspace', () async {
    final workspaces = await load();
    await workspaces.create();
    await workspaces.saved;
    final previous = workspaces.entries;
    final list = file().file;
    final saved = await list.rename('${list.path}.old');
    await Directory(list.path).create();
    await workspaces.create();
    await workspaces.saved;
    expect(told, [startsWith('Could not save the list of Workspaces: ')]);
    final made = workspaces.entries.last.dir;
    await replica(made);
    await replica('Trash-123-Workspace-${newId()}');
    for (final marker in ['creating', 'deleting']) {
      final pending = 'Workspace-${newId()}';
      await replica(pending);
      await File('${dir.path}/$pending/replica.$marker').create();
    }
    await Directory('${dir.path}/Workspace-${newId()}').create();
    await Directory(list.path).delete();
    await saved.rename(list.path);
    final before = await list.readAsString();
    final restarted = await load();
    await restarted.saved;
    expect(restarted.at, 1);
    expect(restarted.entries, [...previous, (dir: made, name: '', icon: '')]);
    expect(await list.readAsString(), before);
  });

  for (final full in [false, true]) {
    test(
      'Leave without saving retries a failed draft, still full $full',
      () async {
        final store = FakePrivateText();
        final texts = PrivateText(() async => store);
        await texts.load();
        final spaces = await load(drafts: texts.pageDrafts);
        await spaces.create('Trip');
        final state = spaces.current!;
        state.commentDrafts[state.open.value!.page] = CommentDraft('Call Pat');
        void Function()? offer;
        state.notify = (_, text, {undo, open, openLabel, until}) {
          if (openLabel == leaveUnsavedLabel) offer = open;
        };
        store.failures['write'] = StateError('disk full');
        await spaces.switchTo(0);
        expect(spaces.current, state);
        state.commentDrafts.values.single.write('Call Jo');
        final first = offer;
        offer!();
        await spaces.switchTo(-1);
        expect(spaces.current, state);
        expect(offer, isNot(first));
        if (!full) store.failures.clear();
        offer!();
        await spaces.switchTo(-1);
        expect(spaces.at, 0);
        store.failures.clear();
        await spaces.switchTo(1);
        expect(spaces.current!.commentDrafts.values.single.text, 'Call Jo');
        await close(spaces.current!);
      },
    );
  }

  testWidgets('a late read preserves both unsent Page comments', (
    tester,
  ) async {
    final store = FakePrivateText();
    var locked = false;
    Future<Workspaces> restart() async {
      final texts = PrivateText(() async {
        if (locked) throw 'locked';
        return store;
      });
      await texts.load();
      return load(drafts: texts.pageDrafts);
    }

    var spaces = (await tester.runAsync(restart))!;
    Future<void> write(String text, {String initial = ''}) async {
      await pumpApp(
        tester,
        Scaffold(
          body: CommentBox(
            state: spaces.current!,
            draft: 'page',
            hint: 'Comment',
            send: 'Send',
            onSend: (_) async => false,
          ),
        ),
      );
      final field = find.byType(TextField);
      expect(textIn(tester, field).controller.text, initial);
      await typeInto(tester, field, text);
      await tester.pumpWidget(const SizedBox.shrink());
    }

    Future<Workspaces> reopen() async {
      await spaces.saved;
      await spaces.current!.drain();
      await close(spaces.current!);
      return restart();
    }

    await write('Call Pat');
    locked = true;
    spaces = (await tester.runAsync(reopen))!;
    expect(utf8.decode(store.files['page-comments']!), contains('Call Pat'));
    await write('Book train');
    locked = false;
    await tester.runAsync(spaces.create);
    expect(spaces.at, 1);
    await tester.runAsync(() => spaces.switchTo(0));
    spaces = (await tester.runAsync(reopen))!;
    final drafts = spaces.current!.commentDrafts.values
        .map((d) => d.text)
        .join();
    expect(drafts, contains('Book train'));
    expect(drafts, contains('Call Pat'));
    await write('', initial: 'Book train');
    spaces = (await tester.runAsync(reopen))!;
    await write('', initial: 'Call Pat');
    await tester.runAsync(() => close(spaces.current!));
  });

  testWidgets('comment drafts stay with their Workspace after a quit', (
    tester,
  ) async {
    final store = FakePrivateText();
    Future<Workspaces> restart() async {
      final texts = PrivateText(() async => store);
      await texts.load();
      return load(drafts: texts.pageDrafts);
    }

    var workspaces = (await tester.runAsync(restart))!;
    final field = find.byType(TextField);
    Future<void> check(String expected, [String? type]) async {
      await pumpApp(
        tester,
        Scaffold(
          body: CommentBox(
            state: workspaces.current!,
            draft: 'page',
            hint: 'Comment',
            send: 'Send',
            onSend: (_) async => false,
          ),
        ),
      );
      expect(textIn(tester, field).controller.text, expected);
      if (type != null) await typeInto(tester, field, type);
      await tester.pumpWidget(const SizedBox.shrink());
    }

    await check('', 'First');
    await tester.runAsync(workspaces.create);
    await check('', 'Second');
    await tester.runAsync(() => workspaces.switchTo(0));
    await check('First');
    await tester.runAsync(() => workspaces.switchTo(1));
    await check('Second');
    final second = workspaces.entries.last.dir;
    Future<void> quitAndStart([Future<void> Function()? meanwhile]) async {
      await tester.runAsync(() async {
        await workspaces.saved;
        await workspaces.current!.drain();
        await close(workspaces.current!);
        await meanwhile?.call();
        workspaces = await restart();
      });
    }

    await quitAndStart();
    await check('Second');
    await tester.runAsync(() => workspaces.switchTo(0));
    await check('First', '');
    await quitAndStart(() async {
      final folder = await Directory('${dir.path}/$second')
          .rename('${dir.path}/Trash-1-$second');
      await File('${folder.path}/replica.keyname')
          .rename('${folder.path}/replica.deleting');
      await File('${folder.path}/replica.db').delete();
    });
    await tester.runAsync(
      () => workspaces.deleteForGood(workspaces.trashed.single),
    );
    expect(store.files, isEmpty);
  });

  test('a saved sidebar collapse survives switching back and saving', () async {
    sidebar = SettingsFile(File('${dir.path}/sidebar.json'));
    final spaces = await load();
    spaces.current!.unfolded['area'] = {'parent'};
    spaces.current!.saveLayout();
    await spaces.create();
    await sidebar!.save({'unfolded': {}});
    await spaces.switchTo(0);
    spaces.current!.toggleFold('favorites');
    await spaces.switchTo(1);
    expect((await sidebar!.load())!['unfolded'], isEmpty);
  });

  test('switching opens the other, and a restart opens the last one', () async {
    var workspaces = await load();
    workspaces.current!.unfolded['area'] = {'parent'};
    await Future.wait([workspaces.create(), workspaces.create()]);
    expect(workspaces.current!.unfolded, isEmpty);
    expect(workspaces.entries, hasLength(2));
    await workspaces.current!.setWorkspaceIcon('🏡');
    await pumpEventQueue();
    await workspaces.switchTo(0);
    expect(workspaces.current?.workspace, opened['Workspace']!.bridge);
    expect(workspaces.current!.unfolded['area'], {'parent'});
    expect(opened[workspaces.entries[1].dir]!.bridge.isDisposed, isTrue);
    expect(workspaces.entries[1].icon, '🏡');
    await workspaces.switchTo(1);
    await workspaces.saved;
    workspaces = await load();
    expect(workspaces.at, 1);
    expect(workspaces.entries.map((entry) => (entry.name, entry.icon)), [
      ('', ''),
      (newWorkspaceName, '🏡'),
    ]);
  });

  test('leaving a Workspace ends the piece the model works on first', () async {
    model = modelAt(.ready);
    final workspaces = await load();
    await workspaces.create();
    await workspaces.switchTo(0);
    final core = opened['Workspace']!;
    final kit = CoreKit()
      ..core = core
      ..page = workspaces.current!.open.value!.page;
    await kit.add([
      TablePart([for (var at = 0; at < 2; at++) namedRow(at)]),
    ]);
    final automation = kit.automate(sorting(kit));
    final piece = core.holds['work_on_next'] = Completer();
    kit.fillEmpty(automation);
    await pumpEventQueue();
    expect(kit.called('work_on_next'), greaterThan(0));
    final before = core.bridge;
    final left = workspaces.switchTo(1);
    final back = workspaces.switchTo(0);
    await pumpEventQueue();
    expect(kit.called('close_model'), 1);
    expect(before.isDisposed, isFalse, reason: 'it waits for the piece');
    model = modelAt(.missing);
    core.holds.clear();
    piece.complete();
    await left;
    await back;
    expect(before.isDisposed, isTrue);
    expect(workspaces.current?.workspace, core.bridge);
    expect(kit.asks, hasLength(2), reason: 'nothing was filled in');
  });

  test(
    'an unsaved field stops a move to Trash before the folder changes',
    () async {
      final workspaces = await load();
      final state = workspaces.current!;
      state.finishing.addFitting(() => false);
      await workspaces.moveToTrash(workspaces.selected!.dir);
      expect(workspaces.current, state);
      expect(workspaces.trashed, isEmpty);
    },
  );

  test('a change refused on leaving keeps the Workspace open', () async {
    final workspaces = await load();
    await workspaces.create();
    final state = workspaces.current!;
    final core = opened[workspaces.entries.last.dir]!;
    (String, void Function())? offer;
    state.notify = (_, text, {undo, open, openLabel, until}) =>
        offer = (openLabel!, open!);
    core.refuseNext = 1;
    final left = workspaces.switchTo(0);
    state.renameWorkspace('Garden').ignore();
    await left;
    expect(workspaces.current, state);
    expect(offer!.$1, leaveUnsavedLabel);
    offer!.$2();
    await workspaces.switchTo(0);
    expect(workspaces.at, 0);
  });

  test('choosing no file keeps the Workspace missing', () async {
    final pick = SourcePlatform.pick;
    addTearDown(() => SourcePlatform.pick = pick);
    SourcePlatform.pick = ({bool multiple = false}) async => const [];
    const missing = BridgeUnopened(
      why: .missing,
      text: 'replica.db',
      untouched: false,
    );
    final workspaces = await Workspaces.load(
      dir.path,
      (_, _) async => (state: null, problem: null, unopened: missing),
    );
    await workspaces.chooseMissingFile();
    expect(workspaces.unopened, missing);
  });
}
