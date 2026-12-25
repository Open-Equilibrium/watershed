import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/section.dart';
import '../rust/api/source.dart';
import '../rust/api/workspace.dart';
import 'import_files.dart';
import '../session/session_state.dart';
import '../session/thread_search.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../theme/tumbled.dart';
import 'app_picker.dart';
import 'block_insert.dart';
import 'history_dialog.dart' show agentName;
import 'lookup.dart';
import 'markdown_export.dart';
import 'media_block.dart';
import 'page_icon.dart';
import 'page_views.dart';
import 'repository_add_dialog.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_search.dart';
import 'section/section_links.dart' show pageLink;
import 'slash_commands.dart';
import 'source_kind.dart' show sourceIcon;
import 'table_pickers.dart';
import 'template_dialog.dart';
import 'template_picker.dart';
import 'workspace_state.dart';

const _width = 560.0;
const _top = 64.0;
const _shown = 8;
const _prefixes = {'/', '>', '@'};
const _query = TextStyle(
  fontSize: WsMetrics.fsProse,
  height: WsMetrics.lhProse / WsMetrics.fsProse,
);

Future<String?> _after(PageViews views) async {
  final focused = views.lastFocused;
  final count = views.count ?? 0;
  final last = count == 0 ? null : await views.viewAt(count - 1);
  return focused != null && views.indexOf(focused) != null ? focused : last?.id;
}

class const _Item({
  required final String group,
  required final Object icon,
  required final String label,
  final String? lead,
  final String? detail,
  final String? keys,
  required final Future<void> Function() run,
  final String? disabled,
});

typedef CommandAction = ({
  Object icon,
  String label,
  String? keys,
  String? disabled,
  bool searched,
  Future<void> Function() run,
});

typedef CommandThread = ({
  HostThread listed,
  String title,
  String project,
  Future<void> Function() open,
});

List<CommandThread> _noThreads() => const [];

List<CommandAction> _noActions() => const [];

typedef CommandOpen = ({
  String? id,
  Object icon,
  String label,
  String? detail,
  bool always,
  Future<void> Function() run,
});

List<CommandOpen> _noOpens() => const [];

typedef CommandFind = ({
  String group,
  Object icon,
  String label,
  String? detail,
  Future<void> Function() run,
});

List<CommandFind> _noFinds(String _) => const [];

typedef AskAgent = ({
  String name,
  String? slug,
  Object icon,
  Future<void> Function(String draft) ask,
});

class const CommandCenter({
  super.key,
  required final WorkspaceState state,
  final SessionState? sessions,
  required final VoidCallback onClose,
  required final VoidCallback onNewPage,
  required final VoidCallback onSettings,
  required final VoidCallback onAutomations,
  final List<AskAgent> agents = const [],
  final List<CommandThread> Function() threads = _noThreads,
  final List<CommandAction> Function() actions = _noActions,
  final List<CommandOpen> Function() opens = _noOpens,
  final List<CommandFind> Function(String typed) finds = _noFinds,
  final RepositoryReads? reads,
}) extends StatefulWidget {
  @override
  State<CommandCenter> createState() => _CommandCenterState();
}

bool _searchable(String typed) =>
    typed.trim().isNotEmpty && !_prefixes.any(typed.startsWith);

class _CommandCenterState() extends State<CommandCenter> {
  final _text = TextEditingController();
  final _focus = FocusNode(debugLabel: 'Command Center');
  final _before = FocusManager.instance.primaryFocus;
  var _taken = false;
  (String, List<BridgeHit>) _hits = ('', const []);
  (String, List<RepositoryFind>) _found = ('', const []);
  int _chosen = 0;
  Timer? _settle;
  int _searches = 0;
  MessageSearch? _messages;

  WorkspaceState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    _text.addListener(_typed);
    _state.rowPages.addListener(_redraw);
    unawaited(_state.findRecentRows());
    if (widget.sessions case final sessions?) {
      _messages = MessageSearch(sessions)..addListener(_redraw);
    }
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _settle?.cancel();
    _state.rowPages.removeListener(_redraw);
    _messages?.dispose();
    _text.dispose();
    _focus.dispose();
    if (_before case final before?
        when !_taken && (before.context?.mounted ?? false)) {
      before.requestFocus();
    }
    super.dispose();
  }

  void _redraw() => setState(() {});

  void _typed() {
    setState(() => _chosen = 0);
    final typed = _text.text;
    _messages?.search(_searchable(typed) ? typed : '');
    _settle?.cancel();
    if (!_searchable(typed)) return;
    _settle = Timer(const Duration(milliseconds: 120), () => _search(typed));
  }

  Future<void> _search(String typed) async {
    final search = ++_searches;
    try {
      final hits = (await _state.read(
        query(.search, search: typed, limit: _shown),
      )).hits;
      if (mounted && search == _searches) {
        final byId = hits.any(
          (hit) => hit.found == .row && hit.shownId != null,
        );
        setState(
          () => _hits = (
            typed,
            [
              if (byId) ...hits.where((hit) => hit.found == .row),
              for (final hit in hits)
                if (!byId || hit.found != .row) hit,
            ],
          ),
        );
      }
    } on Object {
      if (mounted && search == _searches) {
        setState(() => _hits = (typed, const []));
      }
    }
    bool current() => mounted && search == _searches;
    final sources = [
      for (final area in _state.areas.value)
        for (final source in await _state.workspace.sources(area: area.id))
          if (source.repository != null) (area.id, source),
    ];
    final number = typedNumber(typed);
    final reads = _reads;
    final List<RepositoryFind> found;
    if (number == null) {
      found = findLoadedRows(
        cache: _state.repositoryLists,
        sources: sources,
        text: typed,
      );
    } else if (reads == null) {
      return;
    } else {
      try {
        found = await findNumberedRows(
          reads: reads,
          sources: [
            for (final (area, source) in sources)
              (
                area,
                source,
                await _state.workspace.readThrough(sourceId: source.id),
              ),
          ],
          number: number,
          current: current,
        );
      } on Object {
        return;
      }
    }
    if (current()) setState(() => _found = (typed, found));
  }

  late final RepositoryReads? _reads =
      widget.reads ??
      switch (widget.sessions) {
        final sessions? => SessionRepositoryReads(sessions),
        null => null,
      };

  String _titleOf(String page) => titled(_state.titleOf(page));

  Future<void> _openPage(String page) => _state.openPageById(page);

  Future<void> _openHit(BridgeHit hit) async {
    final page = hit.page;
    if (page == null) return;
    final opened = await _state.openPageById(page);
    if (hit.found == .comment) {
      _state.commentReveal.value = opened
          ? (page: page, comment: hit.id)
          : null;
      return;
    }
    _state.reveal.value = opened
        ? (page: page, block: hit.id, caret: hit.found == .text)
        : null;
  }

  String _authorOf(BridgeHit hit) => switch (hit.author) {
    final author? when author.kind != .person => agentName(
      _state,
      author,
      widget.sessions?.agents.list.value ?? const [],
    ),
    _ => 'You',
  };

  String _inTable(BridgeRowPage place) =>
      'in ${titled(_state.tables.value.byId(place.table)?.name)}';

  String _tableNameOf(String id) {
    final table = id.split('/').first;
    return titled(_state.tables.value.byId(table)?.name);
  }

  String? get _areaName => _nameOf(_state.open.value?.area);

  String? get _sourceArea {
    final open = _state.open.value?.area;
    return open != null && open.isNotEmpty
        ? open
        : _state.areas.value.firstOrNull?.id;
  }

  ({String area, BridgeSource source})? _sourceOf(String id) {
    for (final area in _state.areas.value) {
      for (final source in _state.sources(area.id).value) {
        if (source.id == id) return (area: area.id, source: source);
      }
    }
    return null;
  }

  String? _nameOf(String? area) {
    return _state.areas.value.byId(area)?.name;
  }

  PageViews? get _storedPage => switch (_state.currentPage.value) {
    final views? when !_state.unsaved.holds(views.page) => views,
    _ => null,
  };

  List<_Item> _actions(String filter) {
    final views = _storedPage;
    return [
      for (final action in widget.actions())
        if (!action.searched || filter.isNotEmpty)
          _Item(
            group: 'Do',
            icon: action.icon,
            label: action.label,
            keys: action.keys,
            run: action.run,
            disabled: action.disabled,
          ),
      if (views != null)
        _Item(
          group: 'This Page',
          icon: LucideIcons.layoutGrid,
          label: 'Arrange',
          run: () async => views.startArranging(),
        ),
      _Item(
        group: 'Workspace',
        icon: LucideIcons.filePlus,
        label: 'New Page',
        detail: _areaName == null ? null : 'in $_areaName',
        keys: Keymap.of(context).label(.newPage),
        run: () async => widget.onNewPage(),
      ),
      if (views != null && _state.rowPages[views.page] == null)
        _Item(
          group: 'This Page',
          icon: LucideIcons.copy,
          label: 'Duplicate Page',
          run: () => _state.duplicatePage(views.page),
        ),
      if (views != null)
        _Item(
          group: 'This Page',
          icon: LucideIcons.filePlus,
          label: 'Save as template',
          run: () =>
              saveAsTemplate(Navigator.of(context).context, _state, views.page),
        ),
      if (_sourceArea case final area?)
        for (final template in _state.templates.listed)
          _Item(
            group: 'Workspace',
            icon: LucideIcons.layoutGrid,
            label: 'New Page from “${titled(template.title)}”…',
            detail: 'Template',
            run: () => showTemplatePicker(
              Navigator.of(context).context,
              _state,
              area: area,
              template: template.id,
            ),
          ),
      if (views != null)
        _Item(
          group: 'This Page',
          icon: LucideIcons.fileText,
          label: 'Export as Markdown…',
          run: () => exportMarkdown(context, _state, views.page),
        ),
      if (_sourceArea case final area?) ...[
        _Item(
          group: 'Workspace',
          icon: LucideIcons.folderOpen,
          label: 'Add Source…',
          detail: 'in ${_nameOf(area)}',
          run: () => _state.pickSource(area),
        ),
        if (widget.sessions case final sessions?)
          _Item(
            group: 'Workspace',
            icon: LucideIcons.folderGit,
            label: 'Add GitHub repository…',
            detail: 'in ${_nameOf(area)}',
            run: () => showRepositoryAddDialog(
              context,
              sessions: sessions,
              workspace: _state,
              area: area,
            ),
          ),
        _Item(
          group: 'Workspace',
          icon: LucideIcons.upload,
          label: 'Import…',
          detail: 'in ${_nameOf(area)}',
          run: () =>
              pickImport(Navigator.of(context).context, _state, area: area),
        ),
      ],
      _Item(
        group: 'Workspace',
        icon: LucideIcons.clock,
        label: 'History',
        run: () async =>
            _state.history.value = (block: null, name: '', page: null),
      ),
      _Item(
        group: 'Workspace',
        icon: LucideIcons.zap,
        label: 'Automations',
        run: () async => widget.onAutomations(),
      ),
      if (views != null)
        _Item(
          group: 'This Page',
          icon: LucideIcons.clock,
          label: 'Page history',
          run: () async => _state.pageHistory.value = views.page,
        ),
      _Item(
        group: 'Workspace',
        icon: LucideIcons.settings,
        label: 'Settings',
        keys: Keymap.of(context).label(.settings),
        run: () async => widget.onSettings(),
      ),
    ].where((item) => item.label.toLowerCase().contains(filter)).toList();
  }

  List<_Item> _asks(String typed) {
    final page = _storedPage?.page;
    final title = page == null
        ? null
        : _titleOf(page).replaceAll(RegExp(r'[\[\]]'), '');
    final wanted = typed.toLowerCase();
    final named = wanted.startsWith('ask')
        ? widget.agents.where(
            (agent) => [
              agent.name,
              ?agent.slug,
            ].any((name) => 'ask $name'.toLowerCase().startsWith(wanted)),
          )
        : const <AskAgent>[];
    return named.isNotEmpty
        ? [for (final agent in named) _ask(agent, '', page, title)]
        : [for (final agent in widget.agents) _ask(agent, typed, page, title)];
  }

  _Item _ask(AskAgent agent, String question, String? page, String? title) {
    final link = page == null ? '' : '[$title]($pageLink$page) ';
    final detail = [
      if (agent.slug case final slug? when slug != agent.name) slug,
      if (question.isNotEmpty) '“$question”',
      if (title != null) 'about $title',
    ].join(' · ');
    return _Item(
      group: 'Ask',
      icon: agent.icon,
      label: 'Ask ${agent.name}',
      detail: detail.isEmpty ? null : detail,
      run: () => agent.ask('$link$question'),
    );
  }

  Future<void> _addApp(PageViews views, WorkspaceState state) async {
    final app = await pickApp(
      Navigator.of(context).context,
      state,
      page: views.page,
    );
    if (app == null) return;
    await views.addAppView(app, await _after(views));
  }

  Future<void> _add(SlashCommand command) async {
    final views = _state.currentPage.value;
    if (views == null) return;
    final state = _state;
    if (command.block == .app) return _addApp(views, state);
    final picked = command.block == .database
        ? await pickTable(
            Navigator.of(context).context,
            state,
            command.layout,
            page: views.page,
          )
        : null;
    if (command.block == .database && picked == null) return;
    final after = await _after(views);
    Future<BridgeApplied> add(BridgeMutationKind kind) =>
        views.addBlock(kind, after, text: '');
    try {
      switch (command) {
        case SlashCommand(:final template?):
          await views.insertTemplate(template, after);
        case SlashCommand(block: .database, :final layout):
          await views.addTable(picked, layout, after);
        case SlashCommand(:final block) when addedBlocks[block] != null:
          await add(addedBlocks[block]!);
        case SlashCommand(block: .media):
          final files = await MediaPlatform.pickFiles();
          if (files.isNotEmpty) await addMedia(views, files, after: after);
        case SlashCommand(block: final kind?)
            when kind == .code || kind == .math:
          final added = await add(.addSection);
          await views.write(
            mutation(
              kind == .code ? .turnIntoCode : .turnIntoMath,
              page: views.page,
              view: added.view,
            ),
            const [],
          );
        case SlashCommand(:final style):
          final added = await add(.addSection);
          if (style != null && style != .paragraph) {
            await views.write(
              mutation(
                .editSection,
                page: views.page,
                block: added.block,
                edits: [
                  BridgeSectionEdit(
                    kind: .style,
                    at: 0,
                    end: 0,
                    text: '',
                    style: style,
                    marks: const [],
                    level: 0,
                  ),
                ],
              ),
              const [],
            );
          }
      }
    } on Object catch (error) {
      state.report('Liquid could not add the Block: $error');
    }
  }

  List<_Item> _threads(String needle) => [
    for (final thread in widget.threads())
      if (thread.title.toLowerCase().contains(needle))
        _Item(
          group: 'Threads',
          icon: LucideIcons.messagesSquare,
          label: thread.title,
          detail: thread.project,
          run: thread.open,
        ),
  ];

  List<_Item> _inMessages(String needle) {
    final threads = {
      for (final thread in widget.threads())
        if (!thread.title.toLowerCase().contains(needle)) thread.listed: thread,
    };
    return [
      for (final found
          in _messages?.among(threads.keys) ?? const <MessageMatch>[])
        _Item(
          group: 'In messages',
          icon: LucideIcons.messagesSquare,
          label: found.listed.thread.title,
          detail: found.match.snippet,
          run: () async {
            _messages?.open(found);
            await threads[found.listed]!.open();
          },
        ),
    ];
  }

  List<_Item> _mentions(String needle) => [
    for (final agent in widget.agents)
      if ([
        agent.name,
        ?agent.slug,
      ].any((name) => name.toLowerCase().contains(needle)))
        _Item(
          group: 'Agents',
          icon: agent.icon,
          label: agent.name,
          detail: agent.slug == agent.name ? null : agent.slug,
          run: () => agent.ask(''),
        ),
    ..._threads(needle),
  ];

  List<_Item> _opens(String? needle) => [
    for (final open in widget.opens())
      if (needle == null
          ? open.always
          : open.label.toLowerCase().contains(needle))
        _Item(
          group: 'Open',
          icon: open.icon,
          label: open.label,
          detail: open.detail,
          run: open.run,
        ),
  ];

  List<_Item> _items() {
    final typed = _text.text;
    if (typed.startsWith('@')) {
      return _mentions(typed.substring(1).trim().toLowerCase());
    }
    if (typed.startsWith('>')) {
      final question = typed.substring(1).trim();
      return [..._actions(question.toLowerCase()), ..._asks(question)];
    }
    if (typed.startsWith('/')) {
      final views = _state.currentPage.value;
      if (views == null) return const [];
      final title = _titleOf(views.page);
      final commands =
          slashCommandsFor(
            typed.substring(1).trim(),
            templates: [
              for (final template in _state.templates.listed)
                if (template.id != views.page) template,
            ],
          ).where(
            (command) =>
                command.block != null ||
                command.template != null ||
                command.style == .paragraph,
          );
      return [
        for (final command in commands)
          _Item(
            group: 'Add to $title, below the selection',
            icon: command.icon,
            label: command.label,
            detail: command.description,
            run: () => _add(command),
          ),
      ];
    }
    if (typed.trim().isNotEmpty) {
      final tables = {for (final table in _state.tables.value) table.id: table};
      final needle = typed.trim().toLowerCase();
      final opened = {for (final open in widget.opens()) ?open.id};
      final finds = widget.finds(typed);
      return [
        for (final find in finds)
          _Item(
            group: find.group,
            icon: find.icon,
            label: find.label,
            detail: find.detail,
            keys: null,
            run: find.run,
          ),
        if (finds.isNotEmpty) ..._asks(typed.trim()).take(1),
        ..._opens(needle),
        for (final found
            in _found.$1 == typed ? _found.$2 : const <RepositoryFind>[])
          _Item(
            group: found.source.name,
            icon: found.row is PullRequestRow
                ? LucideIcons.gitPullRequest
                : LucideIcons.circleDot,
            label: found.row.title,
            detail: switch (found.row) {
              PullRequestRow(:final summary) => '#${summary.number}',
              IssueRow(:final summary) => summary.displayKey,
              _ => null,
            },
            run: () async {
              _state.open.value = .repository(
                found.area,
                found.source.id,
                found.list,
                peek: found.row,
              );
            },
          ),
        for (final hit in _hits.$1 == typed ? _hits.$2 : const <BridgeHit>[])
          if (!(hit.found == .page && opened.contains(hit.id)))
            switch (hit.found) {
              .page => _Item(
                group: 'Pages',
                icon: _state.iconOf(hit.id),
                label: titled(hit.text),
                detail: _nameOf(_state.areaOfPage(hit.id)),
                run: () => _openPage(hit.id),
              ),
              .table => _Item(
                group: 'Tables',
                icon: switch (tables[hit.id]?.icon) {
                  final icon? when icon.isNotEmpty => icon,
                  _ => LucideIcons.table,
                },
                label: titled(hit.text),
                detail: 'Table',
                run: () async {
                  if (tables.containsKey(hit.id)) _state.openTable(hit.id);
                },
              ),
              .source => _Item(
                group: 'Sources',
                icon: sourceIcon(
                  hit.text,
                  folder: _sourceOf(hit.id)?.source.kind == .folder,
                ),
                label: hit.text,
                detail: _nameOf(_sourceOf(hit.id)?.area),
                run: () async {
                  if (_sourceOf(hit.id) case final found?) {
                    _state.open.value = .ofSource(
                      found.area,
                      hit.id,
                      found.source.kind,
                    );
                  }
                },
              ),
              .text when hit.rowPage != null => _Item(
                group: 'Text',
                icon: LucideIcons.fileText,
                label: titled(hit.rowPage!.title),
                detail: '${_inTable(hit.rowPage!)} · “${hit.text}”',
                run: () => _openHit(hit),
              ),
              .text => _Item(
                group: 'Text',
                icon: LucideIcons.text,
                label: hit.text,
                detail: hit.page == null ? null : _titleOf(hit.page!),
                run: () => _openHit(hit),
              ),
              .row
                  when hit.shownId != null && hit.rowPage != null ||
                      (hit.rowPage?.written ?? false) =>
                _Item(
                  group: 'Rows',
                  icon: LucideIcons.fileText,
                  lead: hit.shownId,
                  label: titled(hit.rowPage!.title),
                  detail: _inTable(hit.rowPage!),
                  run: () async => _state.openRowPage(hit.rowPage!),
                ),
              .row => _Item(
                group: 'Rows',
                icon: LucideIcons.table,
                label: hit.text,
                detail: 'Row in ${_tableNameOf(hit.id)}',
                run: () async {
                  final [table, row] = hit.id.split('/');
                  if (tables.containsKey(table)) {
                    _state.openTable(table, row: row);
                  }
                },
              ),
              .comment => _Item(
                group: 'Text',
                icon: LucideIcons.messageCircle,
                label:
                    'Comment on ${hit.rowPage == null ? _titleOf(hit.page!) : titled(hit.rowPage!.title)}',
                detail: '${_authorOf(hit)} · “${hit.text}”',
                run: () => _openHit(hit),
              ),
              .media => _Item(
                group: 'Media',
                icon: LucideIcons.image,
                label: hit.text,
                detail: hit.page == null ? null : _titleOf(hit.page!),
                run: () => _openHit(hit),
              ),
            },
        ..._threads(needle),
        ..._inMessages(needle),
      ];
    }
    return [
      for (final page
          in _state.recent.value
              .where((page) => _state.areaOfPage(page) != null)
              .take(3))
        _Item(
          group: 'Recent',
          icon: _state.rowPages[page] == null
              ? _state.iconOf(page)
              : LucideIcons.fileText,
          label: _titleOf(page),
          detail: switch (_state.rowPages[page]) {
            final place? => _inTable(place),
            null => _nameOf(_state.areaOfPage(page)),
          },
          run: () => _openPage(page),
        ),
      ..._opens(null),
      ..._actions(''),
    ];
  }

  void _close() => widget.onClose();

  Future<void> _run(_Item item) async {
    if (item.disabled != null) return;
    _taken = true;
    _close();
    await item.run();
  }

  Picker _picker(List<_Item> items, {Map<int, MenuEntry> before = const {}}) =>
      Picker(
        count: items.length,
        chosen: _chosen,
        onChoose: (index) => setState(() => _chosen = index),
        onTake: (index) => unawaited(_run(items[index])),
        before: before,
        field: _text,
        onEscape: _close,
      );

  Widget _icon(Object icon, Color color) => switch (icon) {
    final IconData icon => Icon(icon, size: WsMetrics.iconMd, color: color),
    final TumbledGlyph glyph => Tumbled(
      glyph,
      size: WsMetrics.iconMd,
      color: color,
    ),
    final icon => SizedBox(
      width: WsMetrics.iconMd,
      child: Center(
        child: PageIcon('$icon', size: WsMetrics.iconMd, color: color),
      ),
    ),
  };

  Widget _placeholder(BuildContext context) {
    final ws = context.ws;
    const prefix = TextStyle(fontWeight: WsMetrics.fwSemibold);
    return Text.rich(
      TextSpan(
        style: _query.copyWith(color: ws.textPlaceholder),
        children: [
          const TextSpan(text: 'Search or ask Tide. '),
          TextSpan(
            text: '/',
            style: prefix.copyWith(color: ws.text),
          ),
          const TextSpan(text: ' blocks, '),
          TextSpan(
            text: '>',
            style: prefix.copyWith(color: ws.text),
          ),
          const TextSpan(text: ' actions, '),
          TextSpan(
            text: '@',
            style: prefix.copyWith(color: ws.text),
          ),
          const TextSpan(text: ' people and agents'),
        ],
      ),
      maxLines: 1,
      overflow: .ellipsis,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final items = _items();
    final typed = _text.text;
    final loading = _searchable(typed) && _hits.$1 != typed;
    final before = <int, MenuEntry>{};
    String? group;
    for (final (index, item) in items.indexed) {
      if (item.group != group) {
        group = item.group;
        before[index] = MenuHeading(item.group);
      }
    }
    if (loading) before[items.length] = const MenuWidget(LoadingRow());
    final choices = _picker(items, before: before);
    return CallbackShortcuts(
      bindings: {const SingleActivator(.escape): _close},
      child: Stack(
        children: [
          Positioned.fill(
            child: GestureDetector(behavior: .opaque, onTap: _close),
          ),
          Align(
            alignment: .topCenter,
            child: Padding(
              padding: const .only(top: _top),
              child: Focus(
                onKeyEvent: (_, event) => choices.key(event),
                child: FloatingPanel(
                  key: const Key('command center'),
                  width: _width,
                  constraints: const BoxConstraints(maxHeight: 520),
                  child: Material(
                    type: .transparency,
                    child: Column(
                      mainAxisSize: .min,
                      crossAxisAlignment: .stretch,
                      children: [
                        Container(
                          padding: const .all(WsMetrics.space2 + menuInset),
                          decoration: BoxDecoration(
                            border: Border(
                              bottom: BorderSide(color: ws.glassRim),
                            ),
                          ),
                          child: WithoutKeys(
                            builder: (keys) => TextField(
                              controller: _text,
                              focusNode: _focus,
                              style: _query.copyWith(color: ws.text),
                              decoration: .collapsed(
                                hintText: null,
                                hint: _placeholder(context),
                              ),
                              inputFormatters: [keys],
                              contextMenuBuilder: keys.menu,
                            ),
                          ),
                        ),
                        if (items.isNotEmpty || loading)
                          Flexible(
                            child: choices.menu((index, take) {
                              final item = items[index];
                              return MenuRow(
                                leading: _icon(item.icon, ws.textMuted),
                                lead: item.lead,
                                label: item.label,
                                detail: item.detail,
                                trailing: item.keys == null
                                    ? null
                                    : Text(
                                        item.keys!,
                                        style: compactStyle(ws.textFaint),
                                      ),
                                onTap: item.disabled == null ? take : null,
                                disabledReason: item.disabled,
                              );
                            }),
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
