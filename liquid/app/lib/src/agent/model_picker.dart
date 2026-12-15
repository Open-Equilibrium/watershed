import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef _Row = ({String? heading, BridgeProvider provider, BridgeModel model});

const modelPickerGroup = 'model picker';

class ModelPicker extends StatefulWidget {
  const ModelPicker({
    super.key,
    required this.providers,
    required this.favorites,
    required this.onChanged,
    required this.onFavorite,
    required this.child,
    this.footer,
  });

  final List<BridgeProvider> providers;
  final List<BridgeModelFavorite> favorites;
  final ValueChanged<BridgeModelChoice> onChanged;
  final ValueChanged<BridgeModelFavorite> onFavorite;
  final Widget child;
  final Widget? footer;

  @override
  State<ModelPicker> createState() => _ModelPickerState();
}

class _ModelPickerState extends State<ModelPicker> {
  static const _width = 320.0;
  static const _footerHeight = 56.0;

  final _menu = OverlayPortalController();
  final _query = TextEditingController();
  var _chosen = 0;

  var _starring = false;
  late final _field = FocusNode(onKeyEvent: _fieldKey);

  @override
  void dispose() {
    _query.dispose();
    _field.dispose();
    super.dispose();
  }

  bool _starred(BridgeProvider provider, BridgeModel model) =>
      widget.favorites.any(
        (favorite) =>
            favorite.provider == provider.instance &&
            favorite.model == model.id,
      );

  List<_Row> _rows() {
    final wanted = _query.text.trim().toLowerCase();
    final rows = <_Row>[];
    if (wanted.isEmpty) {
      for (final favorite in widget.favorites) {
        final provider = widget.providers
            .where((listed) => listed.instance == favorite.provider)
            .firstOrNull;
        final model = provider?.models
            .where((listed) => listed.id == favorite.model)
            .firstOrNull;
        if (provider != null && model != null) {
          rows.add((
            heading: rows.isEmpty ? 'Favorites' : null,
            provider: provider,
            model: model,
          ));
        }
      }
    }
    for (final provider in widget.providers) {
      var first = true;
      for (final model in provider.models) {
        if (wanted.isNotEmpty &&
            !'${provider.name} ${model.name}'.toLowerCase().contains(wanted)) {
          continue;
        }
        rows.add((
          heading: wanted.isEmpty && first ? provider.name : null,
          provider: provider,
          model: model,
        ));
        first = false;
      }
    }
    return rows;
  }

  List<MenuEntry> _entries(List<_Row> rows) => [
    for (final row in rows) ...[
      if (row.heading case final heading?) MenuHeading(heading),
      MenuRow(label: row.model.name),
    ],
  ];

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
    width: _width,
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
    return KeyEventResult.ignored;
  }

  void _open() {
    _query.clear();
    setState(() {
      _chosen = 0;
      _starring = false;
    });
    _menu.show();
  }

  Widget _panel(BuildContext context, List<_Row> rows) {
    final ws = context.ws;
    return Focus(
      onKeyEvent: (node, event) => _key(event, rows),
      child: FloatingPanel(
        width: _width,
        constraints: const BoxConstraints(maxHeight: 460),
        child: Material(
          type: MaterialType.transparency,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Container(
                height: 48,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                ),
                decoration: BoxDecoration(
                  border: Border(bottom: BorderSide(color: ws.border)),
                ),
                child: Row(
                  children: [
                    Icon(
                      LucideIcons.search,
                      size: WsMetrics.iconMd,
                      color: ws.textFaint,
                    ),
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
                        style: TextStyle(
                          fontSize: WsMetrics.fsProse,
                          color: ws.text,
                        ),
                        decoration: InputDecoration.collapsed(
                          hintText: 'Search models...',
                          hintStyle: TextStyle(color: ws.textFaint),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              Flexible(
                child: _picker(rows).menu((index, take) {
                  final row = rows[index];
                  final starred = _starred(row.provider, row.model);
                  return MenuRow.custom(
                    onTap: take,
                    disabledReason: row.provider.available
                        ? null
                        : 'Unavailable',
                    child: Text(
                      row.model.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    trailing: Tooltip(
                      message: starred
                          ? 'Remove from favorites'
                          : 'Add to favorites',
                      child: GestureDetector(
                        key: Key('favorite ${row.model.id}'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () => _star(row),
                        child: Container(
                          padding: const EdgeInsets.all(2),
                          decoration: _starring && index == _chosen
                              ? BoxDecoration(
                                  border: Border.all(color: ws.accent),
                                  borderRadius: BorderRadius.circular(
                                    WsMetrics.radiusMd,
                                  ),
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
                }),
              ),
              if (widget.footer case final footer?)
                Container(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  decoration: BoxDecoration(
                    border: Border(top: BorderSide(color: ws.border)),
                  ),
                  child: footer,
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
      controller: _menu,
      group: modelPickerGroup,
      height:
          48 +
          Menu.heightOf(_entries(rows)) +
          (widget.footer == null ? 0 : _footerHeight),
      onTapOutside: (_) => _menu.hide(),
      menu: (context) => _panel(context, rows),
      child: Tooltip(
        message: 'Model',
        child: InkWell(
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          onTap: _open,
          child: widget.child,
        ),
      ),
    );
  }
}
