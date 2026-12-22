import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('folders dropped on the sidebar become projects of this Mac, '
      'and files do not', (tester) async {
    final parent = Directory.systemTemp.createTempSync('drop');
    addTearDown(() => parent.deleteSync(recursive: true));
    String folder(String name) =>
        (Directory('${parent.path}/$name')..createSync()).path;
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    Future<void> native(String method, Object arguments) async {
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'desktop_drop',
        const StandardMethodCodec().encodeMethodCall(
          MethodCall(method, arguments),
        ),
        (_) {},
      );
      await tester.pumpAndSettle();
    }

    Future<void> drop(List<String> paths) async {
      final at = tester.getCenter(find.text('Fix login'));
      await native('entered', [at.dx, at.dy]);
      await native('updated', [at.dx, at.dy]);
      expectOne(find.text('Drop folders to add projects'));
      await native('performOperation', paths);
      expectNone(find.text('Drop folders to add projects'));
    }

    final web = folder('web');
    final api = folder('api');
    await drop([web, api]);
    expect(bench.host.calls.where((call) => call.startsWith('add project')), [
      'add project $web',
      'add project $api',
    ]);
    expect(bench.state.startRoot.value, api);

    final notes = File('${parent.path}/notes.txt')..writeAsStringSync('x');
    await drop([notes.path]);
    expect(
      tester.widget<Text>(find.byKey(const Key('status'))).data,
      startsWith('Only folders can be added as projects'),
    );

    bench.host.failures['addProject'] = StateError('offline');
    await drop([folder('ops')]);
    expect(
      find.descendant(
        of: find.byType(StatusBar),
        matching: find.textContaining('Could not add "ops"'),
      ),
      findsOneWidget,
    );
  });
}
