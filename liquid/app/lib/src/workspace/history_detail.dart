import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../addressed_text.dart';
import '../controls.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'condition_text.dart';
import 'history_line.dart';
import 'history_ways.dart' show HistoryProblem;
import 'history_words.dart';
import 'lookup.dart';
import 'page_view.dart';
import 'region.dart';
import 'row_page.dart';
import 'workspace_state.dart';

const _shownChanges = 50;
const _slim = 480.0;

typedef VersionShown = ({
  WorkspaceState state,
  String page,
  List<BridgeObjectChange> marks,
});

class HistoryDetailState(
  final WorkspaceState _state, {
  required var bool _onPage,
}) extends ChangeNotifier {
  String? _page;
  HistoryLine? line;
  List<BridgeObjectChange>? changes;
  VersionShown? shown;
  var comparing = false;
  var newest = false;
  var ready = false;
  var _unmade = false;
  String? problem;
  var _wanted = 0;
  var _loading = false;
  var _disposed = false;
  var _grows = false;

  bool get onPage => _onPage && whyNoPage == null;

  String? get page => _page ?? line?.first.page;

  String? get whyNoPage {
    final line = this.line;
    if (line == null) return null;
    final entry = line.first;
    if (entry.purged) return 'Its content was deleted for good';
    if (entry.deletedTable != null) {
      return 'The Table is deleted, so there is no Page to show';
    }
    if (entry.stopped != null) return 'This run changed no Page';
    final page = this.page;
    if (page != null) {
      return changes == null || _state.areaOfPage(page) != null
          ? (_unmade ? 'There is no version of the Page from then' : null)
          : 'The Page is deleted, so it cannot be shown';
    }
    final inTable = changes?.any((change) => change.place.row != null) ?? false;
    return inTable
        ? 'This change is in a Table, not on one Page'
        : 'This change is on no Page';
  }

  Future<void> choose(
    HistoryLine? line,
    String? page, {
    bool grows = false,
  }) async {
    final kept = this.line;
    if (!_grows &&
        line?.id == kept?.id &&
        line?.actions.length == kept?.actions.length &&
        page == _page) {
      this.line = line;
      return notifyListeners();
    }
    this.line = line;
    _page = page;
    changes = null;
    _unmade = false;
    ready = false;
    _grows = grows;
    await _load();
  }

  void show({required bool onPage}) {
    _onPage = onPage;
    comparing = false;
    unawaited(_load());
  }

  void compare() {
    comparing = !comparing;
    unawaited(_load());
  }

  void again() => unawaited(_load());

  Future<void> _load() async {
    _wanted++;
    ready = false;
    problem = null;
    notifyListeners();
    if (_loading) return;
    _loading = true;
    for (var turn = 0; turn != _wanted && !_disposed;) {
      turn = _wanted;
      try {
        await _read(turn);
      } on Object catch (error) {
        if (turn != _wanted || _disposed) continue;
        problem = '$error';
        notifyListeners();
      }
    }
    _loading = false;
  }

  bool _left(int turn) => turn != _wanted || _disposed;

  Future<void> _read(int turn) async {
    final line = this.line;
    if (line == null || _grows) return;
    final page = this.page;
    if (page != null && _state.areaOfPage(page) == null) {
      await _state.rowPages.find(page);
    }
    final workspace = _state.workspace;
    final shows = onPage && page != null && _state.areaOfPage(page) != null;
    final version = shows
        ? await workspace.preview(
            page: page,
            to: line.actions.first,
            of: comparing ? null : line.actions,
          )
        : null;
    if (_left(turn)) return version?.workspace.dispose();
    if (version != null && version.newest && comparing) {
      comparing = false;
      version.workspace.dispose();
      return _read(turn);
    }
    final changes =
        this.changes ??
        (comparing ? null : version?.changes) ??
        await workspace.entryChanges(actions: line.actions);
    if (_left(turn)) return version?.workspace.dispose();
    this.changes = changes;
    if (version == null) {
      _unmade = shows;
      return notifyListeners();
    }
    final preview = WorkspaceState(
      version.workspace,
      weekBegins: _state.weekBegins,
    );
    await preview.start(show: false);
    if (_state.rowPages[page!] case final row?) {
      await preview.rowPages.read(row.table, row.row);
    }
    if (_left(turn)) return unawaited(_close(preview));
    final old = shown;
    shown = (state: preview, page: page, marks: version.changes);
    newest = version.newest;
    ready = true;
    notifyListeners();
    unawaited(_close(old?.state));
  }

  Future<void> _close(WorkspaceState? preview) async {
    if (preview == null) return;
    await WidgetsBinding.instance.endOfFrame;
    await preview.dispose();
    preview.workspace.dispose();
  }

  @override
  void dispose() {
    _disposed = true;
    unawaited(_close(shown?.state));
    super.dispose();
  }
}

class const HistoryDetail({
  super.key,
  required final HistoryDetailState detail,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final ValueChanged<HistoryLine> onKeep,
  required final ValueChanged<HistoryLine> onRevert,
  required final void Function(HistoryLine line, String page) onRestore,
  required final ValueChanged<BridgeEntry> onDeleteForGood,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: detail,
    builder: (context, _) {
      final line = detail.line;
      if (line == null) return const SizedBox.shrink();
      return LayoutBuilder(
        builder: (context, box) {
          final slim = box.maxWidth < _slim;
          final side = slim ? WsMetrics.space4 : WsMetrics.space6;
          return Column(
            crossAxisAlignment: .stretch,
            children: [
              Container(
                padding: .fromLTRB(
                  side,
                  WsMetrics.space4,
                  WsMetrics.space3,
                  WsMetrics.space3,
                ),
                decoration: ruledBox(context.ws),
                child: Column(
                  crossAxisAlignment: .stretch,
                  spacing: WsMetrics.space1,
                  children: [
                    ..._heading(context, line, slim: slim),
                    Padding(
                      padding: const .only(top: WsMetrics.space1),
                      child: _views(context, line),
                    ),
                  ],
                ),
              ),
              if (detail.onPage && detail.comparing)
                Container(
                  padding: .symmetric(
                    horizontal: side,
                    vertical: WsMetrics.space3,
                  ),
                  decoration: ruledBox(context.ws),
                  child: Text(
                    'Restoring brings back what is underlined and removes '
                    'what is struck through.',
                    style: compactStyle(context.ws.textMuted),
                  ),
                ),
              Expanded(child: _content(context, line)),
            ],
          );
        },
      );
    },
  );

  String _by(HistoryLine line) {
    final entry = line.first;
    final way = switch (entry.origin) {
      .app => 'in the app',
      .api => 'through the API',
      .automation => 'as an Automation',
      .cli => 'from the CLI',
    };
    return [
      '${byLine(state, entry, agents)}, $way',
      line.folded
          ? '${dayOf(timeOf(entry), .now())} ${line.times}'
          : whenOf(entry.at.toInt()),
      ?reviewOf(state, entry, agents),
    ].join(' · ');
  }

  String? _whyNotRevert(HistoryLine line) => switch (line.first) {
    BridgeEntry(undone: true) => 'This change is already undone',
    BridgeEntry(purged: true) =>
      'Its content was deleted for good, so it cannot be reverted.',
    BridgeEntry(revertable: true) => null,
    BridgeEntry(stopped: _?) =>
      'A stopped run changed nothing, so there is nothing to revert.',
    _ => 'This entry cannot be reverted.',
  };

  List<Widget> _heading(
    BuildContext context,
    HistoryLine line, {
    required bool slim,
  }) {
    final ws = context.ws;
    final entry = line.first;
    final why = _whyNotRevert(line);
    final title = Text(
      line.title,
      style: TextStyle(
        fontSize: WsMetrics.fsProse,
        fontWeight: WsMetrics.fwSemibold,
        color: ws.text,
      ),
    );
    final by = AddressedText(_by(line), style: compactStyle(ws.textMuted));
    final ways = [
      if (entry.toReview)
        PrimaryButton(
          key: const Key('history keep'),
          label: 'Keep',
          focusable: true,
          onPressed: () => onKeep(line),
        ),
      if (entry.deletedTable != null ||
          entry.deletedPage != null ||
          entry.deletedSource != null)
        SecondaryButton(
          label: 'Delete for good…',
          color: ws.danger,
          focusable: true,
          onPressed: () => onDeleteForGood(entry),
        ),
      SecondaryButton(
        label: line.folded
            ? 'Revert ${line.entries.length} changes…'
            : 'Revert change…',
        icon: LucideIcons.undo2,
        focusable: true,
        onPressed: why == null && detail.changes != null
            ? () => onRevert(line)
            : null,
        disabledReason: why ?? 'Wait until this change is read',
      ),
    ];
    if (slim) {
      return [title, by, Wrap(spacing: WsMetrics.space1, children: ways)];
    }
    return [
      Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space1,
        children: [
          Expanded(
            child: Padding(padding: const .only(top: 2), child: title),
          ),
          ...ways,
        ],
      ),
      by,
    ];
  }

  Widget _views(BuildContext context, HistoryLine line) {
    final ws = context.ws;
    final why = detail.whyNoPage;
    final onPage = detail.onPage;
    final page = detail.page;
    final waits = detail.ready ? null : 'Wait until this version is shown';
    final ways = [
      if (why != null)
        Text(why, style: compactStyle(ws.textMuted))
      else if (onPage) ...[
        if (detail.newest || detail.shown == null)
          SecondaryButton(
            label: 'Compare with now',
            onPressed: null,
            disabledReason: waits ?? 'This is the Page as it is now',
          )
        else
          GhostButton(
            label: 'Compare with now',
            on: detail.comparing,
            focusable: true,
            onPressed: detail.compare,
          ),
        SecondaryButton(
          label: 'Restore version…',
          icon: LucideIcons.rotateCcw,
          focusable: true,
          onPressed: waits != null || detail.newest
              ? null
              : () => onRestore(line, page!),
          disabledReason: waits ?? 'This is the current version',
        ),
      ],
    ];
    final views = Segments(
      options: const [(false, 'Changes'), (true, 'Page')],
      selected: onPage,
      disabledReason: (page) => page ? why : null,
      onSelect: (page) => detail.show(onPage: page),
    );
    return Wrap(
      alignment: .spaceBetween,
      crossAxisAlignment: .center,
      runSpacing: WsMetrics.space1,
      children: [
        views,
        Wrap(
          crossAxisAlignment: .center,
          spacing: WsMetrics.space1,
          children: ways,
        ),
      ],
    );
  }

  Widget _content(BuildContext context, HistoryLine line) {
    if (detail.problem case final problem?) {
      return HistoryProblem(
        detail.onPage
            ? 'Liquid could not show this version: $problem'
            : 'Liquid could not read this change: $problem',
        again: detail.again,
      );
    }
    if (detail.onPage) {
      final shown = detail.shown;
      if (!detail.ready || shown == null || shown.page != detail.page) {
        return const Align(alignment: .topCenter, child: LoadingRow());
      }
      return _Scrolled(
        label: 'Page',
        child: ExcludeFocus(child: _page(shown)),
      );
    }
    return _Scrolled(label: 'Changes', child: _changes(context, line));
  }

  Widget _page(VersionShown shown) {
    final area = state.areaOfPage(shown.page)!;
    if (state.rowPages[shown.page] case final row?) {
      return RowPage(
        key: ObjectKey(shown.state),
        state: shown.state,
        open: .rowPage(area, shown.page, table: row.table, row: row.row),
        version: true,
        agents: agents,
        marks: shown.marks,
      );
    }
    return WorkspacePage(
      key: ObjectKey(shown.state),
      state: shown.state,
      open: OpenPage(area, shown.page),
      version: true,
      agents: agents,
      marks: shown.marks,
    );
  }

  Widget _changes(BuildContext context, HistoryLine line) {
    final ws = context.ws;
    final entry = line.first;
    final changes = detail.changes;
    final page = entry.page;
    final facts = [
      ('Allowed by', entry.allowedBy),
      if (page != null && state.areaOfPage(page) != null)
        ('On', titled(state.titleOf(page))),
      if (entry.quiet)
        (
          'Automations',
          'It started none. Only a person’s own change or click does.',
        ),
    ];
    return ListView(
      key: const Key('history detail'),
      padding: const .all(WsMetrics.space6),
      children: [
        for (final entry in line.entries) ...[
          if (entry.stopped case final reason?)
            _notice('Stopped. Its steps changed nothing: $reason'),
          for (final skip in entry.skipped)
            _notice(
              'Step ${skip.step} skipped, ${skip.what}: '
              '${saidText(skip.reason, numbersIn(context), daysIn(context))}',
            ),
        ],
        if (changes == null)
          const LoadingRow()
        else ...[
          for (final change in changes.take(_shownChanges))
            changeRow(context, change),
          if (changes.length > _shownChanges)
            Text('and ${changes.length - _shownChanges} more changes'),
        ],
        if (entry.undone)
          Text('Undone by a later entry.', style: smallStyle(ws.textFaint))
        else if (_whyNotRevert(line) case final why?)
          Text(why, style: smallStyle(ws.textFaint)),
        if (!line.folded) ...[
          const Divider(height: 2 * WsMetrics.space5),
          for (final (label, value) in facts)
            Padding(
              padding: const .only(bottom: WsMetrics.space2),
              child: Row(
                crossAxisAlignment: .start,
                children: [
                  SizedBox(
                    width: 112,
                    child: Text(label, style: compactStyle(ws.textMuted)),
                  ),
                  Expanded(child: Text(value, style: compactStyle(ws.text))),
                ],
              ),
            ),
        ],
      ],
    );
  }

  static Widget _notice(String text) => Padding(
    padding: const .only(bottom: WsMetrics.space4),
    child: WarningNotice(text),
  );
}

class const _Scrolled({
  required final String label,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_Scrolled> createState() => _ScrolledState();
}

class _ScrolledState() extends State<_Scrolled> {
  static const _line = 40.0;

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || !node.hasPrimaryFocus) return .ignored;
    ScrollableState? found;
    void visit(Element element) {
      if (found != null) return;
      if (element case StatefulElement(:final ScrollableState state)) {
        found = state;
      } else {
        element.visitChildren(visit);
      }
    }

    context.visitChildElements(visit);
    final at = found?.position;
    if (at == null) return .ignored;
    final to = switch (event.logicalKey) {
      .arrowDown => at.pixels + _line,
      .arrowUp => at.pixels - _line,
      .pageDown => at.pixels + at.viewportDimension,
      .pageUp => at.pixels - at.viewportDimension,
      .home => at.minScrollExtent,
      .end => at.maxScrollExtent,
      _ => null,
    };
    if (to == null) return .ignored;
    at.jumpTo(to.clamp(at.minScrollExtent, at.maxScrollExtent));
    return .handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    onKeyEvent: _key,
    child: Builder(
      builder: (context) => Semantics(
        label: widget.label,
        explicitChildNodes: true,
        child: FocusRing(
          shown: Focus.of(context).hasPrimaryFocus,
          shape: const RoundedRectangleBorder(),
          child: widget.child,
        ),
      ),
    ),
  );
}
