import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/settings_file.dart';

void main() {
  late Directory dir;
  late File file;
  final told = <String>[];

  setUp(() async {
    dir = await .systemTemp.createTemp('liquid-settings');
    file = File('${dir.path}/projects.json');
    told.clear();
  });
  tearDown(() => dir.delete(recursive: true));

  SettingsFile settings() => SettingsFile(file, told.add);

  List<String> names() =>
      [for (final entry in dir.listSync()) entry.uri.pathSegments.last]..sort();

  test('a file that cannot be read is told and never written over', () async {
    final broken = [
      utf8.encode('{"projects": ["/a"'),
      utf8.encode('["/a"]'),
      [0xff, 0xfe],
    ];
    for (final (at, held) in broken.indexed) {
      await file.writeAsBytes(held);
      final read = settings();
      expect(await read.load(), isNull);
      final aside = at == 0
          ? 'projects.json.unread'
          : 'projects.json.unread-${at + 1}';
      expect(told.single, startsWith('Could not read projects.json: '));
      expect(told.single, contains(' $aside '));
      expect(await file.readAsBytes(), held);
      told.clear();

      await read.save({'at': at});
      await read.save({'at': at, 'again': true});
      expect(await File('${dir.path}/$aside').readAsBytes(), held);
      expect(await settings().load(), {'at': at, 'again': true});
      expect(names(), hasLength(at + 2));
    }
    expect(told, isEmpty);
  });

  test('the first start tells nothing and keeps nothing aside', () async {
    final first = settings();
    expect(await first.load(), isNull);
    await first.save({'projects': <String>[]});
    expect(told, isEmpty);
    expect(names(), ['projects.json']);
  });

  test('what was saved is read again, and too much is not saved', () async {
    final histories = BrowserHistories();
    for (var project = 0; project < browserHistoryProjects; project++) {
      final history = histories.of('/work/project-$project');
      for (var page = 0; page < browserHistoryMax; page++) {
        history.visit(
          Uri.parse('https://docs.example/project-$project/guide/$page'),
          'Guide $page',
          DateTime(2026),
          profile: 'standard',
        );
      }
    }
    final many = histories.toJson();
    await settings().save(many);
    expect(await settings().load(), many);

    final saved = SavedSettings(many, settings().save, 'the projects')
      ..report = told.add;
    await saved.change({
      'projects': ['x' * SettingsFile.most],
    });
    expect(told, ['Could not save the projects: it is larger than 8 MB']);
    expect(await settings().load(), many);
  });
}
