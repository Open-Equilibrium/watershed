import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../agent/mention_menu.dart';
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
import 'cell_values.dart' show dateText, shownDays;
import 'table_cells.dart' show daysLocale;
import 'block_insert.dart';
import 'history_words.dart' show agentName;
import 'lookup.dart';
import 'markdown_export.dart';
import 'media_block.dart';
import 'page_icon.dart';
import 'page_views.dart';
import 'repository_add_dialog.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_search.dart';
import 'section/page_outline.dart';
import 'section/section_links.dart' show pageLink;
import 'slash_commands.dart';
import 'source_kind.dart' show sourceIcon;
import 'table_pickers.dart';
import 'workspace_state.dart';
import '../owns.dart';

const _width = 560.0;
const _top = 64.0;
const _shown = 8;
const _pause = Duration(milliseconds: 120);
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

class const CommandItem({
  final String? id,
  required final String group,
  required final Object icon,
  required final String label,
  final TextRange? mark,
  final String? lead,
  final String? detail,
  final String? keys,
  required final Future<void> Function() run,
  final String? disabled,
  final bool searched = false,
  final bool always = false,
  final String also = '',
}) {
  (String, String, String?) get identity => (group, label, id ?? detail);

  bool finds(String typed) => '${label.toLowerCase()}\n$also'.contains(typed);
}

typedef CommandThread = ({
  HostThread listed,
  String title,
  String project,
  Future<void> Function() open,
});

List<CommandThread> _noThreads() => const [];

List<CommandItem> _noItems() => const [];

List<CommandItem> _noFinds(String _) => const [];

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
  final List<CommandItem> Function() actions = _noItems,
  final List<CommandItem> Function() opens = _noItems,
  final List<CommandItem> Function(String typed) finds = _noFinds,
  final RepositoryReads? reads,
}) extends StatefulWidget {
  @override
  State<CommandCenter> createState() => _CommandCenterState();
}

bool _searchable(String typed) =>
    typed.trim().isNotEmpty && !_prefixes.any(typed.startsWith);

class _CommandCenterState() extends State<CommandCenter> with Owns {
  late final _text = own(TextEditingController());
  late final _focus = own(FocusNode(debugLabel: 'Command Center'));
  final _before = FocusManager.instance.primaryFocus;
  var _taken = false;
  (String, List<BridgeHit>) _hits = ('', const []);
  (String, List<RepositoryFind>) _found = ('', const []);
  (String, String, String?)? _chosen;
  String? _problem;
  String _asked = '';
  Timer? _settle;
  Timer? _replaced;
  int _searches = 0;
  int _local = 0;
  final _areas = <String>{};
  MessageSearch? _messages;

  WorkspaceState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    _text.addListener(_typed);
    listen(_state.rowPages, _redraw);
    listen(_state.rowPages.tableChanges, _refresh);
    listen(_state.areas, _watchPages);
    _watchPages();
    unawaited(
      _storedPage?.outline.read().then((_) {
        if (mounted) _redraw();
      }),
    );
    unawaited(_state.findRecentRows());
    if (widget.sessions case final sessions?) {
      _messages = own(MessageSearch(sessions))..addListener(_redraw);
    }
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _settle?.cancel();
    _replaced?.cancel();
    super.dispose();
    if (_before case final before?
        when !_taken && (before.context?.mounted ?? false)) {
      before.requestFocus();
    }
  }

  void _redraw() => setState(() {});

  void _watchPages() {
    for (final area in _state.areas.value) {
      if (_areas.add(area.id)) listen(_state.pages(area.id), _refresh);
    }
    _refresh();
  }

  void _refresh() {
    if (_searchable(_asked) && !(_settle?.isActive ?? false)) {
      unawaited(_searchWorkspace(_asked));
    }
  }

  void _typed() {
    final typed = _text.text;
    if (typed == _asked) return;
    _asked = typed;
    _searches++;
    _local++;
    setState(() {
      _chosen = null;
      _problem = null;
      _hits = ('', const []);
      _found = ('', const []);
    });
    _messages?.search(_searchable(typed) ? typed : '');
    _settle?.cancel();
    if (!_searchable(typed)) return;
    _settle = Timer(_pause, () => _search(typed));
  }

  Future<void> _searchWorkspace(String typed) async {
    final search = ++_local;
    try {
      final hits = (await _state.read(
        query(.search, search: typed, limit: _shown),
      )).hits;
      if (mounted && search == _local) {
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
    } on Object catch (error) {
      if (mounted && search == _local) {
        setState(() {
          _hits = (typed, const []);
          _problem = 'Could not search the Workspace: $error';
        });
      }
    }
  }

  Future<void> _search(String typed) async {
    final search = _searches;
    await _searchWorkspace(typed);
    bool current() => mounted && search == _searches;
    if (!current()) return;
    try {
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
      }
      if (current()) setState(() => _found = (typed, found));
    } on Object catch (error) {
      if (current()) {
        setState(() => _problem ??= 'Could not search repositories: $error');
      }
    }
  }

  late final RepositoryReads? _reads =
      widget.reads ??
      switch (widget.sessions) {
        final sessions? => SessionRepositoryReads(sessions),
        null => null,
      };

  String _titleOf(String page) => titled(_state.titleOf(page));

  bool _currentPage(BridgeHit hit) =>
      _state.areaOfPage(hit.id) != null && _state.titleOf(hit.id) == hit.text;

  Future<void> _openPage(String page) => _state.openPageById(page);

  CommandItem _textHit(BridgeHit hit, String typed) {
    final tokens = RegExp(r'[\p{L}\p{N}]+', unicode: true);
    final words = tokens.allMatches(foldText(typed)).map((m) => m[0]!).toList();
    PageMatch? hitLine;
    for (final line in hit.text.split('\n')) {
      for (final token in tokens.allMatches(foldText(line))) {
        final word = words.where(token[0]!.startsWith).firstOrNull;
        if (word == null) continue;
        hitLine = (
          line: line,
          word: TextRange(start: token.start, end: token.end),
        );
        break;
      }
      if (hitLine != null) break;
    }
    final line = hitLine?.line ?? hit.text;
    final range = hitLine?.word;
    final start = range == null || range.start <= 16 ? 0 : range.start - 16;
    final label = start == 0 ? line : '…${line.substring(start)}';
    final shift = start == 0 ? 0 : start - 1;
    return CommandItem(
      id: hit.id,
      group: 'Text',
      icon: LucideIcons.text,
      label: label,
      mark: range == null
          ? null
          : TextRange(start: range.start - shift, end: range.end - shift),
      detail: hit.rowPage != null
          ? '${titled(hit.rowPage!.title)} · ${_inTable(hit.rowPage!)}'
          : hit.page == null
          ? null
          : _titleOf(hit.page!),
      run: () => _openHit(hit, find: hitLine),
    );
  }

  Future<void> _openHit(BridgeHit hit, {PageMatch? find}) async {
    final page = hit.page;
    if (page == null) return;
    await _state.openPassage(
      page,
      hit.id,
      comment: hit.found == .comment,
      find: find,
    );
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

  List<CommandItem> _actions(String filter) {
    final views = _storedPage;
    return [
      for (final action in widget.actions())
        if (!action.searched || filter.isNotEmpty) action,
      if (views != null)
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.layoutGrid,
          label: 'Arrange',
          run: () async => views.startArranging(),
        ),
      CommandItem(
        group: 'Workspace',
        icon: LucideIcons.filePlus,
        label: 'New Page',
        detail: _areaName == null ? null : 'in $_areaName',
        keys: Keymap.of(context).label(.newPage),
        run: () async => widget.onNewPage(),
      ),
      if (_state.open.value case final open?
          when _state.favorites.accepts(open))
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.star,
          label: _state.favorites.action(open).label,
          run: () async => _state.favorites.action(open).onSelected(),
        ),
      if (views != null && _state.rowPages[views.page] == null)
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.copy,
          label: 'Duplicate Page',
          run: () => _state.duplicatePage(views.page),
        ),
      if (views != null &&
          _state.templates.holdingPage(views.page) != views.page)
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.filePlus,
          label: 'Save as template',
          run: () => _state.templates.save(views.page),
        ),
      if (_sourceArea case final area?)
        for (final template in _state.templates.listed)
          CommandItem(
            group: 'Workspace',
            icon: LucideIcons.layoutGrid,
            label: 'New Page from “${titled(template.title)}”',
            detail: 'Template',
            run: () => _state.templates.make(area, template),
          ),
      if (views != null)
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.fileText,
          label: 'Export…',
          run: () => exportPage(context, _state, views.page),
        ),
      if (_sourceArea case final area?) ...[
        CommandItem(
          group: 'Workspace',
          icon: LucideIcons.folderOpen,
          label: 'Add Source…',
          detail: 'in ${_nameOf(area)}',
          run: () => _state.pickSource(area),
        ),
        if (SourcePlatform.separateFolders)
          CommandItem(
            group: 'Workspace',
            icon: LucideIcons.folderOpen,
            label: 'Add folder Source…',
            detail: 'in ${_nameOf(area)}',
            run: () => _state.pickSource(area, folder: true),
          ),
        if (widget.sessions case final sessions?)
          CommandItem(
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
        CommandItem(
          group: 'Workspace',
          icon: LucideIcons.upload,
          label: 'Import…',
          detail: 'in ${_nameOf(area)}',
          run: () =>
              pickImport(Navigator.of(context).context, _state, area: area),
        ),
      ],
      CommandItem(
        group: 'Workspace',
        icon: LucideIcons.clock,
        label: 'History',
        run: () async =>
            _state.history.value = (block: null, name: '', page: null),
      ),
      CommandItem(
        group: 'Workspace',
        icon: LucideIcons.zap,
        label: 'Automations',
        also: 'new automation scheduled tasks',
        run: () async => widget.onAutomations(),
      ),
      if (views != null)
        CommandItem(
          group: 'This Page',
          icon: LucideIcons.clock,
          label: 'Page history',
          run: () async => _state.showHistory(views.page),
        ),
      CommandItem(
        group: 'Workspace',
        icon: LucideIcons.settings,
        label: 'Settings',
        keys: Keymap.of(context).label(.settings),
        run: () async => widget.onSettings(),
      ),
    ].where((item) => item.finds(filter)).toList();
  }

  List<CommandItem> _asks(String typed) {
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

  CommandItem _ask(
    AskAgent agent,
    String question,
    String? page,
    String? title,
  ) {
    final link = page == null ? '' : '[$title]($pageLink$page) ';
    final detail = [
      if (agent.slug case final slug? when slug != agent.name) slug,
      if (question.isNotEmpty) '“$question”',
      if (title != null) 'about $title',
    ].join(' · ');
    return CommandItem(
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
    await BlockInsertion(views, await _after(views)).add(.addAppView, app: app);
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
    final place = BlockInsertion(views, after);
    try {
      switch (command) {
        case SlashCommand(:final template?):
          await views.insertTemplate(template, after);
        case SlashCommand(block: .database, :final layout):
          await place.add(.addDatabaseBlock, picked: picked, layout: layout);
        case SlashCommand(:final block) when addedBlocks[block] != null:
          await place.add(addedBlocks[block]!);
        case SlashCommand(block: .media):
          final files = await MediaPlatform.pickFiles();
          if (files.isNotEmpty) await addMedia(place, files);
        case SlashCommand(block: final kind?)
            when kind == .code || kind == .math:
          final added = await place.add(.addSection);
          await views.write(
            mutation(
              kind == .code ? .turnIntoCode : .turnIntoMath,
              page: views.page,
              view: added.view,
            ),
            const [],
          );
        case SlashCommand(:final style):
          final added = await place.add(.addSection);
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

  List<CommandItem> _threads(String needle) => [
    for (final thread in widget.threads())
      if (thread.title.toLowerCase().contains(needle))
        CommandItem(
          id: thread.listed.key.toString(),
          group: 'Threads',
          icon: LucideIcons.messagesSquare,
          label: thread.title,
          detail: thread.project,
          run: thread.open,
        ),
  ];

  List<CommandItem> _inMessages(String needle) {
    final threads = {
      for (final thread in widget.threads())
        if (!thread.title.toLowerCase().contains(needle)) thread.listed: thread,
    };
    return [
      for (final found
          in _messages?.among(threads.keys) ?? const <MessageMatch>[])
        CommandItem(
          id: found.listed.key.toString(),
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

  List<CommandItem> _mentions(String needle) => [
    for (final agent in widget.agents)
      if (matchesMention(needle, agent.name, agent.slug))
        CommandItem(
          group: 'Agents',
          icon: agent.icon,
          label: agent.name,
          detail: agent.slug == agent.name ? null : agent.slug,
          run: () => agent.ask(''),
        ),
    ..._threads(needle),
  ];

  List<CommandItem> _opens(String? needle) => [
    for (final open in widget.opens())
      if (needle == null
          ? open.always
          : open.label.toLowerCase().contains(needle))
        open,
  ];

  String _rowLabel(BridgeHit hit) {
    if (hit.dates.isEmpty) return hit.text;
    final days = shownDays(daysLocale(context));
    final label = StringBuffer();
    var last = 0;
    for (var i = 0; i < hit.dates.length; i += 2) {
      final start = hit.dates[i];
      final end = hit.dates[i + 1];
      label
        ..write(hit.text.substring(last, start))
        ..write(dateText(hit.text.substring(start, end), days));
      last = end;
    }
    return (label..write(hit.text.substring(last))).toString();
  }

  List<CommandItem> _items() {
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
          CommandItem(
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
        if (_state.currentPage.value case final views?)
          for (final h
              in views.outline.headings
                  .where((h) => h.title.toLowerCase().contains(needle))
                  .take(5))
            CommandItem(
              group: 'This Page',
              icon: LucideIcons.listOrdered,
              id: '${h.view}:${h.line}',
              label: h.title,
              detail: 'Heading',
              run: () async => views.outline.jump(h),
            ),
        ...finds,
        if (finds.isNotEmpty) ..._asks(typed.trim()).take(1),
        ..._opens(needle),
        for (final found
            in _found.$1 == typed ? _found.$2 : const <RepositoryFind>[])
          CommandItem(
            id: '${found.source.id}:${found.row.target}',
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
          if (hit.found != .page ||
              !opened.contains(hit.id) && _currentPage(hit))
            switch (hit.found) {
              .page => CommandItem(
                id: hit.id,
                group: 'Pages',
                icon: _state.iconOf(hit.id),
                label: titled(hit.text),
                detail: _nameOf(_state.areaOfPage(hit.id)),
                run: () async {
                  if (_currentPage(hit)) await _openPage(hit.id);
                },
              ),
              .table => CommandItem(
                id: hit.id,
                group: 'Tables',
                icon: switch (tables[hit.id]?.icon) {
                  final icon? when icon.isNotEmpty => icon,
                  _ => LucideIcons.table,
                },
                label: titled(hit.text),
                detail: tables[hit.id] == null
                    ? ''
                    : _state.tablePath(tables[hit.id]!),
                run: () async {
                  if (tables.containsKey(hit.id)) _state.openTable(hit.id);
                },
              ),
              .source => CommandItem(
                id: hit.id,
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
              .text => _textHit(hit, typed),
              .row
                  when hit.shownId != null && hit.rowPage != null ||
                      (hit.rowPage?.written ?? false) =>
                CommandItem(
                  id: hit.id,
                  group: 'Rows',
                  icon: LucideIcons.fileText,
                  lead: hit.shownId,
                  label: titled(hit.rowPage!.title),
                  detail: _inTable(hit.rowPage!),
                  run: () async => _state.openRowPage(hit.rowPage!),
                ),
              .row => CommandItem(
                id: hit.id,
                group: 'Rows',
                icon: LucideIcons.table,
                label: _rowLabel(hit),
                detail: 'Row in ${_tableNameOf(hit.id)}',
                run: () async {
                  final [table, row] = hit.id.split('/');
                  if (tables.containsKey(table)) {
                    _state.openTable(table, row: row);
                  }
                },
              ),
              .comment => CommandItem(
                id: hit.id,
                group: 'Text',
                icon: LucideIcons.messageCircle,
                label:
                    'Comment on ${hit.rowPage == null ? _titleOf(hit.page!) : titled(hit.rowPage!.title)}',
                detail: '${_authorOf(hit)} · “${hit.text}”',
                run: () => _openHit(hit),
              ),
              .media => CommandItem(
                id: hit.id,
                group: 'Media',
                icon: LucideIcons.image,
                label: hit.text,
                detail: hit.page == null ? null : _titleOf(hit.page!),
                run: () => _openHit(hit),
              ),
            },
        ..._threads(needle),
        ..._inMessages(needle),
        if (_hits.$1 == typed) ..._actions(needle),
      ];
    }
    return [
      for (final page
          in _state.recent.value
              .where((page) => _state.areaOfPage(page) != null)
              .take(3))
        CommandItem(
          id: page,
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

  Future<void> _run(CommandItem item) async {
    if (item.disabled != null) return;
    _taken = true;
    _close();
    await item.run();
  }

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
    final problem =
        _problem ??
        ((_messages?.failed ?? false) ? 'Could not search messages' : null);
    int selected() => items.indexWhere((item) => item.identity == _chosen);
    final at = selected();
    if (at < 0 && _chosen != null) {
      _replaced?.cancel();
      _replaced = Timer(_pause, () {});
    }
    final chosen = at < 0 ? 0 : at;
    _chosen = items.elementAtOrNull(chosen)?.identity;
    final choices = mentionPicker(
      items,
      chosen,
      (index) => setState(() => _chosen = items[index].identity),
      (item) => unawaited(_run(item)),
      (item) => item.group,
      field: _text,
      close: _close,
      loading: loading,
    );
    return CallbackShortcuts(
      bindings: {const SingleActivator(.escape): _close},
      child: Stack(
        children: [
          Positioned.fill(child: CloseArea(onClose: _close)),
          Align(
            alignment: .topCenter,
            child: Padding(
              padding: const .only(top: _top),
              child: Focus(
                onKeyEvent: (_, event) {
                  if ((_replaced?.isActive ?? false) &&
                      (event.logicalKey == .enter ||
                          event.logicalKey == .numpadEnter)) {
                    return .handled;
                  }
                  if (typed != _text.text) return .ignored;
                  return choices.key(event, current: selected());
                },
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
                            builder: (keys) => Semantics(
                              label: 'Search, run or ask',
                              child: TextField(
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
                        ),
                        if (problem != null)
                          WarningNotice(problem, danger: true),
                        if (items.isEmpty && !loading && problem == null)
                          Padding(
                            padding: const .all(WsMetrics.space3),
                            child: Text(
                              'No results',
                              style: compactStyle(ws.textMuted),
                            ),
                          )
                        else
                          Flexible(
                            child: choices.menu(
                              (index, take) {
                                final item = items[index];
                                if (item.mark case final mark?) {
                                  return MenuRow.custom(
                                    label: item.label,
                                    leading: _icon(item.icon, ws.textMuted),
                                    child: MenuLabel(
                                      item.label,
                                      detail: item.detail,
                                      mark: mark,
                                    ),
                                    onTap: take,
                                  );
                                }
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
                              },
                              resetOn: Object.hashAll(
                                items.map((item) => item.identity),
                              ),
                            ),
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
