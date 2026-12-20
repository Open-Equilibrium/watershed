import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'provider_mark.dart';

typedef _Row = ({String? heading, BridgeProvider provider, BridgeModel model});

const modelPickerGroup = 'model picker';

const _favoritesSection = '';

class ModelPicker extends StatefulWidget {
  const ModelPicker({
    super.key,
    required this.providers,
    required this.favorites,
    required this.onChanged,
    required this.onFavorite,
    required this.child,
    this.current,
    this.effort,
    this.footer,
    this.upward = false,
  });

  final bool upward;

  final List<BridgeProvider> providers;
  final List<BridgeModelFavorite> favorites;
  final ValueChanged<BridgeModelChoice> onChanged;
  final ValueChanged<BridgeModelFavorite> onFavorite;
  final Widget child;
  final String? current;
  final Widget? effort;
  final Widget? footer;

  @override
  State<ModelPicker> createState() => _ModelPickerState();
}

class _ModelPickerState extends State<ModelPicker> {
  static const _listWidth = 360.0;
  static const _effortWidth = 192.0;
  static const _bodyHeight = 346.0;
  static const _railWidth = 44.0;
  static const _searchHeight = 44.0;
  static const _footerHeight = 45.0;

  final _menu = OverlayPortalController();
  final _query = TextEditingController();
  var _chosen = 0;
  var _section = _favoritesSection;

  var _starring = false;
  late final _field = FocusNode(onKeyEvent: _fieldKey);
  final _railFocus = <String, FocusNode>{};

  @override
  void dispose() {
    _query.dispose();
    _field.dispose();
    for (final node in _railFocus.values) {
      node.dispose();
    }
    super.dispose();
  }

  List<String> get _sections => [
    _favoritesSection,
    for (final provider in widget.providers) provider.instance,
  ];

  FocusNode _railNode(String section) => _railFocus.putIfAbsent(
    section,
    () => FocusNode(onKeyEvent: (_, event) => _railKey(section, event)),
  );

  KeyEventResult _railKey(String section, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final sections = _sections;
    final at = sections.indexOf(section);
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowUp when at > 0:
        _railNode(sections[at - 1]).requestFocus();
      case LogicalKeyboardKey.arrowDown when at < sections.length - 1:
        _railNode(sections[at + 1]).requestFocus();
      case LogicalKeyboardKey.arrowUp || LogicalKeyboardKey.arrowDown:
        break;
      case LogicalKeyboardKey.arrowRight:
        _field.requestFocus();
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.space:
        _pick(section);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  bool _starred(BridgeProvider provider, BridgeModel model) =>
      widget.favorites.any(
        (favorite) =>
            favorite.provider == provider.instance &&
            favorite.model == model.id,
      );

  List<_Row> _rows() {
    final wanted = _query.text.trim().toLowerCase();
    if (wanted.isNotEmpty) {
      return [
        for (final provider in widget.providers)
          for (final (index, model)
              in provider.models
                  .where(
                    (model) => '${provider.name} ${model.name}'
                        .toLowerCase()
                        .contains(wanted),
                  )
                  .indexed)
            (
              heading: index == 0 ? provider.name : null,
              provider: provider,
              model: model,
            ),
      ];
    }
    if (_section == _favoritesSection) {
      return [
        for (final favorite in widget.favorites)
          if (widget.providers
                  .where((listed) => listed.instance == favorite.provider)
                  .firstOrNull
              case final provider?)
            if (provider.models
                    .where((listed) => listed.id == favorite.model)
                    .firstOrNull
                case final model?)
              (heading: null, provider: provider, model: model),
      ];
    }
    return [
      for (final provider in widget.providers)
        if (provider.instance == _section)
          for (final model in provider.models)
            (heading: null, provider: provider, model: model),
    ];
  }

  Picker _picker(List<_Row> rows) => Picker(
    count: rows.length,
    chosen: _chosen,
    onChoose: (index) => setState(() {
      _chosen = index;
      _starring = false;
    }),
    onTake: (index) => _take(rows[index]),
    before: {
      for (final (index, row) in rows.indexed)
        if (row.heading case final heading?) index: MenuHeading(heading),
    },
    field: _query,
    onEscape: _menu.hide,
  );

  void _take(_Row row) {
    if (!row.provider.available) return;
    widget.onChanged(
      BridgeModelChoice(
        instance: row.provider.instance,
        model: row.model.id,
        optionIds: const [],
        values: const [],
      ),
    );
    _menu.hide();
  }

  void _star(_Row row) => widget.onFavorite(
    BridgeModelFavorite(provider: row.provider.instance, model: row.model.id),
  );

  KeyEventResult _key(KeyEvent event, List<_Row> rows) {
    if (_starring &&
        event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.enter) {
      if (rows.isNotEmpty) _star(rows[_chosen.clamp(0, rows.length - 1)]);
      return KeyEventResult.handled;
    }
    return _picker(rows).key(event);
  }

  KeyEventResult _fieldKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final selection = _query.selection;
    if (!_starring &&
        event.logicalKey == LogicalKeyboardKey.arrowRight &&
        selection.isCollapsed &&
        selection.baseOffset == _query.text.length &&
        _rows().isNotEmpty) {
      setState(() => _starring = true);
      return KeyEventResult.handled;
    }
    if (_starring && event.logicalKey == LogicalKeyboardKey.arrowLeft) {
      setState(() => _starring = false);
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.arrowLeft &&
        _query.text.isEmpty) {
      final section = _sections.contains(_section)
          ? _section
          : _favoritesSection;
      _railNode(section).requestFocus();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _pick(String section) {
    _query.clear();
    setState(() {
      _section = section;
      _chosen = 0;
      _starring = false;
    });
    _field.requestFocus();
  }

  void _open() {
    _query.clear();
    final current = widget.current;
    setState(() {
      _section =
          current != null &&
              widget.providers.any((provider) => provider.instance == current)
          ? current
          : widget.favorites.isNotEmpty || widget.providers.isEmpty
          ? _favoritesSection
          : widget.providers.first.instance;
      _chosen = 0;
      _starring = false;
    });
    _menu.show();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _field.requestFocus();
    });
  }

  double get _width => _listWidth + (widget.effort == null ? 0 : _effortWidth);

  double get _height =>
      _bodyHeight + (widget.footer == null ? 0 : _footerHeight);

  Widget _railButton({
    required String section,
    required String tooltip,
    required Widget icon,
  }) {
    final ws = context.ws;
    final selected = _section == section && _query.text.trim().isEmpty;
    return Tooltip(
      message: tooltip,
      child: InkWell(
        focusNode: _railNode(section),
        onFocusChange: (_) => setState(() {}),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        onTap: () => _pick(section),
        child: Container(
          width: 36,
          height: 32,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: selected ? ws.hover : null,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            border: _railNode(section).hasFocus
                ? Border.all(color: ws.accent)
                : selected
                ? Border(right: BorderSide(color: ws.accent, width: 3))
                : null,
          ),
          child: icon,
        ),
      ),
    );
  }

  Widget _rail(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: _railWidth,
      color: ws.subtle,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(WsMetrics.space1),
        child: Column(
          spacing: WsMetrics.space1,
          children: [
            _railButton(
              section: _favoritesSection,
              tooltip: 'Favorites',
              icon: Icon(
                LucideIcons.star,
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
            ),
            Divider(height: 1, thickness: 1, color: ws.border),
            for (final provider in widget.providers)
              _railButton(
                section: provider.instance,
                tooltip: provider.name,
                icon: ProviderMark(
                  instance: provider.instance,
                  name: provider.name,
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _list(BuildContext context, List<_Row> rows) {
    final ws = context.ws;
    if (rows.isEmpty) {
      return Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Text(
          _query.text.trim().isEmpty && _section == _favoritesSection
              ? 'No favorites yet'
              : 'No models found',
          style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact),
        ),
      );
    }
    return _picker(rows).menu((index, take) {
      final row = rows[index];
      final starred = _starred(row.provider, row.model);
      return MenuRow.custom(
        onTap: take,
        disabledReason: row.provider.available ? null : 'Unavailable',
        leading: _section == _favoritesSection || _query.text.isNotEmpty
            ? ProviderMark(
                instance: row.provider.instance,
                name: row.provider.name,
              )
            : null,
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Flexible(
              child: Text(
                row.model.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (!row.provider.available) const _UnavailableBadge(),
          ],
        ),
        trailing: Tooltip(
          message: starred ? 'Remove from favorites' : 'Add to favorites',
          child: GestureDetector(
            key: Key('favorite ${row.model.id}'),
            behavior: HitTestBehavior.opaque,
            onTap: () => _star(row),
            child: Container(
              padding: const EdgeInsets.all(2),
              decoration: _starring && index == _chosen
                  ? BoxDecoration(
                      border: Border.all(color: ws.accent),
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                    )
                  : null,
              child: Icon(
                LucideIcons.star,
                size: WsMetrics.iconMd,
                color: starred ? ws.accent : ws.textFaint,
              ),
            ),
          ),
        ),
      );
    });
  }

  Widget _search(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: _searchHeight,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Icon(LucideIcons.search, size: WsMetrics.iconMd, color: ws.textFaint),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: TextField(
              key: const Key('model search'),
              controller: _query,
              focusNode: _field,
              autofocus: true,
              onChanged: (_) => setState(() {
                _chosen = 0;
                _starring = false;
              }),
              style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
              decoration: InputDecoration.collapsed(
                hintText: 'Search models...',
                hintStyle: TextStyle(color: ws.textFaint),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _panel(BuildContext context, List<_Row> rows) {
    final ws = context.ws;
    return Focus(
      onKeyEvent: (node, event) => _key(event, rows),
      child: FloatingPanel(
        key: const Key('model picker'),
        width: _width,
        child: Material(
          type: MaterialType.transparency,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Flexible(
                child: SizedBox(
                  height: _bodyHeight,
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      _rail(context),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            _search(context),
                            Expanded(child: _list(context, rows)),
                          ],
                        ),
                      ),
                      if (widget.effort case final effort?)
                        Container(
                          width: _effortWidth,
                          decoration: BoxDecoration(
                            color: ws.subtle,
                            border: Border(left: BorderSide(color: ws.border)),
                          ),
                          child: effort,
                        ),
                    ],
                  ),
                ),
              ),
              if (widget.footer case final footer?)
                Container(
                  height: _footerHeight,
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space3,
                  ),
                  alignment: Alignment.centerLeft,
                  decoration: BoxDecoration(
                    color: ws.subtle,
                    border: Border(top: BorderSide(color: ws.border)),
                  ),
                  child: SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: footer,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final rows = _rows();
    return AnchoredMenu(
      above: widget.upward,
      controller: _menu,
      group: modelPickerGroup,
      height: _height,
      width: _width,
      onTapOutside: (_) => _menu.hide(),
      menu: (context) => _panel(context, rows),
      child: Tooltip(
        message: 'Model',
        child: InkWell(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          onTap: _open,
          child: widget.child,
        ),
      ),
    );
  }
}

class _UnavailableBadge extends StatelessWidget {
  const _UnavailableBadge();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
      decoration: BoxDecoration(
        border: Border.all(color: ws.borderStrong),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Text(
        'Unavailable',
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
      ),
    );
  }
}
