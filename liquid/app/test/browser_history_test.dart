import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_history.dart';

void main() {
  test('recent pages are saved per project and read back after a restart', () {
    final saved = <Map<String, Object?>>[];
    final histories = BrowserHistories()
      ..saveTo = (json) async => saved.add(json);
    histories
        .of('/work/acme')
        .visit(
          Uri.parse('http://localhost:5173/'),
          'Acme',
          DateTime.utc(2026, 12, 9),
          profile: 'default',
        );
    histories
        .of('/work/other')
        .visit(
          Uri.parse('https://example.com/'),
          null,
          DateTime.utc(2026, 12, 9, 1),
          profile: 'default',
        );
    expect(saved, hasLength(2));

    final again = BrowserHistories()..restore(saved.last);
    expect(
      again.of('/work/acme').recent('default').single.url,
      Uri.parse('http://localhost:5173/'),
    );
    expect(again.of('/work/acme').recent('default').single.title, 'Acme');
    expect(
      again.of('/work/other').recent('default').single.at,
      DateTime.utc(2026, 12, 9, 1),
    );
  });

  test('each profile has its own visits, which end with it, and those saved '
      'before profiles are the default one’s', () {
    final page = Uri.parse('https://example.com/');
    final histories = BrowserHistories()
      ..restore({
        'projects': [
          {
            'project': 'p',
            'visits': [
              {'url': '$page', 'at': '2026-12-09T00:00:00.000Z'},
            ],
          },
        ],
      });
    final history = histories.of('p')
      ..visit(page, 'Work mail', DateTime.utc(2026, 12, 10), profile: 'work');
    expect(history.recent('default').single.title, isNull);
    expect(history.recent('work').single.title, 'Work mail');
    final again = BrowserHistories()..restore(histories.toJson());
    expect(again.of('p').recent('work').single.title, 'Work mail');
    again.forget('work');
    expect(again.of('p').recent('work'), isEmpty);
    expect(again.of('p').recent('default').single.url, page);
    history.remove(history.recent('default').single);
    expect(history.recent('default'), isEmpty);
    expect(history.recent('work'), hasLength(1));
  });

  test('T3s limits hold: long addresses are skipped, long titles cut, '
      '20 projects kept', () {
    final histories = BrowserHistories();
    final history = histories.of('p');
    history
      ..visit(
        Uri.parse('https://example.com/${'a' * 2100}'),
        null,
        DateTime(2026),
        profile: 'default',
      )
      ..visit(
        Uri.parse('https://example.com/'),
        't' * 600,
        DateTime(2026),
        profile: 'default',
      );
    expect(history.recent('default').single.title, hasLength(512));
    for (var i = 0; i < 21; i++) {
      histories
          .of('p$i')
          .visit(
            Uri.parse('https://example.com/$i'),
            null,
            DateTime(2026),
            profile: 'default',
          );
    }
    final restored = BrowserHistories()..restore(histories.toJson());
    expect(restored.toJson()['projects'], hasLength(browserHistoryProjects));
  });

  test('a damaged history file reads as what it can', () {
    final histories = BrowserHistories()
      ..restore({
        'projects': [
          'junk',
          {
            'project': 'p',
            'visits': [
              {'url': 'https://example.com/', 'at': 'not a date'},
              {'url': 42},
              {
                'url': 'https://ok.example/',
                'title': 'Ok',
                'at': '2026-12-09T00:00:00.000Z',
              },
            ],
          },
        ],
      });
    expect(histories.of('p').recent('default').map((visit) => visit.url.host), [
      'ok.example',
    ]);
  });
}
