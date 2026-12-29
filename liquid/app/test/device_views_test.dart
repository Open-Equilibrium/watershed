import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/workspace/device_views.dart';

void main() {
  test('views saved before stay with their filters beside the ones that come '
      'with the list, and a file of the wrong shape falls back', () {
    final long = 'L' * 90;
    final views = DeviceViews(.issues)
      ..restore({
        'views': [
          {
            'name': 'Mine',
            'filters': {
              'state': 'all',
              'labels': ['bug', 'good\u200dfirst'],
              'hidden': ['project-2'],
              'host': 'gitlab.com',
              'sort': 'created',
            },
          },
          for (final name in [long, 'mine', 'Mine', ' '])
            {'name': name, 'filters': const <String, Object?>{}},
          {
            'name': 'odd',
            'filters': {'state': 1, 'labels': 'bug'},
          },
          'x',
        ],
      });
    expect(views.saved.map((view) => view.name), [
      'Open',
      'Assigned to me',
      'Opened by me',
      'Closed',
      'Mine',
      long,
      'mine',
      'odd',
    ]);
    final mine = views.saved[4].setup;
    expect(
      [for (final filter in mine.filters) (filter.field, filter.value)],
      unorderedEquals([
        ('state', 'all'),
        ('labels', 'bug'),
        ('labels', 'good\u200dfirst'),
        ('hidden', 'project-2'),
        ('host', 'gitlab.com'),
      ]),
    );
    expect(mine.sort, 'created');
    expect(views.saved.last.setup.filters, isEmpty);
  });

  test('a label or a person called all stays when a View goes to a Source, '
      'and only the choice All is left out', () {
    const all = [
      BridgeSourceFilter(field: 'involvement', value: 'all'),
      BridgeSourceFilter(field: 'labels', value: 'all'),
      BridgeSourceFilter(field: 'assignee', value: 'all'),
    ];
    final (kept: copied, lost: _) = setupForSource(
      .issues,
      const BridgeSourceTabSetup(filters: all, hidden: [], order: []),
    );
    expect(copied.filters, all.skip(1));
  });

  test('views are renamed, moved and removed on this device, and a removed '
      'one that came with the list stays away', () async {
    Map<String, Object?>? saved;
    final views = DeviceViews(.pullRequests)
      ..saveTo = (json) async => saved = json;
    await views.rename('Authored', 'My work');
    await views.move('My work', null);
    await views.remove('Closed');
    expect(viewNameProblem('my work ', views.saved), isNotNull);
    expect(
      viewNameProblem('my work', views.saved, renaming: 'My work'),
      isNull,
    );
    expect(viewNameProblem(' ', views.saved), 'Enter a name for this view.');
    final again = DeviceViews(.pullRequests)..restore(saved);
    expect(again.saved.map((view) => view.name), [
      'My work',
      'Open',
      'Reviewing',
    ]);
  });
}
