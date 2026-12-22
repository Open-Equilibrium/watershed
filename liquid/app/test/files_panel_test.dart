import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_editor.dart';
import 'package:liquid/src/agent/file_breadcrumbs.dart';
import 'package:liquid/src/agent/file_find.dart';
import 'package:liquid/src/agent/file_selection.dart';
import 'package:liquid/src/agent/file_table.dart';
import 'package:liquid/src/agent/file_tree.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/media_page.dart';
import 'package:liquid/src/agent/sealed_page.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/review_comment_views.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';

Future<void> _pump(
  WidgetTester tester,
  FakeSession session,
  FilesController files, {
  ValueChanged<String>? onSaved,
  ValueChanged<String>? onError,
  bool local = true,
  HostBackend? localHost,
  ValueChanged<String>? onAddToChat,
  ValueNotifier<List<BridgeReviewComment>>? comments,
  FocusNode? contentFocus,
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
                comments: comments,
                contentFocus: contentFocus,
                project: 'acme',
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

ScrollPosition downIn(WidgetTester tester) => tester
    .stateList<ScrollableState>(
      find.descendant(
        of: find.byType(FileEditor),
        matching: find.byType(Scrollable),
      ),
    )
    .map((scrollable) => scrollable.position)
    .firstWhere((position) => position.axis == Axis.vertical);

Future<void> tapText(WidgetTester tester) => tester.tapAt(
  linesIn(tester, find.byKey(const Key('file editor'))).rectAt(0)!.center,
);

String shownIn(WidgetTester tester) =>
    codeIn(tester, find.byKey(const Key('file editor'))).text;

Future<void> edit(WidgetTester tester, String text) async {
  await enterCode(tester, find.byKey(const Key('file editor')), text);
  await tester.pump(const Duration(milliseconds: 600));
}

Future<void> rightClick(WidgetTester tester, Finder target) async {
  await tester.tap(target, buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

class _Reads extends FileFind {
  List<String> texts = const [];

  @override
  void read(List<String> texts) {
    this.texts = texts;
    super.read(texts);
  }
}

void main() {
  setUp(() {
    renderTable.value = true;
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
      expectOne(find.text('lib'));
      expectOne(find.text('README.md'));
      expectNone(find.text('main.dart'));

      await tap(tester, find.text('lib'));
      expectOne(find.text('main.dart'));
      expect(session.calls, contains('list files lib'));

      await tap(tester, find.text('main.dart'));
      expect(files.path, 'lib/main.dart');
      expect(session.calls, contains('read file lib/main.dart'));
      expect(shownIn(tester), contains('void main() {}'));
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
      await tap(tester, find.byTooltip('Save file'));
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
      final copied = recordClipboard(tester);
      final added = <String>[];
      await _pump(tester, session, FilesController(), onAddToChat: added.add);
      Future<void> menu(String entry) async {
        await rightClick(tester, find.text('README.md'));
        await tap(tester, find.text(entry));
      }

      await rightClick(tester, find.text('README.md'));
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
      await rightClick(tester, find.text('README.md'));
      await tap(tester, find.text('Open with'));
      await tap(tester, find.text('VS Code'));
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
      await tap(tester, find.text('README.md'));
      await tap(tester, find.byTooltip('Open file in preferred editor'));
      expect(session.calls.last, 'open path README.md vscode');
    },
  );

  testWidgets('the menu reads the folder and editors of the thread shown', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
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
    await rightClick(tester, find.text('README.md'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await _pump(tester, local, files);
    await tester.pumpAndSettle();
    await rightClick(tester, find.text('README.md'));
    expectOne(find.text('Open with'));
    await tap(tester, find.text('Copy path'));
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
    await rightClick(tester, find.text('My Notes.md'));
    expectOne(find.text('Copy path'));
    expectNone(find.text('Open'));
    expectNone(find.text('Reveal in Finder'));
    expectNone(find.text('Open with'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await tap(tester, find.text('My Notes.md'));
    await tap(tester, find.byTooltip('Open file in preferred editor'));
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

    await tap(tester, find.text('a.md'));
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
    expectOne(
      find.text('24 cells · python · ${formatBytes(utf8.encode(text).length)}'),
    );
    expectOne(find.text('Saved outputs only. Code is never executed.'));
    expectOne(find.text('markdown · 1'));
    expectOne(find.text('python · 2'));
    expectOne(find.textContaining('42'));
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
    await tester.ensureVisible(find.text('Show more cells (4 remaining)'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Show more cells (4 remaining)'));
    expectNone(find.textContaining('Show more cells'));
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
      await enterCode(
        tester,
        find.byKey(const Key('file editor')),
        'void main() { run(); }\n',
      );
      await tester.pump(const Duration(milliseconds: 400));
      expectOne(find.byKey(const Key('file unsaved')));
      expect(session.calls, isNot(contains('write file lib/main.dart')));
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(session.calls, contains('write file lib/main.dart'));
      expect(session.files['lib/main.dart'], 'void main() { run(); }\n');
      expectNone(find.byKey(const Key('file unsaved')));

      session.writeError = StateError('refused');
      await edit(tester, 'broken');
      await tester.pumpAndSettle();
      expect(errors, ['Could not save file. Please try again.']);
      expectOne(find.byKey(const Key('file unsaved')));
      expect(session.files['lib/main.dart'], 'void main() { run(); }\n');

      session.writeError = null;
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(session.files['lib/main.dart'], 'broken');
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
    expectNone(find.byKey(const Key('file editor')));
    final slow = Completer<void>();
    session.gates['write'] = slow;
    await tester.tap(find.byKey(const ValueKey('task 0')));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('task 1')));
    await tester.pump();
    slow.complete();
    await tester.pumpAndSettle();
    expect(session.files['todo.md'], '# Plan\n\n- [x] ship\n- [ ] test\n');

    await tap(tester, find.byTooltip('Show markdown source'));
    await enterCode(
      tester,
      find.byKey(const Key('file editor')),
      '# Plan\n\n- [ ] ship\n',
    );
    await tap(tester, find.byTooltip('Show rendered markdown'));
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n');
    expectOne(find.byKey(const ValueKey('task 0')));
    expectNone(find.text('test'));

    session.files['todo.md'] = '# Plan\n\n- [ ] ship\n- [ ] later\n';
    await tap(tester, find.byKey(const ValueKey('task 0')));
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n- [ ] later\n');
    expectOne(find.text('later'));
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
      await enterCode(tester, find.byKey(const Key('file editor')), '$path!\n');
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

  testWidgets('a file changed on disk since it was read is shown again, not '
      'overwritten, and an edit made after that saves to disk', (tester) async {
    final session = FakeSession()..files['a.dart'] = 'a\n';
    final errors = <String>[];
    final files = FilesController();
    await _pump(tester, session, files, onError: errors.add);
    files.open('a.dart');
    await tester.pumpAndSettle();
    session.files['a.dart'] = 'agent\n';
    await edit(tester, 'mine\n');
    await tester.pumpAndSettle();
    expect(session.calls, isNot(contains('write file a.dart')));
    expect(session.files['a.dart'], 'agent\n');
    expect(shownIn(tester), 'agent\n');
    expectNone(find.byKey(const Key('file unsaved')));
    expect(errors, [
      'a.dart changed on disk, so it shows the new version. Your last '
          'edits were not saved.',
    ]);
    await edit(tester, 'again\n');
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
    await edit(tester, 'A\n');
    await edit(tester, 'AB\n');
    slow.complete();
    await tester.pumpAndSettle();
    expect(errors, isEmpty);
    expect(session.files['a.dart'], 'AB\n');
    expect(shownIn(tester), 'AB\n');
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
    expect(downIn(tester).pixels, 0);
    files.open('long.dart', line: 120);
    await tester.pumpAndSettle();
    expect(downIn(tester).pixels, greaterThan(0));
  });

  testWidgets('with larger text a file opens at the line asked for, and its '
      'rows are as tall as their text', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final text = [for (var i = 1; i <= 200; i++) 'line $i'].join('\n');
    for (final readOnly in [false, true]) {
      final session = FakeSession()..files['long.dart'] = text;
      if (readOnly) session.readOnlyFiles.add('long.dart');
      final files = FilesController();
      await _pump(tester, session, files);
      files.open('long.dart', line: 120);
      await tester.pumpAndSettle();
      final position = tester
          .stateList<ScrollableState>(
            find.descendant(
              of: find.byType(FilesPanel),
              matching: find.byType(Scrollable),
            ),
          )
          .map((scrollable) => scrollable.position)
          .firstWhere(
            (position) =>
                position.axis == Axis.vertical && position.maxScrollExtent > 0,
          );
      final row = 2 * WsMetrics.lhMono;
      expect(position.pixels, moreOrLessEquals(119 * row, epsilon: 1));
      expect(
        position.maxScrollExtent + position.viewportDimension,
        greaterThanOrEqualTo(200 * row),
      );
    }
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
    await edit(tester, 'X\n');
    await edit(tester, 'XY\n');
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
    await enterCode(tester, find.byKey(const Key('file editor')), 'mine\n');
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
    expectOne(find.text('No preview for this file'));
    expectOne(find.text('Save it to open in an app that supports docx files.'));
    await tap(tester, find.text('Save file'));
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

  testWidgets('the path leads to every folder and lists what is in one', (
    tester,
  ) async {
    final session = FakeSession()
      ..files.addAll({
        'lib/src/a.dart': 'a\n',
        'lib/src/b.dart': 'b\n',
        'lib/main.dart': 'main\n',
      });
    final files = FilesController()..open('lib/src/a.dart');
    await _pump(tester, session, files);

    await tap(tester, find.bySemanticsLabel('Browse lib'));
    final menu = find.byType(Menu);
    Finder row(String text) =>
        find.descendant(of: menu, matching: find.text(text));
    expectOne(row('main.dart'));
    await tap(tester, row('src'));
    expectOne(row('Back to lib'));
    await tap(tester, row('b.dart'));
    expect(files.path, 'lib/src/b.dart');

    await tap(
      tester,
      find.descendant(
        of: find.byType(FileBreadcrumbs),
        matching: find.text('lib'),
      ),
    );
    expect(files.path, isNull);
    expectOne(find.text('main.dart'));
  });

  testWidgets('every folder opens and closes at once', (tester) async {
    final session = FakeSession()
      ..files.addAll({'a/b/deep.txt': '1', 'c/flat.txt': '2'});
    await _pump(tester, session, FilesController());
    await tap(tester, find.byTooltip('Expand all folders'));
    expectOne(find.text('deep.txt'));
    expectOne(find.text('flat.txt'));
    await tap(tester, find.byTooltip('Collapse all folders'));
    expectNone(find.text('b'));

    session.files['new.txt'] = '3';
    await tap(tester, find.byTooltip('Refresh workspace files'));
    expectOne(find.text('new.txt'));
  });

  testWidgets('a file copies whole and wraps its long lines on demand', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    final session = FakeSession()
      ..files['notes.txt'] = '${'word ' * 80}\nsecond\n';
    await _pump(tester, session, FilesController()..open('notes.txt'));
    await tap(tester, find.byTooltip('Copy contents'));
    expect(copied, [session.files['notes.txt']]);
    expectOne(find.byTooltip('Copied'));
    await tester.pump(const Duration(seconds: 3));
    expectOne(find.byTooltip('Copy contents'));

    final editor = find.byKey(const Key('file editor'));
    Rect first() => linesIn(tester, editor).rectOfLines(0, 0);
    double second() => tester
        .getTopLeft(
          find.descendant(
            of: find.byType(FileEditor),
            matching: find.text('2'),
          ),
        )
        .dy;
    final flat = first();
    expect(flat.height, WsMetrics.lhMono);
    final flatSecond = second();
    await tap(tester, find.byTooltip('Enable word wrap'));
    expect(first().height, greaterThan(flat.height));
    expect(second() - flatSecond, first().height - flat.height);
    expect(first().width, lessThanOrEqualTo(tester.getSize(editor).width));
  });

  testWidgets('Copy contents copies the text as edited, before and after it is '
      'saved', (tester) async {
    final copied = recordClipboard(tester);
    final session = FakeSession()..files['a.dart'] = 'a\n';
    await _pump(tester, session, FilesController()..open('a.dart'));
    await enterCode(tester, find.byKey(const Key('file editor')), 'b\n');
    await tester.pump();
    await tap(tester, find.byTooltip('Copy contents'));
    await tester.pump(const Duration(seconds: 2));
    expect(session.files['a.dart'], 'b\n');
    await tap(tester, find.byTooltip('Copy contents'));
    expect(copied, ['b\n', 'b\n']);
    await tester.pump(const Duration(seconds: 2));
  });

  testWidgets('Find in file steps through the matches of code and of rendered '
      'Markdown', (tester) async {
    final session = FakeSession()
      ..files.addAll({
        'a.txt': [
          for (var line = 0; line < 300; line++)
            line % 100 == 0 ? 'Needle' : 'hay',
        ].join('\n'),
        'b.md': 'one needle\n\ntwo needles\n',
      });
    final focus = FocusNode();
    addTearDown(focus.dispose);
    final files = FilesController()..open('a.txt');
    await _pump(tester, session, files, contentFocus: focus);
    Future<void> openFind() async {
      focus.requestFocus();
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
    }

    final field = find.byKey(const Key('document find field'));
    await openFind();
    await tester.enterText(field, 'needle');
    await tester.pumpAndSettle();
    expectOne(find.text('1/3'));
    final view = downIn(tester);
    expect(view.pixels, 0);
    await tap(tester, find.byTooltip('Next match'));
    expectOne(find.text('2/3'));
    expect(view.pixels, greaterThan(0));
    await tap(tester, find.byTooltip('Previous match'));
    await tap(tester, find.byTooltip('Previous match'));
    expectOne(find.text('3/3'));
    await tap(tester, find.byTooltip('Close find'));
    expectNone(field);

    files.open('b.md');
    await tester.pumpAndSettle();
    await openFind();
    await tester.enterText(field, 'needle');
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    await tester.enterText(field, 'absent');
    await tester.pumpAndSettle();
    expectOne(find.text('0/0'));
  });

  testWidgets('a CSV file shows as a table with its source one press away', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['sales.csv'] = 'City,Sold\nLinz,1204\n"Graz, West",7\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('sales.csv');
    await tester.pumpAndSettle();
    expectOne(find.text('2 rows · 2 columns'));
    expectOne(find.text('City'));
    expectOne(find.text('Graz, West'));
    expectNone(find.byType(FileEditor));
    expectNone(find.byTooltip('Enable word wrap'));

    await tap(tester, find.byTooltip('Show source'));
    await edit(tester, 'City,Sold\nWien,3\n');
    expect(session.files['sales.csv'], 'City,Sold\nWien,3\n');
    await tap(tester, find.byTooltip('Show table'));
    expectOne(find.text('Wien'));
    expectOne(find.text('1 row · 2 columns'));

    files.open('sales.csv', line: 2);
    await tester.pumpAndSettle();
    expectOne(find.byType(FileEditor));
    await tap(tester, find.byTooltip('Show table'));
    expectOne(find.text('1 row · 2 columns'));
  });

  testWidgets('Find in file steps through the cells of a long table', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['log.tsv'] = [
        'Id\tEvent',
        for (var row = 1; row <= 400; row++)
          row.isOdd ? '$row' : '$row\t${row % 200 == 0 ? 'needle' : 'hay'}',
      ].join('\n');
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await _pump(
      tester,
      session,
      FilesController()..open('log.tsv'),
      contentFocus: focus,
    );
    expectOne(find.text('400 rows · 2 columns'));
    expectNone(find.text('needle'));
    focus.requestFocus();
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'needle',
    );
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    final cell = find.descendant(
      of: find.byKey(const Key('table rows')),
      matching: find.text('needle'),
    );
    expectOne(cell);
    await tap(tester, find.byTooltip('Next match'));
    expectOne(cell);
    expectOne(find.text('Event'));
  });

  testWidgets('a table finds only in the cells its rows have', (tester) async {
    final reads = _Reads();
    addTearDown(reads.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: FileTable(
            name: 'a.csv',
            text: 'a,b,c\n1\n2,x\n',
            delimiter: ',',
            find: reads,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(reads.texts, ['a', 'b', 'c', '1', '2', 'x']);
  });

  group('a media file', () {
    late List<({String document, String label, VoidCallback fail})> pages;
    setUp(() {
      pages = [];
      final view = SealedPage.view;
      SealedPage.view = (document, label, onFailure) {
        pages.add((document: document, label: label, fail: onFailure));
        return const SizedBox.expand();
      };
      addTearDown(() => SealedPage.view = view);
    });

    Future<FakeSession> show(
      WidgetTester tester,
      String path, [
      Uint8List? bytes,
    ]) async {
      final session = FakeSession()
        ..assets[path] = BridgeFileAsset(
          mimeType: 'application/octet-stream',
          bytes: bytes ?? utf8.encode('tone'),
        );
      await _pump(tester, session, FilesController()..open(path));
      expect(session.calls, contains('read asset $path'));
      return session;
    }

    testWidgets('plays in a page that reaches nothing else', (tester) async {
      for (final (path, player, type) in [
        ('out/clip.MP4', '<video controls', 'video/mp4'),
        ('out/tone.aiff', '<audio controls', 'audio/aiff'),
      ]) {
        await show(tester, path);
        final page = pages.last;
        expect(page.label, path);
        expect(page.document, contains(player));
        expect(
          page.document,
          contains('data:$type;base64,${base64Encode(utf8.encode('tone'))}'),
        );
        expect(page.document, contains("default-src 'none'; media-src data:;"));
        expect(page.document, isNot(contains('://')));
      }
    });

    testWidgets('that cannot be played says so', (tester) async {
      await show(tester, 'tone.opus');
      pages.last.fail();
      await tester.pumpAndSettle();
      expectOne(find.text('Unable to load audio.'));
    });

    testWidgets('that is a font shows its letters up to 10 MB', (tester) async {
      await show(tester, 'Inter.woff2');
      expect(pages.last.document, contains('Font preview'));
      expect(pages.last.document, contains('data:font/woff2;base64,'));
      expect(pages.last.document, isNot(contains('<script')));
      pages.clear();
      await show(tester, 'Huge.ttf', Uint8List(maxFontBytes + 1));
      expect(pages, isEmpty);
      expectOne(find.text('Font previews are limited to 10 MB.'));
    });
  });

  testWidgets('selected lines are quoted or commented to the chat', (
    tester,
  ) async {
    final comments = ValueNotifier<List<BridgeReviewComment>>([]);
    addTearDown(comments.dispose);
    final session = FakeSession()..files['a.dart'] = 'one\ntwo\nthree\nfour\n';
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart'),
      comments: comments,
    );
    final editor = find.byKey(const Key('file editor'));
    Future<void> select(int from, int to) async {
      await tapText(tester);
      final text = codeIn(tester, editor);
      text.selection = TextSelection(baseOffset: from, extentOffset: to);
      await tester.pumpAndSettle();
    }

    expectNone(find.text('Quote'));
    await select(4, 14);
    await tap(tester, find.text('Quote'));
    expect(comments.value.single.rangeLabel, 'L2 to L3');
    expect(comments.value.single.diff, 'two\nthree');
    expect(comments.value.single.text, '');
    expect(comments.value.single.fenceLanguage, 'dart');
    expectNone(find.text('Quote'));

    await select(0, 3);
    await tap(tester, find.text('Comment'));
    await tester.enterText(
      find.byKey(const Key('diff-comment-field')),
      'Rename this.',
    );
    await tap(tester, find.text('Comment'));
    expect(comments.value.last.rangeLabel, 'L1');
    expect(comments.value.last.text, 'Rename this.');
    expectNone(find.byKey(const Key('diff-comment-field')));

    await select(0, 3);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Quote'));
  });

  group('comments of a file', () {
    final lines = [for (var n = 1; n <= 12; n++) 'line $n'].join('\n');
    final editor = find.byKey(const Key('file editor'));
    final block = find.byType(ReviewCommentBlock);
    late ValueNotifier<List<BridgeReviewComment>> comments;
    late TextEditingController text;

    BridgeReviewComment comment(
      int start,
      int end,
      String about, [
      String? on,
    ]) => fileReviewComment(on ?? 'a.dart', Lines(lines), (
      start: start,
      end: end,
    ), about);

    Future<void> show(
      WidgetTester tester,
      List<BridgeReviewComment> saved, {
      String? disk,
    }) async {
      comments = ValueNotifier(saved);
      addTearDown(comments.dispose);
      final session = FakeSession()..files['a.dart'] = disk ?? lines;
      await _pump(
        tester,
        session,
        FilesController()..open('a.dart'),
        comments: comments,
      );
      text = codeIn(tester, editor);
    }

    int caretLine() =>
        '\n'
            .allMatches(text.text.substring(0, text.selection.extentOffset))
            .length +
        1;

    Offset under(WidgetTester tester, double by) =>
        tester.getBottomLeft(block.first) + Offset(4, by);

    testWidgets('stand under their last line while they are in the prompt', (
      tester,
    ) async {
      await show(tester, [
        comment(2, 3, 'Why?'),
        comment(5, 5, ''),
        comment(4, 4, 'Elsewhere', 'b.dart'),
      ]);
      expectOne(block);
      expectOne(find.text('Why?'));
      expectOne(find.text('L2 to L3'));
      await tester.tapAt(under(tester, 14));
      await tester.pumpAndSettle();
      expect(caretLine(), 4);
      await tester.tapAt(tester.getTopLeft(block) - const Offset(-4, 14));
      await tester.pumpAndSettle();
      expect(caretLine(), 3);

      await tap(tester, find.byTooltip('Delete comment'));
      expectNone(block);
      expect(comments.value.map((comment) => comment.text), ['', 'Elsewhere']);
    });

    testWidgets('follow an edit above them', (tester) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      text.text = 'new\n$lines';
      await tester.pumpAndSettle();
      expectOne(find.text('L3 to L4'));
      expect(comments.value.single.startIndex, 2);
      expect(comments.value.single.diff, 'line 2\nline 3');
      text.text = text.text.replaceFirst('line 3', 'line three');
      await tester.pumpAndSettle();
      expect(comments.value.single.diff, 'line 2\nline three');
      expect(comments.value.single.text, 'Why?');
    });

    testWidgets('find their lines again after a change outside the editor', (
      tester,
    ) async {
      await show(tester, [comment(2, 3, 'Why?')], disk: 'new\n$lines');
      expectOne(find.text('L3 to L4'));
      expectNone(find.text(linesChanged));
      expect(comments.value.single.startIndex, 2);
      expect(comments.value.single.diff, 'line 2\nline 3');

      comments.value = [...comments.value, comment(5, 5, 'And this?')];
      await tester.pumpAndSettle();
      expectOne(find.text('L6'));
      expect(comments.value.last.startIndex, 5);
    });

    testWidgets('keep their excerpt and say so once their lines are gone', (
      tester,
    ) async {
      final gone = comment(2, 3, 'Why?');
      final after = comment(11, 12, 'Still?');
      await show(tester, [gone, after], disk: 'line 1\nother\nline 4');
      expect(block, findsNWidgets(2));
      expect(find.text(linesChanged), findsNWidgets(2));
      text.text = 'new\n${text.text}';
      await tester.pumpAndSettle();
      expect(comments.value, [gone, after]);
      expect(find.text(linesChanged), findsNWidgets(2));

      text.text = 'line 1\nadded\nline 2\nline 3\nline 4';
      await tester.pumpAndSettle();
      expect(comments.value.first.rangeLabel, 'L3 to L4');
      expect(comments.value.first.diff, gone.diff);
      expect(comments.value.last, after);
      expectOne(find.text(linesChanged));
      expect(tester.takeException(), isNull);
    });

    testWidgets('leave one undo history to the whole file', (tester) async {
      await show(tester, []);
      Future<void> type(String at, String what) async {
        final offset = text.text.indexOf(at);
        text.selection = TextSelection.collapsed(offset: offset);
        await tester.pumpAndSettle();
        tester.testTextInput.updateEditingValue(
          text.value.copyWith(
            text: text.text.replaceRange(offset, offset, what),
            selection: TextSelection.collapsed(offset: offset + what.length),
          ),
        );
        await tester.pumpAndSettle(const Duration(milliseconds: 600));
      }

      Future<void> redo() async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await undo(tester);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pumpAndSettle();
      }

      await tapText(tester);
      await tester.pumpAndSettle(const Duration(milliseconds: 600));
      final states = [text.text];
      await type('line 9', 'first ');
      states.add(text.text);
      comments.value = [comment(2, 3, 'Why?')];
      await tester.pumpAndSettle();
      expectOne(block);
      await type('line 6', 'second ');
      states.add(text.text);
      await type('line 1', 'third ');
      states.add(text.text);
      expect(states.toSet(), hasLength(4));

      for (final state in states.reversed.skip(1)) {
        await undo(tester);
        expect(text.text, state);
      }
      for (final state in states.skip(1)) {
        await redo();
        expect(text.text, state);
      }
      expect(comments.value.single.diff, 'line 2\nline 3');

      text.selection = const TextSelection(baseOffset: 0, extentOffset: 4);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Comment'));
      final box = find.byKey(const Key('diff-comment-field'));
      await tap(tester, box);
      await tester.pump(const Duration(milliseconds: 600));
      await tester.enterText(box, 'Half');
      await tester.pump(const Duration(milliseconds: 600));
      await undo(tester);
      expect(tester.widget<TextField>(box).controller!.text, isEmpty);
      expect(text.text, states.last);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('let the caret, typing and a selection pass them', (
      tester,
    ) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      await tester.tapAt(tester.getTopLeft(block) - const Offset(-4, 14));
      await tester.pumpAndSettle();
      await key(tester, LogicalKeyboardKey.arrowDown);
      expect(caretLine(), 4);
      await key(tester, LogicalKeyboardKey.arrowDown);
      expect(caretLine(), 5);
      final after = text.selection.extentOffset;
      tester.testTextInput.updateEditingValue(
        text.value.replaced(TextRange.collapsed(after), 'x'),
      );
      await tester.pumpAndSettle();
      expect(text.text.split('\n')[4], contains('x'));

      final from = tester.getTopLeft(block) - const Offset(-1, 14);
      final drag = await tester.startGesture(
        from,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump(const Duration(milliseconds: 50));
      await drag.moveTo(from + const Offset(0, 8));
      await drag.moveTo(under(tester, 14));
      await tester.pump();
      await drag.moveTo(under(tester, 15));
      await tester.pump();
      await drag.up();
      await tester.pumpAndSettle();
      final picked = text.selection.textInside(text.text);
      expect(picked, startsWith('line 3\n'));
      expect(caretLine(), 4);
    });

    testWidgets('stay while the code beside them slides as one', (
      tester,
    ) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      text.text = '$lines\n${'wide ' * 80}';
      await tester.pumpAndSettle();
      final off = find.byTooltip('Disable word wrap');
      if (off.evaluate().isNotEmpty) await tap(tester, off);
      final at = tester.getTopLeft(block);
      double left(int line) {
        final field = linesIn(tester, editor);
        return field.rectAt(field.lines.startOf(line))!.left;
      }

      final before = left(0);
      final wheel = TestPointer(1, PointerDeviceKind.mouse)
        ..hover(under(tester, 14));
      await tester.sendEventToBinding(wheel.scroll(const Offset(120, 0)));
      await tester.pumpAndSettle();
      expect(left(0), lessThan(before - 50));
      expect(left(4), left(0));
      expect(tester.getTopLeft(block), at);
    });

    testWidgets('are written between the lines', (tester) async {
      await show(tester, []);
      Future<void> select(String part) async {
        await tapText(tester);
        final from = text.text.indexOf(part);
        text.selection = TextSelection(
          baseOffset: from,
          extentOffset: from + part.length,
        );
        await tester.pumpAndSettle();
      }

      final field = find.byKey(const Key('diff-comment-field'));
      final draft = find.byType(ReviewCommentBox);
      await select('line 4');
      await tap(tester, find.text('Comment'));
      await tester.enterText(field, 'Half a tho');
      text.text = 'new\n${text.text}';
      await tester.pumpAndSettle();
      expectOne(find.text('Half a tho'));
      await tester.tapAt(tester.getBottomLeft(draft) + const Offset(4, 14));
      await tester.pumpAndSettle();
      expect(caretLine(), 6);
      await tap(tester, find.widgetWithText(GhostButton, 'Quote'));
      expect(comments.value.single.rangeLabel, 'L5');
      expect(comments.value.single.text, 'Half a tho');
      expectOne(block);

      await select('line 9');
      await tap(tester, find.text('Comment'));
      await tap(tester, find.widgetWithText(GhostButton, 'Quote'));
      expect(comments.value.last.text, '');
      expect(comments.value.last.rangeLabel, 'L10');
      expectNone(draft);
      expectOne(block);
    });
  });

  testWidgets('a key in a long file lays out a bounded number of lines', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['a.dart'] = [
        for (var line = 0; line < 5000; line++) 'final value$line = $line;',
      ].join('\n');
    await _pump(tester, session, FilesController()..open('a.dart'));
    final editor = find.byKey(const Key('file editor'));
    final field = linesIn(tester, editor);
    expect(field.linesLaidOut, lessThan(200));
    for (final line in [3, 4990]) {
      expect(await linesLaidOutByKey(tester, editor, line, 'a'), lessThan(4));
      expect(await linesLaidOutByKey(tester, editor, line, '/*'), lessThan(80));
    }
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('a comment being written waits in place while the file is '
      'scrolled away and back', (tester) async {
    final comments = ValueNotifier<List<BridgeReviewComment>>([]);
    addTearDown(comments.dispose);
    final session = FakeSession()
      ..files['a.dart'] = [for (var n = 1; n <= 400; n++) 'line $n'].join('\n');
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart'),
      comments: comments,
    );
    final editor = find.byKey(const Key('file editor'));
    final field = linesIn(tester, editor);
    await tapText(tester);
    field.widget.controller.selection = const TextSelection(
      baseOffset: 0,
      extentOffset: 6,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Comment'));
    final box = find.byKey(const Key('diff-comment-field'));
    await tester.enterText(box, 'Half a tho');
    field.reveal(TextRange.collapsed(field.lines.startOf(390)));
    await tester.pumpAndSettle();
    expectNone(box.hitTestable());
    field.reveal(const TextRange.collapsed(0));
    await tester.pumpAndSettle();
    expectOne(box.hitTestable());
    expectOne(find.text('Half a tho'));
  });

  testWidgets('a file opens at its line, wrapped or not', (tester) async {
    final session = FakeSession()
      ..files['a.dart'] = [
        for (var n = 1; n <= 900; n++) n % 7 == 0 ? 'word ' * 60 : 'line $n',
      ].join('\n');
    final files = FilesController()..open('a.dart', line: 500);
    await _pump(tester, session, files);
    final editor = find.byKey(const Key('file editor'));
    double top(int line) =>
        linesIn(tester, editor).rectOfLines(line - 1, line - 1).top;
    expect(top(500), moreOrLessEquals(0, epsilon: 1));
    await tap(tester, find.byTooltip('Enable word wrap'));
    files.open('a.dart', line: 700);
    await tester.pumpAndSettle();
    expect(top(700), moreOrLessEquals(0, epsilon: 1));
  });

  testWidgets('a file cut off at its size limit marks the line it was opened '
      'at and is not edited', (tester) async {
    final session = FakeSession()
      ..files['a.dart'] = 'one\ntwo\nthree'
      ..truncatedFiles.add('a.dart');
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart', line: 2),
      comments: ValueNotifier([]),
    );
    final text = find.byKey(const Key('file text'));
    final field = linesIn(tester, text);
    expect(field.widget.readOnly, isTrue);
    final ws = tester.element(text).ws;
    expect(
      [
        for (var line = 0; line < 3; line++)
          field.widget.look!(line, field.lines).color,
      ],
      [null, ws.accentSubtle, null],
    );
  });

  testWidgets('a comment follows its lines while the file is edited under it', (
    tester,
  ) async {
    final comments = ValueNotifier<List<BridgeReviewComment>>([]);
    addTearDown(comments.dispose);
    final session = FakeSession()
      ..files['a.dart'] = [for (var n = 1; n <= 10; n++) 'line $n'].join('\n');
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart'),
      comments: comments,
    );
    final text = codeIn(tester, find.byKey(const Key('file editor')));
    Future<void> comment(String from, String to, List<String> edits) async {
      await tapText(tester);
      text.selection = TextSelection(
        baseOffset: text.text.indexOf(from),
        extentOffset: text.text.indexOf(to) + to.length,
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('Comment'));
      await tester.enterText(
        find.byKey(const Key('diff-comment-field')),
        'Why?',
      );
      for (final edited in edits) {
        text.text = edited;
        await tester.pumpAndSettle();
      }
      await tap(tester, find.text('Comment'));
    }

    await comment('line 5', 'line 6', ['new\nnewer\n${text.text}']);
    expect(comments.value.last.rangeLabel, 'L7 to L8');
    expect(comments.value.last.diff, 'line 5\nline 6');

    final added = text.text.replaceFirst('line 6', 'added\nline 6');
    await comment('line 5', 'line 6', [
      added,
      added.replaceFirst('line 6', 'line 6\nafter'),
    ]);
    expect(comments.value.last.diff, 'line 5\nadded\nline 6');

    await comment('line 7', 'line 10', ['line 1\nline 2', 'line 1']);
    expect(comments.value.last.rangeLabel, 'L1');
    expect(comments.value, hasLength(3));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the file explorer beside a file can be hidden', (tester) async {
    addTearDown(() => fileExplorer.value = true);
    final session = FakeSession()
      ..files.addAll({'a.txt': 'a', 'other.txt': 'b'});
    await _pump(tester, session, FilesController()..open('a.txt'));
    expectOne(find.text('other.txt'));
    await tap(tester, find.byTooltip('Hide file explorer'));
    expectNone(find.text('other.txt'));
    await tap(tester, find.byTooltip('Show file explorer'));
    expectOne(find.text('other.txt'));
  });
}
