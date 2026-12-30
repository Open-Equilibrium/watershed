import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/deleted_agents.dart';

void main() {
  test('agents that neither host nor project tells apart alone are named by '
      'both', () {
    final warning = bulkDeleteWarning((
      current: const {
        ('mini', 'a'): (title: 'news-bot', host: 'Mac Mini', project: 'api'),
        ('mini', 'b'): (title: 'news-bot', host: 'Mac Mini', project: 'web'),
        ('studio', 'a'): (title: 'news-bot', host: 'Studio', project: 'api'),
      },
      earlier: const {},
    ));
    expect(
      warning,
      startsWith(
        'This includes the current threads of news-bot in api on Mac Mini, '
        'news-bot in web on Mac Mini and news-bot in api on Studio. They ',
      ),
    );
  });

  test('more agents counts every agent of a shared name', () {
    final warning = bulkDeleteWarning((
      current: {
        for (final name in ['a', 'b', 'c', 'd'])
          for (final id in [1, 2])
            ('mini', '$name$id'): (
              title: name,
              host: 'Mac Mini',
              project: null,
            ),
      },
      earlier: const {},
    ));
    expect(
      warning,
      startsWith(
        'This includes the current threads of 2 agents named a, 2 agents named '
        'b and 4 more agents. They ',
      ),
    );
  });
}
