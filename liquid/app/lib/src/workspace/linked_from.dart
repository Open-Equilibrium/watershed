part of 'comments.dart';

class const _LinkedFrom(final CommentsSliver footer) extends StatefulWidget {
  @override
  State<_LinkedFrom> createState() => _LinkedFromState();
}

class _LinkedFromState() extends State<_LinkedFrom> {
  static const _step = 50;
  static const _key = 'linked from';
  WorkspaceState get state => widget.footer.comments.state;
  late final StreamSubscription<BridgeChange> _changes;
  Timer? _timer;
  var _read = 0;
  bool? _expanded;
  var _count = 0;
  var _asked = _step;
  List<BridgeLinkSource> _links = const [];

  bool get _more =>
      _asked < _count &&
      _links.fold(0, (sum, link) => sum + link.count) < _count;

  @override
  void initState() {
    super.initState();
    _changes =
        follow(
          state.workspace,
          BridgeResource(kind: .linkedFrom, page: widget.footer.comments.page),
        ).listen((_) {
          _timer?.cancel();
          if (_read == 0) {
            unawaited(_load());
          } else {
            _timer = Timer(const Duration(milliseconds: 150), _load);
          }
        }, onError: state.readFailed);
  }

  Future<void> _load({int start = 0}) async {
    final read = ++_read;
    final page = widget.footer.comments.page;
    if (state.unsaved.holds(page)) return;
    final limit = switch (_expanded) {
      true => start == 0 ? _asked : _step,
      _ => 0,
    };
    try {
      final found = await state.read(
        query(.linkedFrom, page: page, start: start, limit: limit),
      );
      if (!mounted || read != _read) return;
      if (found.count > 0 && _expanded == null) {
        final kept = await state.workspace.remembered(key: _key);
        if (!mounted || read != _read) return;
        _expanded = kept == 'open';
        if (_expanded!) return await _load();
      }
      if (_count == 0 && found.count == 0) return;
      setState(() {
        _count = found.count;
        _links = [if (start > 0) ..._links, ...found.linkedFrom];
      });
    } on Object catch (error) {
      if (mounted) state.readFailed(error);
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    unawaited(_changes.cancel());
    super.dispose();
  }

  Future<void> _toggle() async {
    setState(() => _expanded = !(_expanded ?? false));
    if (_expanded!) {
      _asked = _step;
      unawaited(_load());
    }
    try {
      await state.workspace.remember(
        key: _key,
        value: _expanded! ? 'open' : null,
      );
    } on Object catch (error) {
      if (mounted) {
        state.report('Liquid could not remember Linked from. $error');
      }
    }
  }

  Future<void> _open(BridgeLinkSource link, {bool aside = false}) async {
    final workspace = state;
    final page = link.id;
    if (link.kind == .field) {
      final name = workspace.rowPages[widget.footer.comments.page]?.title ?? '';
      void show() => workspace.openTable(
        page,
        filter: BridgeFilter(
          field: link.block,
          matches: link.rows.length == 1 ? .is_ : .anyOf,
          value: linksValue([
            for (final row in link.rows) BridgeLinkedRow(id: row, name: name),
          ]),
        ),
      );
      aside ? workspace.openNew(show) : show();
    } else {
      await workspace.openPassage(
        page,
        link.block,
        comment: link.author != null,
        offset: link.offset,
        aside: aside,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_count == 0) return const SliverToBoxAdapter();
    final expanded = _expanded ?? false;
    final entries = expanded ? _links.length : 0;
    return SliverPadding(
      padding: const .only(bottom: WsMetrics.space3),
      sliver: SliverList.builder(
        itemCount: entries + (expanded && _more ? 2 : 1),
        itemBuilder: (context, index) => widget.footer.column(
          index == 0
              ? _Heading(
                  label: 'Linked from',
                  count: _count,
                  open: expanded,
                  onFold: _toggle,
                )
              : index <= entries
              ? _entry(context, _links[index - 1])
              : Align(
                  alignment: .centerLeft,
                  child: GhostButton(
                    label: 'Show more',
                    onPressed: () {
                      final start = _asked;
                      _asked += _step;
                      unawaited(_load(start: start));
                    },
                  ),
                ),
        ),
      ),
    );
  }

  Widget _entry(BuildContext context, BridgeLinkSource link) {
    final ws = context.ws;
    var title = titled(link.title);
    var place = link.context;
    final count = link.count;
    if (link.author case final author?) {
      place = 'on $title';
      final by = author.kind == .agent
          ? agentName(state, author, widget.footer.agents)
          : actorName(state, author, widget.footer.agents);
      title = by == 'You' ? 'Comment by you' : 'Comment by $by';
    } else if (link.kind == .field) {
      title = '$count ${count == 1 ? 'row' : 'rows'} in $title';
    }
    final text = link.sentence;
    final icon = switch (link.kind) {
      .comment => LucideIcons.messageCircle,
      .page => LucideIcons.fileText,
      .field || .row => LucideIcons.table,
    };
    final emphasis = compactStyle(ws.text, WsMetrics.fwMedium);
    final location = smallStyle(ws.textFaint, FontWeight.normal);
    final label = Text.rich(
      TextSpan(
        text: title,
        style: uiStyle(ws.text, WsMetrics.fwMedium),
        children: [TextSpan(text: ' $place', style: location)],
      ),
    );
    final sentence = Text.rich(
      TextSpan(
        style: compactStyle(ws.textMuted, FontWeight.normal),
        children: [
          TextSpan(text: text.substring(0, link.start)),
          TextSpan(text: text.substring(link.start, link.end), style: emphasis),
          TextSpan(text: text.substring(link.end)),
        ],
      ),
    );
    final row = Row(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space3,
      children: [
        Padding(
          padding: const .only(top: 2),
          child: PageIcon(
            link.kind == .page ? link.icon : '',
            fallback: icon,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            children: [label, sentence],
          ),
        ),
      ],
    );
    return OpensRow(
      onOpen: () => unawaited(_open(link)),
      onAside: () => unawaited(_open(link, aside: true)),
      builder: (context, tap) => Semantics(
        button: true,
        child: InkWell(
          onTap: tap,
          hoverColor: ws.hoverCard,
          borderRadius: .circular(WsMetrics.radius),
          child: Padding(
            padding: const .symmetric(vertical: WsMetrics.space2),
            child: row,
          ),
        ),
      ),
    );
  }
}
