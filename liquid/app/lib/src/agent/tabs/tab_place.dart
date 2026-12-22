import '../../rust/api/source.dart';
import '../../session/session_state.dart';
import '../../workspace/workspace_state.dart';

sealed class TabPlace {
  const TabPlace();

  static TabPlace? of(Map<String, Object?> kept) {
    String? text(String key) => switch (kept[key]) {
      final String value when value.isNotEmpty => value,
      _ => null,
    };
    final area = text('area') ?? '';
    if (text('app') case final app?) {
      return switch (text('page')) {
        final page? => PagePlace(OpenPage.app(page, app, text('title') ?? '')),
        null => null,
      };
    }
    if (text('page') case final page?) {
      return PagePlace(switch ((text('table'), text('row'))) {
        (final table?, final row?) => OpenPage.rowPage(
          area,
          page,
          table: table,
          row: row,
        ),
        _ => OpenPage(area, page),
      });
    }
    if (text('table') case final table?) {
      return PagePlace(OpenPage.table(table));
    }
    if (text('source') case final source?) {
      final list = BridgeSourceList.values.asNameMap()[kept['list']];
      return PagePlace(
        list == null
            ? OpenPage.source(area, source, inside: text('inside') ?? '')
            : OpenPage.repository(area, source, list),
      );
    }
    if (text('thread') case final thread?) {
      return ThreadPlace((
        environment: text('environment'),
        thread: thread,
      ), address: text('address'));
    }
    return switch (kept['new']) {
      'tab' => const NewPlace(),
      'agent' => const ThreadPlace(null, agent: true),
      'Tide' => const ThreadPlace(null, tide: true),
      'thread' => const ThreadPlace(null),
      _ => null,
    };
  }

  String get id;

  Map<String, Object?> get kept;
}

class NewPlace extends TabPlace {
  const NewPlace();

  @override
  String get id => 'new';

  @override
  Map<String, Object?> get kept => const {'new': 'tab'};
}

class PagePlace extends TabPlace {
  const PagePlace(this.open);

  final OpenPage open;

  PagePlace get again => switch (open) {
    OpenPage(fresh: false) => this,
    OpenPage(rowOf: final table?, :final row?) => PagePlace(
      OpenPage.rowPage(open.area, open.page, table: table, row: row),
    ),
    _ => PagePlace(OpenPage(open.area, open.page)),
  };

  @override
  String get id => switch (open) {
    OpenPage(:final table?) => 'table/$table',
    OpenPage(:final app?, :final page) => 'app/$page/$app',
    OpenPage(:final source?, :final list?) => 'source/$source/${list.name}',
    OpenPage(:final source?, :final inside) => 'source/$source//$inside',
    OpenPage(:final page) => 'page/$page',
  };

  @override
  Map<String, Object?> get kept => switch (open) {
    OpenPage(:final table?) => {'table': table},
    OpenPage(:final app?, :final page, :final title) => {
      'app': app,
      'page': page,
      'title': title,
    },
    OpenPage(:final source?, :final area, :final list, :final inside) => {
      'source': source,
      'area': area,
      'list': ?list?.name,
      if (inside.isNotEmpty) 'inside': inside,
    },
    OpenPage(:final page, :final area, :final rowOf, :final row) => {
      'page': page,
      'area': area,
      'table': ?rowOf,
      if (rowOf != null) 'row': ?row,
    },
  };
}

class ThreadPlace extends TabPlace {
  const ThreadPlace(
    this.key, {
    this.address,
    this.agent = false,
    this.tide = false,
    this.draft = false,
  });

  factory ThreadPlace.shown(SessionState session) {
    final thread = session.thread;
    return ThreadPlace(
      thread.key,
      address: thread.address,
      agent: session.agents.composing.value,
      tide: thread.builtIn || thread.sessionBuiltIn.value,
      draft: thread.draft,
    );
  }

  final ThreadKey? key;
  final String? address;
  final bool agent;
  final bool tide;
  final bool draft;

  ThreadPlace at(ThreadKey key) => ThreadPlace(
    key,
    address: address,
    agent: agent,
    tide: tide,
    draft: draft,
  );

  ThreadPlace get started => ThreadPlace(key, address: address, tide: tide);

  @override
  String get id => agent
      ? 'agent'
      : key == null
      ? 'thread'
      : 'thread/${key!.environment ?? ''}/${key!.thread}';

  @override
  Map<String, Object?> get kept => agent || draft || key == null
      ? {
          'new': agent
              ? 'agent'
              : tide
              ? 'Tide'
              : 'thread',
        }
      : {
          'thread': key!.thread,
          'environment': ?key!.environment,
          'address': ?address,
        };
}
