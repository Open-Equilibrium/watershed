import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../session/model_names.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'model_options.dart';
import 'permissions_menu.dart';
import 'provider_mark.dart';

typedef _Row = ({BridgeProvider provider, BridgeModel model});

const _favoritesSection = '';

class ModelMenu extends StatefulWidget {
  const ModelMenu({
    super.key,
    required this.providers,
    required this.favorites,
    required this.choice,
    required this.onChanged,
    required this.onFavorite,
    this.permissions,
    this.permissionsNote,
    this.onPermissions,
    this.docked = false,
    this.unset = 'Choose model',
    this.several,
    this.onSeveral,
  });

  final bool docked;

  final String unset;

  final List<BridgeModelChoice>? several;

  final ValueChanged<List<BridgeModelChoice>?>? onSeveral;

  final List<BridgeProvider> providers;
  final List<BridgeModelFavorite> favorites;
  final BridgeModelChoice? choice;
  final ValueChanged<BridgeModelChoice> onChanged;
  final ValueChanged<BridgeModelFavorite> onFavorite;
  final BridgePermissions? permissions;
  final String? permissionsNote;
  final ValueChanged<BridgePermissions>? onPermissions;

  @override
  State<ModelMenu> createState() => ModelMenuState();
}

class ModelMenuState extends State<ModelMenu> {
  static const _optionsWidth = 192.0;
  static const _panelWidth = 360.0 + _optionsWidth;
  static const _bodyHeight = 346.0;
  static const _railWidth = 44.0;
  static const _markSize = 20.0;
  static const _footerHeight = 45.0;
  static const _named = 2;
  static const _marks = 3;

  final _menu = OverlayPortalController();
  final _query = TextEditingController();
  final _options = GlobalKey<ModelOptionsColumnState>();
  final _permissionsMenu = GlobalKey<MenuButtonState<BridgePermissions>>();
  var _chosen = 0;
  var _section = _favoritesSection;
  var _legacy = false;
  var _starring = false;
  var _toLevels = false;
  FocusNode? _before;
  late final _field = FocusNode(onKeyEvent: _fieldKey);
  final _railFocus = <String, FocusNode>{};

  @override
  void didUpdateWidget(ModelMenu oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_toLevels && widget.choice != oldWidget.choice) _focusLevels();
  }

  @override
  void dispose() {
    _query.dispose();
    _field.dispose();
    for (final node in _railFocus.values) {
      node.dispose();
    }
    super.dispose();
  }

  void _focusLevels() {
    _toLevels = false;
    afterBuild(() {
      if (_menu.isShowing) _options.currentState?.focusLevels();
    });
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

  bool _starred(_Row row) => widget.favorites.any(
    (favorite) =>
        favorite.provider == row.provider.instance &&
        favorite.model == row.model.id,
  );

  static bool _is(BridgeModelChoice? choice, _Row row) =>
      choice?.instance == row.provider.instance &&
      choice?.model == row.model.id;

  bool _current(_Row row) => _is(widget.choice, row);

  bool _checked(_Row row) =>
      widget.several?.any((choice) => _is(choice, row)) ?? _current(row);

  List<_Row> get _all => [
    for (final provider in widget.providers)
      for (final model in provider.models) (provider: provider, model: model),
  ];

  List<_Row> _starredFirst(List<_Row> rows) => [
    ...rows.where(_starred),
    ...rows.where((row) => !_starred(row)),
  ];

  List<_Row> _found(String wanted) {
    final tokens = wanted.split(RegExp(r'\s+'));
    int? rank(_Row row) {
      final names = [
        row.model.name.toLowerCase(),
        ?row.model.shortName?.toLowerCase(),
      ];
      final text = [
        ...names,
        ?row.model.subProvider?.toLowerCase(),
        row.provider.name.toLowerCase(),
      ].join(' ');
      if (!tokens.every(text.contains)) return null;
      if (names.contains(wanted)) return 0;
      return names.any((name) => tokens.every(name.contains)) ? 1 : 2;
    }

    final rows = _starredFirst(_all);
    return [
      for (final wantedRank in const [0, 1, 2])
        ...rows.where((row) => rank(row) == wantedRank),
    ];
  }

  bool _hidden(_Row row) =>
      row.model.isLegacy && !_starred(row) && _section != _favoritesSection;

  List<_Row> get _listed {
    if (_section == _favoritesSection) {
      return [
        for (final favorite in widget.favorites)
          ..._all.where(
            (row) =>
                row.provider.instance == favorite.provider &&
                row.model.id == favorite.model,
          ),
      ];
    }
    return _starredFirst([
      for (final row in _all)
        if (row.provider.instance == _section) row,
    ]);
  }

  ({List<_Row> rows, bool more}) _rows() {
    final wanted = _query.text.trim().toLowerCase();
    if (wanted.isNotEmpty) return (rows: _found(wanted), more: false);
    final listed = _listed;
    final shown = listed.where((row) => !_hidden(row));
    return (
      rows: [...shown, if (_legacy) ...listed.where(_hidden)],
      more: listed.any(_hidden),
    );
  }

  Picker _picker(({List<_Row> rows, bool more}) shown) {
    final rows = shown.rows;
    return Picker(
      count: rows.length + (shown.more ? 1 : 0),
      chosen: _chosen,
      onChoose: (index) => setState(() {
        _chosen = index;
        _starring = false;
      }),
      onTake: (index) => index < rows.length
          ? _take(rows[index])
          : setState(() {
              _legacy = !_legacy;
              _chosen = _legacy ? index : _rows().rows.length;
            }),
      field: _query,
      onEscape: _close,
    );
  }

  void _take(_Row row) {
    if (!row.provider.available) return;
    if (HardwareKeyboard.instance.isShiftPressed) {
      if (widget.onSeveral case final onSeveral?) {
        return onSeveral(_toggled(row));
      }
    }
    if (widget.several != null) widget.onSeveral?.call(null);
    if (_current(row)) {
      if (widget.docked) return _focusLevels();
      return _close();
    }
    _toLevels = widget.docked;
    widget.onChanged(_choiceOf(row));
    if (!widget.docked) _close();
  }

  static BridgeModelChoice _choiceOf(_Row row) => BridgeModelChoice(
    instance: row.provider.instance,
    model: row.model.id,
    optionIds: const [],
    values: const [],
  );

  List<BridgeModelChoice>? _toggled(_Row row) {
    final chosen = widget.several ?? [?widget.choice];
    final next = chosen.any((choice) => _is(choice, row))
        ? [
            for (final choice in chosen)
              if (!_is(choice, row)) choice,
          ]
        : [...chosen, _choiceOf(row)];
    if (next.length > 1) return next;
    if (next.firstOrNull case final only? when only != widget.choice) {
      widget.onChanged(only);
    }
    return null;
  }

  void _star(_Row row) => widget.onFavorite(
    BridgeModelFavorite(provider: row.provider.instance, model: row.model.id),
  );

  _Row? get _highlighted {
    final rows = _rows().rows;
    return rows.isEmpty || _chosen >= rows.length ? null : rows[_chosen];
  }

  KeyEventResult _fieldKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final row = _highlighted;
    final selection = _query.selection;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.enter when _starring && row != null:
        if (event is KeyDownEvent) _star(row);
      case LogicalKeyboardKey.arrowRight when _starring && row != null:
        if (event is KeyDownEvent) _take(row);
      case LogicalKeyboardKey.arrowRight
          when row != null &&
              selection.isCollapsed &&
              selection.baseOffset == _query.text.length:
        setState(() => _starring = true);
      case LogicalKeyboardKey.arrowLeft when _starring:
        setState(() => _starring = false);
      case LogicalKeyboardKey.arrowLeft when _query.text.isEmpty:
        _railNode(_sections.contains(_section) ? _section : _favoritesSection)
            .requestFocus();
      default:
        return _picker(_rows()).key(event);
    }
    return KeyEventResult.handled;
  }

  void _pick(String section) {
    _query.clear();
    _section = section;
    final current = _listed.where(_current).firstOrNull;
    setState(() {
      _legacy = current != null && _hidden(current);
      _chosen = 0;
      _starring = false;
    });
    _field.requestFocus();
  }

  void toggle() => _menu.isShowing ? _close() : show();

  void showLevels() {
    show();
    afterBuild(() => _options.currentState?.focusLevels(orOptions: true));
  }

  void showPermissions() {
    show();
    afterBuild(() => _permissionsMenu.currentState?.toggle());
  }

  void show() {
    if (_menu.isShowing) return;
    final current = widget.choice?.instance;
    final pickable = widget.providers.where((provider) => provider.available);
    _section = _favoritesSection;
    final starred = _listed.any((row) => row.provider.available);
    _before = FocusManager.instance.primaryFocus;
    _toLevels = false;
    _menu.show();
    _pick(
      starred
          ? _favoritesSection
          : pickable
                    .where((provider) => provider.instance == current)
                    .firstOrNull
                    ?.instance ??
                pickable.firstOrNull?.instance ??
                _favoritesSection,
    );
    final at = _rows().rows.indexWhere(_current);
    if (at > 0) _chosen = at;
    afterBuild(_field.requestFocus);
  }

  void _close() {
    if (!_menu.isShowing) return;
    _menu.hide();
    final before = _before;
    if (before?.context?.mounted ?? false) before!.requestFocus();
  }

  Widget _railButton({
    required String section,
    required String tooltip,
    required Widget icon,
    bool available = true,
  }) {
    final ws = context.ws;
    final node = _railNode(section);
    return Tooltip(
      message: tooltip,
      child: Semantics(
        button: true,
        selected: _section == section,
        label: tooltip,
        excludeSemantics: true,
        child: InkWell(
          focusNode: node,
          onFocusChange: (_) => setState(() {}),
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          onTap: () => _pick(section),
          child: SizedBox(
            width: _railWidth,
            height: 36,
            child: Stack(
              alignment: Alignment.center,
              children: [
                Container(
                  width: 36,
                  height: 36,
                  alignment: Alignment.center,
                  decoration: node.hasFocus
                      ? roundedBox(null, border: ws.accent)
                      : null,
                  child: Opacity(opacity: available ? 1 : 0.5, child: icon),
                ),
                if (_section == section)
                  Positioned(
                    right: 0,
                    child: Container(
                      key: const Key('model rail marker'),
                      width: 3,
                      height: 20,
                      decoration: BoxDecoration(
                        color: ws.accent,
                        borderRadius: const BorderRadius.horizontal(
                          left: Radius.circular(3),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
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
        padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
        child: Column(
          spacing: WsMetrics.space1,
          children: [
            _railButton(
              section: _favoritesSection,
              tooltip: 'Favorites',
              icon: Icon(
                LucideIcons.star,
                size: _markSize,
                color: ws.textMuted,
              ),
            ),
            Divider(height: 1, thickness: 1, color: ws.border),
            for (final provider in widget.providers)
              _railButton(
                section: provider.instance,
                tooltip: provider.name,
                available: provider.available,
                icon: ProviderMark(
                  instance: provider.instance,
                  name: provider.name,
                  size: _markSize,
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _starButton(_Row row, {required bool starring}) {
    final ws = context.ws;
    final starred = _starred(row);
    return Tooltip(
      message: starred ? 'Remove from favorites' : 'Add to favorites',
      child: GestureDetector(
        key: Key('favorite ${row.model.id}'),
        behavior: HitTestBehavior.opaque,
        onTap: () => _star(row),
        child: Container(
          padding: const EdgeInsets.all(2),
          decoration: starring ? roundedBox(null, border: ws.accent) : null,
          child: starred
              ? Icon(
                  Icons.star_rounded,
                  size: WsMetrics.iconSm,
                  color: ws.warning,
                )
              : Icon(
                  LucideIcons.star,
                  size: WsMetrics.iconSm,
                  color: ws.textFaint,
                ),
        ),
      ),
    );
  }

  Widget _list(BuildContext context, ({List<_Row> rows, bool more}) shown) {
    final ws = context.ws;
    final rows = shown.rows;
    final favorites =
        _query.text.trim().isEmpty && _section == _favoritesSection;
    if (rows.isEmpty && !shown.more) {
      return Center(
        child: Text(
          favorites ? 'No favorites yet' : 'No models found',
          style: compactStyle(ws.textMuted),
        ),
      );
    }
    return _picker(shown).menu((index, take) {
      if (index >= rows.length) {
        return MenuRow(
          label: _legacy ? 'Show less' : 'Show more',
          icon: _legacy ? LucideIcons.chevronUp : LucideIcons.chevronDown,
          onTap: take,
        );
      }
      final row = rows[index];
      final starring = _starring && index == _chosen;
      return MenuRow.custom(
        key: Key('model ${row.provider.instance} ${row.model.id}'),
        onTap: take,
        disabledReason: row.provider.available ? null : 'Unavailable',
        leading: ProviderMark(
          instance: row.provider.instance,
          name: row.provider.name,
        ),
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
            if (row.model.subProvider case final sub?)
              Flexible(
                child: Text(
                  sub,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: smallStyle(ws.textFaint),
                ),
              ),
            if (row.model.isNew) const _Badge('New'),
            if (!row.provider.available) const _Badge('Unavailable'),
          ],
        ),
        checked: _checked(row),
        trailing: starring || (!favorites && _starred(row)) || index == _chosen
            ? _starButton(row, starring: starring)
            : null,
      );
    });
  }

  Widget _search(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: ModelOptionsColumnState.headerHeight,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: ruledBox(ws),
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

  Widget _panel(BuildContext context) {
    final ws = context.ws;
    final choice = widget.choice;
    final model = widget.providers
        .where((provider) => provider.instance == choice?.instance)
        .expand((provider) => provider.models)
        .where((model) => model.id == choice?.model)
        .firstOrNull;
    return CallbackShortcuts(
      bindings: {const Keys(LogicalKeyboardKey.escape).activator: _close},
      child: FocusScope(
        child: FloatingPanel(
          key: const Key('model picker'),
          width: math.min(
            _panelWidth,
            MediaQuery.widthOf(context) - 2 * WsMetrics.space1,
          ),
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
                        if (_query.text.trim().isEmpty) _rail(context),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              _search(context),
                              Expanded(child: _list(context, _rows())),
                            ],
                          ),
                        ),
                        Container(
                          width: _optionsWidth,
                          decoration: BoxDecoration(
                            color: ws.subtle,
                            border: Border(left: BorderSide(color: ws.border)),
                          ),
                          child: ModelOptionsColumn(
                            key: _options,
                            model: model,
                            choice: choice,
                            onChanged: widget.onChanged,
                            onLeave: _field.requestFocus,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
                ModelPickerFooter(
                  model: model,
                  choice: choice,
                  onChanged: widget.onChanged,
                  permissions: _permissions(),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget? _permissions() =>
      switch ((widget.permissions, widget.onPermissions)) {
        (final value?, final onChanged?) => PermissionsMenu(
          value: value,
          note: widget.permissionsNote,
          onChanged: onChanged,
          group: modelPickerGroup,
          menu: _permissionsMenu,
        ),
        _ => null,
      };

  List<String> get _names => [
    for (final choice in widget.several ?? const <BridgeModelChoice>[])
      modelNameOf(widget.providers, choice),
  ];

  Widget _severalChip() {
    final names = _names;
    final marks = [
      for (final instance in {
        for (final choice in widget.several!) choice.instance,
      })
        ProviderMark(
          instance: instance,
          name:
              widget.providers
                  .where((provider) => provider.instance == instance)
                  .firstOrNull
                  ?.name ??
              instance,
        ),
    ];
    return StartChip(
      icon: LucideIcons.bot,
      bare: widget.docked,
      leading: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: marks.take(_marks).toList(),
      ),
      label: [
        ...names.take(_named),
        if (names.length > _named) '${names.length - _named} more',
      ].join(', '),
      menu: true,
    );
  }

  Widget _chip() {
    if (widget.several != null) return _severalChip();
    final choice = widget.choice;
    final model = choice == null ? null : modelOf(widget.providers, choice);
    final provider = widget.providers
        .where((provider) => provider.instance == choice?.instance)
        .firstOrNull;
    return StartChip(
      icon: LucideIcons.bot,
      bare: widget.docked,
      leading: provider == null
          ? null
          : ProviderMark(instance: provider.instance, name: provider.name),
      label: model?.chipName ?? choice?.model ?? widget.unset,
      suffix: choice == null || model == null
          ? null
          : ModelTraitsLabel(model: model, choice: choice),
      menu: true,
    );
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    above: widget.docked,
    end: widget.docked,
    controller: _menu,
    group: modelPickerGroup,
    height: _bodyHeight + _footerHeight,
    width: _panelWidth,
    onTapOutside: (_) => _menu.hide(),
    menu: _panel,
    child: Tooltip(
      message: widget.several == null ? 'Model' : _names.join(', '),
      child: InkWell(
        borderRadius: BorderRadius.circular(
          widget.docked ? WsMetrics.radiusRound : WsMetrics.radius,
        ),
        onTap: toggle,
        child: _chip(),
      ),
    ),
  );
}

class _Badge extends StatelessWidget {
  const _Badge(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
      decoration: roundedBox(null, border: ws.borderStrong),
      child: Text(text, style: smallStyle(ws.textMuted)),
    );
  }
}
