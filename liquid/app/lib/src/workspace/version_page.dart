import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../after_build.dart';
import '../diff/change_look.dart';
import '../diff/diff_lines.dart';
import '../diff/diff_model.dart';
import '../diff/stacked_diff.dart' show FileHeader;
import '../controls.dart';
import '../highlight.dart';
import '../rust/api/diff_lines.dart';
import '../rust/api/versions.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'block_content.dart';
import 'block_kinds.dart';
import 'page_icon.dart';
import 'page_views.dart';
import 'version_items.dart';
import 'version_rows.dart';
import 'version_text.dart';
import 'wheel_latch.dart';
import 'workspace_state.dart';

const _above = 48.0;

class const VersionPage({
  super.key,
  required final WorkspaceState state,
  required final WorkspaceState? before,
  required final String page,
  required final VersionItems items,
  required final ValueListenable<int> step,
  required final String? titledBy,
  required final List<HostAgent> agents,
  required final Future<List<BridgeVersionRow>> Function(String table) rows,
}) extends StatefulWidget {
  @override
  State<VersionPage> createState() => _VersionPageState();
}

class _VersionPageState() extends State<VersionPage> {
  late final _views = PageViews(widget.state, widget.page)..start();
  late final _viewsBefore = switch (widget.before) {
    final before? => PageViews(before, widget.page)..start(),
    null => null,
  };
  final _scroll = ScrollController();
  final _shownStep = GlobalKey(debugLabel: 'Shown change');
  final _center = GlobalKey(debugLabel: 'Version from here');
  final _allRows = <String, List<BridgeVersionRow>>{};
  final _closedFiles = <(String, String)>{};
  var _from = 0;

  VersionItems get _items => widget.items;

  @override
  void initState() {
    super.initState();
    widget.step.addListener(_stepped);
    afterBuild(_show);
  }

  @override
  void dispose() {
    widget.step.removeListener(_stepped);
    _views.dispose();
    _viewsBefore?.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _stepped() {
    setState(() {});
    WidgetsBinding.instance.addPostFrameCallback((_) => _show());
  }

  void _show() {
    if (!mounted || _items.steps == 0) return;
    final shown = _shownStep.currentContext;
    if (shown == null) {
      setState(() {
        _from = _items.items.indexWhere(
          (item) => item.step == widget.step.value,
        );
      });
      return _scroll.jumpTo(_from == 0 ? 0 : -_above);
    }
    final page = context.findRenderObject()! as RenderBox;
    final box = shown.findRenderObject()! as RenderBox;
    final top = box.localToGlobal(.zero, ancestor: page).dy;
    if (top >= 0 && top + box.size.height <= page.size.height) return;
    final to = _scroll.offset + top - _above;
    unawaited(
      _scroll.animateTo(
        to.clamp(
          _scroll.position.minScrollExtent,
          _scroll.position.maxScrollExtent,
        ),
        duration: MediaQuery.disableAnimationsOf(context)
            ? .zero
            : WsMetrics.motionPanel,
        curve: Curves.easeOut,
      ),
    );
  }

  void _open(int index, ClosedParts closed) => setState(() {
    final count = _items.items.length;
    _items.open(closed);
    if (index < _from) _from += _items.items.length - count;
  });

  void _toggleFile((String, String) file) => setState(() {
    if (!_closedFiles.remove(file)) _closedFiles.add(file);
  });

  Future<void> _readRows(String table) async {
    try {
      final rows = await widget.rows(table);
      if (mounted) setState(() => _allRows[table] = rows);
    } on Object catch (error) {
      widget.state.readFailed(error);
    }
  }

  Widget _item(BuildContext context, int index) {
    final ws = context.ws;
    final item = _items.items[index];
    final (color, child) = switch (item) {
      VersionHead() => (null, _head(context)),
      VersionFields() => (null, VersionFieldsView(_items.changes.fields)),
      ClosedParts(:final label) => (
        null,
        Align(
          alignment: .centerStart,
          child: GhostButton(
            icon: LucideIcons.chevronsUpDown,
            label: label,
            focusable: true,
            onPressed: () => _open(index, item),
          ),
        ),
      ),
      VersionParts() => (
        switch (_items.parts[item.at]) {
          BridgeVersionPart(moved: _?) => ws.recess,
          BridgeVersionPart(:final change) => changeLook(ws, change.kind).fill,
        },
        _parts(context, item),
      ),
    };
    final current = item.step != null && item.step == widget.step.value;
    return Align(
      key: ValueKey(index),
      child: ConstrainedBox(
        constraints: const BoxConstraints(
          maxWidth: readingWidth + 2 * WsMetrics.space3,
        ),
        child: Container(
          key: current ? _shownStep : null,
          width: .infinity,
          margin: const .symmetric(vertical: 1),
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          decoration: roundedBox(color),
          foregroundDecoration: current
              ? roundedBox(null, border: ws.borderStrong)
              : null,
          child: child,
        ),
      ),
    );
  }

  Widget _head(BuildContext context) {
    final BridgeVersionChanges(:title, :notes, :unchanged) = _items.changes;
    final base = Theme.of(context).textTheme.displaySmall!;
    final icon = widget.state.iconOf(widget.page);
    final by = widget.titledBy;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (by != null || notes.isNotEmpty)
          ChangeCaption(by == null ? 'Changed' : 'Changed by $by', notes),
        Row(
          crossAxisAlignment: .start,
          spacing: WsMetrics.space2,
          children: [
            if (icon.isNotEmpty)
              PageIcon(icon, size: WsMetrics.fsDisplay, color: context.ws.text),
            Expanded(
              child: Text.rich(
                TextSpan(children: pieceSpans(context, title, base)),
                style: base,
              ),
            ),
          ],
        ),
        if (unchanged != null)
          Padding(
            padding: const .only(top: WsMetrics.space3),
            child: Text(unchanged, style: uiStyle(context.ws.textMuted)),
          ),
      ],
    );
  }

  Widget _parts(BuildContext context, VersionParts item) {
    final first = _items.parts[item.at];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        ?switch (first) {
          BridgeVersionPart(moved: final from?) => ChangeCaption(
            from.up ? '↑ Moved' : '↓ Moved',
            [
              switch (from.below) {
                final below? when below.isNotEmpty => 'it was below “$below”',
                null => 'it was at the start',
                _ => 'it was elsewhere',
              },
            ],
          ),
          BridgeVersionPart(change: .added || .removed) => ChangeCaption(
            _whole(context, first.change.kind),
            const [],
          ),
          _ => null,
        },
        for (final at in item.all) _part(context, at),
      ],
    );
  }

  String _whole(BuildContext context, DiffKind kind) {
    final ChangeLook(:sign, :name) = changeLook(context.ws, kind);
    return '$sign $name';
  }

  Widget _part(BuildContext context, int at) {
    final part = _items.parts[at];
    final changed = part.change == .changed;
    final paragraph = part.paragraph;
    if (paragraph != null && changed && paragraph.rewritten) {
      return _rewritten(context, paragraph, _items.numberOf(at));
    }
    final notes = part.notes;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (paragraph == null && changed) ChangeCaption('Changed', notes),
        if (paragraph != null && notes.isNotEmpty)
          ChangeCaption(switch (notes.first) {
            'Checked' || 'Unchecked' || 'Opened' || 'Closed' => 'Changed',
            _ => 'Formatting changed',
          }, notes),
        if (paragraph != null)
          VersionParagraphView(
            paragraph,
            number: _items.numberOf(at),
            marked: changed,
          )
        else
          _block(context, part),
      ],
    );
  }

  Widget _rewritten(
    BuildContext context,
    BridgeVersionParagraph paragraph,
    int number,
  ) {
    Widget whole(BridgeVersionChange change) => Container(
      padding: const .symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space1,
      ),
      decoration: roundedBox(changeLook(context.ws, change.kind).fill),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          ChangeCaption(_whole(context, change.kind), const []),
          VersionParagraphView(
            BridgeVersionParagraph(
              block: paragraph.block,
              style: paragraph.style,
              indent: paragraph.indent,
              pieces: [
                for (final piece in paragraph.pieces)
                  if (piece.change == change || piece.change == .same) piece,
              ],
              rewritten: true,
              formulas: const [],
            ),
            number: number,
            marked: false,
          ),
        ],
      ),
    );
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space1,
      children: [whole(.removed), whole(.added)],
    );
  }

  Widget _block(BuildContext context, BridgeVersionPart part) {
    final BridgeVersionBlock(:view, :table, :files) = part.block!;
    if (table != null) {
      final all = _allRows[view.block];
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          _name(context, part.block!),
          VersionRowsView(
            rows: all ?? table.rows,
            more: all == null ? table.more : 0,
            onMore: () => unawaited(_readRows(view.block)),
          ),
        ],
      );
    }
    if (files.isNotEmpty) {
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          _name(context, part.block!),
          for (final BridgeFileLines(:file, :lines) in files) ...[
            if (file.path.isNotEmpty)
              FileHeader(
                change: file,
                collapsed: _closedFiles.contains((view.id, file.path)),
                onTap: () => _toggleFile((view.id, file.path)),
              ),
            if (!_closedFiles.contains((view.id, file.path)))
              for (final line in DiffLines(lines))
                UnifiedLineRow(
                  line: line,
                  language: languageOf(file.shown),
                  wrap: true,
                ),
          ],
        ],
      );
    }
    final views = part.change == .removed ? _viewsBefore : _views;
    if (views == null) return _name(context, part.block!);
    return ExcludeFocus(
      child: BlockContent(
        key: ValueKey(view.id),
        views: views,
        view: view,
        index: 0,
        agents: widget.agents,
        version: true,
      ),
    );
  }

  Widget _name(BuildContext context, BridgeVersionBlock block) {
    final ws = context.ws;
    final BridgeVersionBlock(:view, :name) = block;
    return Row(
      spacing: WsMetrics.space3,
      children: [
        Icon(
          blockKindIcon(view.kind),
          size: WsMetrics.iconMd,
          color: ws.textMuted,
        ),
        Expanded(
          child: Text(
            name.isEmpty ? blockKindName(view.kind) : name,
            style: uiStyle(ws.text, WsMetrics.fwSemibold),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => WheelPage(
    scroll: _scroll,
    child: CustomScrollView(
      controller: _scroll,
      center: _center,
      slivers: [
        SliverPadding(
          padding: const .fromLTRB(
            WsMetrics.space7,
            WsMetrics.space6,
            WsMetrics.space7,
            0,
          ),
          sliver: SliverList.builder(
            itemCount: _from,
            itemBuilder: (context, index) => _item(context, _from - 1 - index),
          ),
        ),
        SliverPadding(
          key: _center,
          padding: .fromLTRB(
            WsMetrics.space7,
            _from == 0 ? WsMetrics.space6 : 0,
            WsMetrics.space7,
            WsMetrics.space8,
          ),
          sliver: SliverList.builder(
            itemCount: _items.items.length - _from,
            itemBuilder: (context, index) => _item(context, _from + index),
          ),
        ),
      ],
    ),
  );
}
