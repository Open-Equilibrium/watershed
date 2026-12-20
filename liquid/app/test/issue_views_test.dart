import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/issue_views.dart';

void main() {
  test('a saved-views file of the wrong shape falls back to the defaults', () {
    final views = IssueViews()
      ..restore({
        'views': [
          {'name': 'x', 'filters': 'y'},
          {
            'name': 'y',
            'filters': {'state': 1, 'sort': 'oldest', 'labels': 'bug'},
          },
          'z',
        ],
      });
    expect(views.value.map((view) => view.name), ['x', 'y']);
    expect(views.value.last.filters, const IssueFilters());
  });

  test('a picked label keeps the text it was shown with', () {
    final filters = const IssueFilters().copyWith(
      labels: ['good\u200dfirst'],
      shown: {'good\u200dfirst': 'good<U+200D>first'},
    );
    final restored = IssueFilters.fromJson(filters.toJson());
    expect(restored.shownLabel('good\u200dfirst'), 'good<U+200D>first');
    expect(restored.shownLabel('unknown\u202e'), 'unknown<U+202E>');
  });
  test('a saved issue view becomes View tab filters for its state, '
      'involvement and assignee; its labels and projects stay behind', () {
    final setup = sourceTabSetupOf(
      const IssueFilters(
        state: 'closed',
        involvement: 'authored',
        labels: ['bug'],
        assignee: 'akim',
        hidden: ['gitlab-api'],
      ),
    );
    expect(
      {for (final filter in setup.filters) filter.field: filter.value},
      {'state': 'closed', 'involvement': 'authored', 'assignee': 'akim'},
    );
    expect(setup.hidden, isEmpty);
    expect(setup.sort, isNull);
  });
}
