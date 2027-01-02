part of 'condition_editor.dart';

const _hoverSide = Radius.circular(WsMetrics.radius - 1);

typedef _Line = ({
  String field,
  String test,
  String value,
  bool gone,
  String? note,
});

extension _ConditionLine on ConditionsState {
  Widget _line(int at, BridgeFilter condition, {bool framed = true}) {
    final ws = context.ws;
    final count = widget.conditions.length;
    final pending = at == count;
    final said = _said(condition, pending: pending);
    final sentence = _wordsOf(said);
    final lost = widget.known.byId(condition.field) == null;
    Widget part(_Part part, String text, EdgeInsets padding) {
      final name = part.name[0].toUpperCase() + part.name.substring(1);
      final opened = _draft != null && at == _openAt && _draft!.part == part;
      final struck = part == .field
          ? lost
          : said.gone && (part == .value || said.value.isEmpty);
      final color = struck
          ? ws.danger
          : part == .value && pending
          ? ws.textFaint
          : part == .field && framed
          ? ws.accent
          : ws.text;
      return _pressed(
        '$at ${part.name}',
        key: Key('condition ${part.name} $at'),
        keys: {.backspace: () => _remove(at), .delete: () => _remove(at)},
        label: '$name: $text',
        tooltip: part == .value ? text : null,
        expanded: opened,
        onPressed: () => _tapped(at, part),
        corners: framed && part == .field
            ? const .horizontal(left: _hoverSide)
            : .zero,
        fill: part != .field || !framed
            ? null
            : lost
            ? ws.dangerSubtle
            : ws.accentSubtle,
        padding: padding,
        child: Center(
          widthFactor: 1,
          child: OneLine(
            text,
            TextStyle(
              fontSize: WsMetrics.fsUi,
              color: color,
              fontWeight: part == .field ? WsMetrics.fwMedium : null,
              decoration: struck
                  ? .lineThrough
                  : opened
                  ? .underline
                  : null,
              decorationColor: color,
            ),
          ),
        ),
      );
    }

    final parts = Container(
      height: framed ? math.max(_rowHeight, touchFirst ? touchTarget : 0) : 30,
      decoration: framed ? roundedBox(ws.subtle, border: ws.border) : null,
      child: Row(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          Flexible(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 180),
              child: part(
                .field,
                said.field,
                .symmetric(horizontal: framed ? 9 : 6),
              ),
            ),
          ),
          part(
            .test,
            said.test,
            .only(left: framed ? 10 : 5, right: said.value.isEmpty ? 11 : 5),
          ),
          if (said.value.isNotEmpty)
            Flexible(
              child: part(.value, said.value, const .only(left: 5, right: 11)),
            ),
        ],
      ),
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: pending
          ? 'Condition: $sentence'
          : 'Condition ${at + 1} of $count: $sentence',
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .start,
        children: [
          SizedBox(
            height: framed ? null : WsMetrics.rowMenu,
            child: Row(
              mainAxisSize: framed ? .min : .max,
              children: [
                Flexible(
                  fit: framed ? .loose : .tight,
                  child: Align(
                    alignment: .centerLeft,
                    widthFactor: framed ? 1 : null,
                    child: parts,
                  ),
                ),
                const SizedBox(width: 2),
                LiquidIconButton(
                  key: Key('remove condition $at'),
                  icon: LucideIcons.x,
                  tooltip: 'Remove',
                  semanticsLabel: 'Remove: $sentence',
                  focusNode: _node('$at remove'),
                  onPressed: () => _remove(at),
                ),
              ],
            ),
          ),
          if (said.note case final note?)
            Padding(
              padding: .only(left: framed ? 9 : 6, top: 2, bottom: 2),
              child: ExcludeSemantics(
                child: Text(note, style: compactStyle(ws.warning)),
              ),
            ),
        ],
      ),
    );
  }

  Widget _add() {
    final ws = context.ws;
    return _pressed(
      'add',
      key: const Key('add condition'),
      label: 'Add a condition',
      expanded: _adding,
      onPressed: () {
        if (_leaveWithin()) start();
      },
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          SmallIcon(LucideIcons.plus, ws.textMuted),
          Text('condition', style: uiStyle(ws.textMuted)),
        ],
      ),
    );
  }

  Widget _keys(Map<LogicalKeyboardKey, VoidCallback> keys, Widget child) =>
      CallbackShortcuts(
        bindings: {
          for (final MapEntry(:key, :value) in keys.entries)
            SingleActivator(key): value,
        },
        child: child,
      );

  Widget _pressed(
    String node, {
    Key? key,
    Map<LogicalKeyboardKey, VoidCallback> keys = const {},
    required String label,
    String? tooltip,
    bool? expanded,
    bool? selected,
    required VoidCallback onPressed,
    BorderRadius? corners,
    Color? fill,
    EdgeInsets padding = const .symmetric(horizontal: WsMetrics.space3),
    required Widget child,
  }) => _keys(
    keys,
    ChromeButton(
      key: key,
      label: label,
      tooltip: tooltip,
      expanded: expanded,
      selected: selected,
      focusNode: _node(node),
      onPressed: onPressed,
      builder: (context, hovered, focused) {
        final radius = corners ?? .circular(WsMetrics.radius);
        return FocusRing(
          shown: focused,
          shape: RoundedRectangleBorder(borderRadius: radius),
          child: Container(
            height: corners != null
                ? null
                : touchFirst
                ? touchTarget
                : _rowHeight,
            padding: padding,
            decoration: BoxDecoration(
              color: fill ?? (hovered ? context.ws.hoverCard : null),
              borderRadius: radius,
            ),
            child: child,
          ),
        );
      },
    ),
  );

  Widget _problemLine(String problem) {
    final ws = context.ws;
    return Padding(
      padding: const .only(top: WsMetrics.space2, left: 2),
      child: Told(
        problem,
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            SmallIcon(LucideIcons.triangleAlert, ws.danger),
            Expanded(child: Text(problem, style: compactStyle(ws.danger))),
          ],
        ),
      ),
    );
  }

  Widget _input(
    String name,
    TextEditingController text, {
    required String label,
    required String hint,
    required VoidCallback onEnter,
    ValueChanged<String>? onChanged,
    ValueChanged<int>? onStep,
    String before = '',
    String after = '',
    bool wrong = false,
  }) {
    final ws = context.ws;
    OutlineInputBorder line(Color color, double width) => OutlineInputBorder(
      borderRadius: .circular(WsMetrics.radius),
      borderSide: BorderSide(color: color, width: width),
    );
    return _keys(
      {
        if (onStep != null) ...{
          .arrowDown: () => onStep(1),
          .arrowUp: () => onStep(-1),
        },
      },
      Semantics(
        label: label,
        validationResult: wrong ? .invalid : .none,
        child: TextField(
          contextMenuBuilder: fieldToolbar,
          key: Key('condition $name'),
          controller: text,
          focusNode: _node(name),
          onChanged: onChanged,
          onEditingComplete: () {},
          onSubmitted: (_) => onEnter(),
          style: uiStyle(ws.text),
          decoration: InputDecoration(
            isDense: true,
            floatingLabelBehavior: .always,
            hintText: hint,
            prefixText: before.isEmpty ? null : '$before ',
            suffixText: after.isEmpty ? null : ' $after',
            enabledBorder: wrong ? line(ws.danger, 2) : null,
            focusedBorder: wrong ? line(ws.danger, 2) : null,
          ),
        ),
      ),
    );
  }
}
