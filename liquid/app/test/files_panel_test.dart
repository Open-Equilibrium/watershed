import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'fake_backend.dart';

Future<void> _pump(
  WidgetTester tester,
  FakeSession session,
  FilesController files, {
  ValueChanged<String>? onSaved,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: SizedBox(
          width: 900,
          height: 600,
          child: FilesPanel(
            session: session,
            files: files,
            onSaved: onSaved ?? (_) {},
            onError: (_) {},
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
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

  testWidgets('a Markdown file is shown rendered', (tester) async {
    final session = FakeSession()..files['README.md'] = '# Notes\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('README.md');
    await tester.pumpAndSettle();
    expect(find.byType(MarkdownView), findsOneWidget);
  });

  testWidgets('an image file is shown as its picture', (tester) async {
    final session = FakeSession()
      ..assets['logo.png'] = BridgeFileAsset(
        mimeType: 'image/png',
        bytes: base64Decode(_pixelPng),
      );
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('logo.png');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('file image')), findsOneWidget);
    expect(session.calls, contains('read asset logo.png'));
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

  testWidgets('a PDF that cannot be opened says so', (tester) async {
    PdfPages.opener = (_) async => throw const PdfUnreadable();
    final session = FakeSession()
      ..assets['Broken.pdf'] = BridgeFileAsset(
        mimeType: 'application/pdf',
        bytes: Uint8List.fromList('%PDF-1.4'.codeUnits),
      );
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('Broken.pdf');
    await tester.pumpAndSettle();
    expect(find.text('Unable to load file preview.'), findsOneWidget);
  });
}

const _pixelPng =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
