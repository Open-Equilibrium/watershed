import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_editor.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/format.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'fake_backend.dart';

Future<void> _pump(
  WidgetTester tester,
  FakeSession session,
  FilesController files, {
  ValueChanged<String>? onSaved,
  ValueChanged<String>? onError,
  bool local = true,
  HostBackend? localHost,
  ValueChanged<String>? onAddToChat,
  Widget? beside,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: Row(
          children: [
            SizedBox(
              width: 600,
              height: 600,
              child: FilesPanel(
                session: session,
                files: files,
                onSaved: onSaved ?? (_) {},
                onError: onError ?? (_) {},
                local: local,
                localHost: localHost,
                onAddToChat: onAddToChat,
              ),
            ),
            ?beside,
          ],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    ChatMarkdown.tasks = plainMarkdownTasks;
  });

  testWidgets(
    'the Files tab lists the top folder, opens a folder on a tap and shows '
    'the file tapped',
    (tester) async {
      final session = FakeSession()
        ..files.addAll({
          'README.md': '# Notes\n',
          'lib/main.dart': 'void main() {}\n',
        });
      final files = FilesController();
      await _pump(tester, session, files);
      expect(find.text('lib'), findsOneWidget);
      expect(find.text('README.md'), findsOneWidget);
      expect(find.text('main.dart'), findsNothing);

      await tester.tap(find.text('lib'));
      await tester.pumpAndSettle();
      expect(find.text('main.dart'), findsOneWidget);
      expect(session.calls, contains('list files lib'));

      await tester.tap(find.text('main.dart'));
      await tester.pumpAndSettle();
      expect(files.path, 'lib/main.dart');
      expect(session.calls, contains('read file lib/main.dart'));
      expect(find.textContaining('void main() {}'), findsOneWidget);
    },
  );

  testWidgets(
    'Save file writes the file to Downloads and reports where it went',
    (tester) async {
      final session = FakeSession()..files['README.md'] = '# Notes\n';
      final files = FilesController();
      String? saved;
      await _pump(tester, session, files, onSaved: (path) => saved = path);
      files.open('README.md');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save file'));
      await tester.pumpAndSettle();
      expect(session.calls, contains('save file README.md'));
      expect(saved, '/Downloads/README.md');
    },
  );

  test('a mention is added to the end of the composer after a space', () {
    expect(fileMention('lib/main.dart'), '@lib/main.dart');
    expect(withMention('', '@a.md'), '@a.md ');
    expect(withMention('Look at', '@a.md'), 'Look at @a.md ');
    expect(withMention('Look at ', '@a.md'), 'Look at @a.md ');
  });

  testWidgets(
    'a right-click on a file on this Mac opens, reveals, opens with an '
    'editor, copies and adds it to the chat',
    (tester) async {
      final session = FakeSession()
        ..files['README.md'] = '# Notes\n'
        ..editorList = const ['vscode', 'file-manager'];
      final copied = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String);
          }
          return null;
        },
      );
      final added = <String>[];
      await _pump(tester, session, FilesController(), onAddToChat: added.add);
      Future<void> menu(String entry) async {
        await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
        await tester.pumpAndSettle();
        await tester.tap(find.text(entry));
        await tester.pumpAndSettle();
      }

      await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      for (final entry in [
        'Open',
        'Reveal in Finder',
        'Open with',
        'Download',
        'Copy path',
        'Copy mention',
        'Add to chat',
      ]) {
        expect(find.text(entry), findsOneWidget, reason: entry);
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await menu('Open');
      await menu('Reveal in Finder');
      await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open with'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('VS Code'));
      await tester.pumpAndSettle();
      expect(session.calls.where((call) => call.startsWith('open path')), [
        'open path README.md file-manager',
        'open path README.md file-manager reveal',
        'open path README.md vscode',
      ]);
      await menu('Copy path');
      await menu('Copy mention');
      await menu('Add to chat');
      expect(copied, ['/work/acme/README.md', '@README.md']);
      expect(added, ['@README.md']);
      await menu('Download');
      expect(session.calls, contains('save file README.md'));
      await tester.tap(find.text('README.md'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Open file in preferred editor'));
      await tester.pumpAndSettle();
      expect(session.calls.last, 'open path README.md vscode');
    },
  );

  testWidgets('the menu reads the folder and editors of the thread shown', (
    tester,
  ) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    final remote = FakeSession()..files['README.md'] = '# Notes\n';
    final local = FakeSession(id: 'thread-2')
      ..files['README.md'] = '# Notes\n'
      ..editorList = const ['vscode']
      ..fileShellValue = const BridgeFileShell(
        folder: '/work/other',
        reveal: 'finder',
        remoteTargets: [],
      );
    final files = FilesController();
    await _pump(tester, remote, files, local: false);
    await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await _pump(tester, local, files);
    await tester.pumpAndSettle();
    await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(find.text('Open with'), findsOneWidget);
    await tester.tap(find.text('Copy path'));
    await tester.pumpAndSettle();
    expect(copied, ['/work/other/README.md']);
  });

  testWidgets('a thread on another host offers no Open, Reveal or Open with, '
      'and opens a file over SSH in this computer\'s editor', (tester) async {
    final opened = <String>[];
    runOpener = (program, arguments) async {
      opened.add(arguments.single);
      return ProcessResult(0, 0, '', '');
    };
    addTearDown(() => runOpener = Process.run);
    final session = FakeSession()
      ..files['My Notes.md'] = '# Notes\n'
      ..fileShellValue = const BridgeFileShell(
        folder: '/srv/acme',
        reveal: 'finder',
        remoteTargets: [
          BridgeRemoteOpenTarget(
            kind: 'tailscale',
            host: 'box',
            username: 'dev',
          ),
        ],
      );
    await _pump(
      tester,
      session,
      FilesController(),
      local: false,
      localHost: FakeAgentHost()..hostEditors = ['file-manager', 'cursor'],
    );
    await tester.tap(find.text('My Notes.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(find.text('Copy path'), findsOneWidget);
    expect(find.text('Open'), findsNothing);
    expect(find.text('Reveal in Finder'), findsNothing);
    expect(find.text('Open with'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await tester.tap(find.text('My Notes.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Open file in preferred editor'));
    await tester.pumpAndSettle();
    expect(opened, [
      'cursor://vscode-remote/ssh-remote+dev%40box/srv/acme/My%20Notes.md:1:1',
    ]);
    expect(
      session.calls.where((call) => call.startsWith('open path')),
      isEmpty,
    );
  });

  testWidgets('a file dragged from the tree carries its mention', (
    tester,
  ) async {
    final session = FakeSession()..files['README.md'] = '# Notes\n';
    String? dropped;
    await _pump(
      tester,
      session,
      FilesController(),
      beside: DragTarget<FileMention>(
        onAcceptWithDetails: (details) => dropped = details.data.text,
        builder: (context, _, _) =>
            const SizedBox(key: Key('drop'), width: 100, height: 100),
      ),
    );
    await tester.drag(
      find.text('README.md'),
      tester.getCenter(find.byKey(const Key('drop'))) -
          tester.getCenter(find.text('README.md')),
    );
    await tester.pumpAndSettle();
    expect(dropped, '@README.md');
  });

  testWidgets('files picked with Shift or Command drag as one set of '
      'mentions, and the pick clears after the drop', (tester) async {
    final session = FakeSession()
      ..files.addAll({'a.md': 'a', 'b.md': 'b', 'c.md': 'c', 'd.md': 'd'});
    final dropped = <String>[];
    await _pump(
      tester,
      session,
      FilesController(),
      beside: DragTarget<FileMention>(
        onAcceptWithDetails: (details) => dropped.add(details.data.text),
        builder: (context, _, _) =>
            const SizedBox(key: Key('drop'), width: 100, height: 100),
      ),
    );
    Future<void> pick(String name, LogicalKeyboardKey key) async {
      await tester.sendKeyDownEvent(key);
      await tester.tap(find.text(name));
      await tester.sendKeyUpEvent(key);
      await tester.pumpAndSettle();
    }

    Future<void> dragFrom(String name) async {
      await tester.drag(
        find.text(name),
        tester.getCenter(find.byKey(const Key('drop'))) -
            tester.getCenter(find.text(name)),
      );
      await tester.pumpAndSettle();
    }

    await tester.tap(find.text('a.md'));
    await tester.pumpAndSettle();
    await pick('c.md', LogicalKeyboardKey.shiftLeft);
    await pick('b.md', LogicalKeyboardKey.metaLeft);
    await dragFrom('c.md');
    await dragFrom('c.md');
    await dragFrom('d.md');
    expect(dropped, ['@a.md @c.md', '@c.md', '@d.md']);
  });

  testWidgets('a notebook shows its cells and saved outputs, 20 at a time', (
    tester,
  ) async {
    final cells = [
      {'cell_type': 'markdown', 'source': '# Analysis'},
      {
        'cell_type': 'code',
        'source': 'print(41 + 1)',
        'outputs': [
          {'output_type': 'stream', 'text': '42\n'},
        ],
      },
      for (var i = 0; i < 22; i++) {'cell_type': 'raw', 'source': 'raw $i'},
    ];
    final text = jsonEncode({
      'nbformat': 4,
      'metadata': {
        'kernelspec': {'language': 'python'},
      },
      'cells': cells,
    });
    final session = FakeSession()
      ..assets['analysis.ipynb'] = BridgeFileAsset(
        mimeType: 'application/x-ipynb+json',
        bytes: utf8.encode(text),
      );
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('analysis.ipynb');
    await tester.pumpAndSettle();
    expect(session.calls, contains('read asset analysis.ipynb'));
    expect(
      find.text('24 cells · python · ${formatBytes(utf8.encode(text).length)}'),
      findsOneWidget,
    );
    expect(
      find.text('Saved outputs only. Code is never executed.'),
      findsOneWidget,
    );
    expect(find.text('markdown · 1'), findsOneWidget);
    expect(find.text('python · 2'), findsOneWidget);
    expect(find.textContaining('42'), findsOneWidget);
    await tester.scrollUntilVisible(
      find.text('Show more cells (4 remaining)'),
      200,
      scrollable: find
          .descendant(
            of: find.byKey(const Key('notebook cells')),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await tester.tap(find.text('Show more cells (4 remaining)'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Show more cells'), findsNothing);
  });

  testWidgets(
    'typing in a code file saves it half a second after the last key, as '
    'T3 does',
    (tester) async {
      final session = FakeSession()
        ..files['lib/main.dart'] = 'void main() {}\n';
      final errors = <String>[];
      final files = FilesController();
      await _pump(tester, session, files, onError: errors.add);
      files.open('lib/main.dart');
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const Key('file editor')),
        'void main() { run(); }\n',
      );
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byKey(const Key('file unsaved')), findsOneWidget);
      expect(session.calls, isNot(contains('write file lib/main.dart')));
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(session.calls, contains('write file lib/main.dart'));
      expect(session.files['lib/main.dart'], 'void main() { run(); }\n');
      expect(find.byKey(const Key('file unsaved')), findsNothing);

      session.writeError = StateError('refused');
      await tester.enterText(find.byKey(const Key('file editor')), 'broken');
      await tester.pump(const Duration(milliseconds: 600));
      await tester.pumpAndSettle();
      expect(errors, ['Could not save file. Please try again.']);
      expect(find.byKey(const Key('file unsaved')), findsOneWidget);
    },
  );

  testWidgets('Markdown ticks a task where it is rendered and edits its '
      'source after Show markdown source', (tester) async {
    final session = FakeSession()
      ..files['todo.md'] = '# Plan\n\n- [ ] ship\n- [x] test\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('todo.md');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('file editor')), findsNothing);
    final slow = Completer<void>();
    session.gates['write'] = slow;
    await tester.tap(find.byKey(const ValueKey('task 0')));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('task 1')));
    await tester.pump();
    slow.complete();
    await tester.pumpAndSettle();
    expect(session.files['todo.md'], '# Plan\n\n- [x] ship\n- [ ] test\n');

    await tester.tap(find.byTooltip('Show markdown source'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('file editor')),
      '# Plan\n\n- [ ] ship\n',
    );
    await tester.tap(find.byTooltip('Show rendered markdown'));
    await tester.pumpAndSettle();
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n');
    expect(find.byKey(const ValueKey('task 0')), findsOneWidget);
    expect(find.text('test'), findsNothing);

    session.files['todo.md'] = '# Plan\n\n- [ ] ship\n- [ ] later\n';
    await tester.tap(find.byKey(const ValueKey('task 0')));
    await tester.pumpAndSettle();
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n- [ ] later\n');
    expect(find.text('later'), findsOneWidget);
  });

  testWidgets('opening another file saves the edit at once', (tester) async {
    final session = FakeSession()
      ..files.addAll({'a.dart': 'a\n', 'b.dart': 'b\n'});
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('a.dart');
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('file editor')), 'edited\n');
    files.open('b.dart');
    await tester.pumpAndSettle();
    final calls = session.calls;
    expect(
      calls.indexOf('write file a.dart'),
      lessThan(calls.lastIndexOf('read file b.dart')),
    );
    expect(session.files['a.dart'], 'edited\n');
  });

  testWidgets('every switch between edited files saves the edit first', (
    tester,
  ) async {
    final session = FakeSession()
      ..files.addAll({'a.dart': 'a\n', 'b.dart': 'b\n'});
    final files = FilesController();
    await _pump(tester, session, files);
    for (final (path, next) in [
      ('a.dart', 'b.dart'),
      ('b.dart', 'a.dart'),
      ('a.dart', 'b.dart'),
    ]) {
      files.open(path);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('file editor')), '$path!\n');
      files.open(next);
      await tester.pumpAndSettle();
      expect(session.files[path], '$path!\n', reason: path);
      expect(
        session.calls.lastIndexOf('write file $path'),
        lessThan(session.calls.lastIndexOf('read file $next')),
        reason: path,
      );
    }
  });

  testWidgets(
    'a file changed on disk since it was read is shown again, not overwritten',
    (tester) async {
      final session = FakeSession()..files['a.dart'] = 'a\n';
      final errors = <String>[];
      final files = FilesController();
      await _pump(tester, session, files, onError: errors.add);
      files.open('a.dart');
      await tester.pumpAndSettle();
      session.files['a.dart'] = 'agent\n';
      await tester.enterText(find.byKey(const Key('file editor')), 'mine\n');
      await tester.pump(const Duration(milliseconds: 600));
      await tester.pumpAndSettle();
      expect(session.calls, isNot(contains('write file a.dart')));
      expect(session.files['a.dart'], 'agent\n');
      expect(find.text('agent\n'), findsOneWidget);
      expect(find.byKey(const Key('file unsaved')), findsNothing);
      expect(errors, [
        'a.dart changed on disk, so it shows the new version. Your last '
            'edits were not saved.',
      ]);
    },
  );

  testWidgets('an edit made after the disk version is shown saves to disk', (
    tester,
  ) async {
    final session = FakeSession()..files['a.dart'] = 'a\n';
    final files = FilesController();
    await _pump(tester, session, files, onError: (_) {});
    files.open('a.dart');
    await tester.pumpAndSettle();
    session.files['a.dart'] = 'agent\n';
    await tester.enterText(find.byKey(const Key('file editor')), 'mine\n');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('file editor')), 'again\n');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pumpAndSettle();
    expect(session.files['a.dart'], 'again\n');
  });

  testWidgets('a save queued behind a slow save is not taken for a change on '
      'disk', (tester) async {
    final session = FakeSession()..files['a.dart'] = 'a\n';
    final errors = <String>[];
    final files = FilesController();
    await _pump(tester, session, files, onError: errors.add);
    files.open('a.dart');
    await tester.pumpAndSettle();
    final slow = Completer<void>();
    session.gates['write'] = slow;
    await tester.enterText(find.byKey(const Key('file editor')), 'A\n');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.enterText(find.byKey(const Key('file editor')), 'AB\n');
    await tester.pump(const Duration(milliseconds: 600));
    slow.complete();
    await tester.pumpAndSettle();
    expect(errors, isEmpty);
    expect(session.files['a.dart'], 'AB\n');
    expect(find.text('AB\n'), findsOneWidget);
  });

  testWidgets('opening the open file at a line scrolls the editor there', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['long.dart'] = [for (var i = 1; i <= 200; i++) 'line $i']
          .join('\n');
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('long.dart');
    await tester.pumpAndSettle();
    ScrollPosition position() => tester
        .state<ScrollableState>(
          find
              .descendant(
                of: find.byType(FileEditor),
                matching: find.byType(Scrollable),
              )
              .first,
        )
        .position;
    expect(position().pixels, 0);
    files.open('long.dart', line: 120);
    await tester.pumpAndSettle();
    expect(position().pixels, greaterThan(0));
  });

  testWidgets('a save queued behind one that found a change on disk is '
      'dropped too', (tester) async {
    final session = FakeSession()..files['a.dart'] = 'a\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('a.dart');
    await tester.pumpAndSettle();
    session.files['a.dart'] = 'agent\n';
    final slow = Completer<void>();
    session.gates['read'] = slow;
    await tester.enterText(find.byKey(const Key('file editor')), 'X\n');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.enterText(find.byKey(const Key('file editor')), 'XY\n');
    await tester.pump(const Duration(milliseconds: 600));
    slow.complete();
    await tester.pumpAndSettle();
    expect(session.calls, isNot(contains('write file a.dart')));
    expect(session.files['a.dart'], 'agent\n');
  });

  testWidgets('an edit pending when the thread changes is saved to its own '
      'thread', (tester) async {
    final first = FakeSession()..files['a.dart'] = 'a\n';
    final second = FakeSession(id: 'thread-2')..files['a.dart'] = 'a\n';
    final files = FilesController();
    await _pump(tester, first, files);
    files.open('a.dart');
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('file editor')), 'mine\n');
    await _pump(tester, second, files);
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pumpAndSettle();
    expect(first.files['a.dart'], 'mine\n');
    expect(second.calls, isNot(contains('write file a.dart')));
    expect(second.calls, contains('read file a.dart'));
  });

  testWidgets('a read-only or cut-off file cannot be edited', (tester) async {
    final session = FakeSession()
      ..files.addAll({'locked.txt': 'x\n', 'big.log': 'y\n'})
      ..readOnlyFiles.add('locked.txt')
      ..truncatedFiles.add('big.log');
    final files = FilesController();
    await _pump(tester, session, files);
    for (final path in ['locked.txt', 'big.log']) {
      files.open(path);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('file editor')), findsNothing, reason: path);
    }
  });

  testWidgets('an Office file says it has no preview yet and can be saved', (
    tester,
  ) async {
    final session = FakeSession()..files['report.docx'] = 'PK';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('report.docx');
    await tester.pumpAndSettle();
    expect(session.calls, isNot(contains('read file report.docx')));
    expect(find.text('No preview for this file'), findsOneWidget);
    expect(
      find.text('Save it to open in an app that supports docx files.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Save file'));
    await tester.pumpAndSettle();
    expect(session.calls, contains('save file report.docx'));
  });

  testWidgets('a PDF file is drawn page by page', (tester) async {
    final page = (await tester.runAsync(() {
      final drawn = Completer<ui.Image>();
      ui.decodeImageFromPixels(
        Uint8List.fromList(List.filled(4 * 4, 255)),
        2,
        2,
        ui.PixelFormat.rgba8888,
        drawn.complete,
      );
      return drawn.future;
    }))!;
    PdfPages.opener = (_) async => PdfPages(
      [const Size(595, 842), const Size(595, 842)],
      (index, width) async => page,
      () async {},
    );
    final session = FakeSession()
      ..assets['Rental.pdf'] = BridgeFileAsset(
        mimeType: 'application/pdf',
        bytes: Uint8List.fromList('%PDF-1.4'.codeUnits),
      );
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('Rental.pdf');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('file pdf page')), findsNWidgets(2));
  });
}
