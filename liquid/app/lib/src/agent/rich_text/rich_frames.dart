part of 'rich_look.dart';

const _codePadding = EdgeInsets.symmetric(horizontal: WsMetrics.space4);

void _write(RichDraft draft, LineFieldState field, TextRange range, String to) {
  final TextEditingValue(:text, :selection) = field.value;
  final by = to.length - (range.end - range.start);
  int moved(int offset) => offset >= range.end ? offset + by : offset;
  draft.asIs(
    () => field.userUpdate(
      TextEditingValue(
        text: text.replaceRange(range.start, range.end, to),
        selection: selection.isValid
            ? selection.copyWith(
                baseOffset: moved(selection.baseOffset),
                extentOffset: moved(selection.extentOffset),
              )
            : selection,
      ),
      null,
    ),
  );
}

class _Rule extends StatelessWidget {
  const _Rule();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
    child: ColoredBox(
      color: context.ws.border,
      child: const SizedBox(height: 1, width: double.infinity),
    ),
  );
}

class _Quote extends StatelessWidget {
  const _Quote({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: BorderDirectional(
        start: BorderSide(
          color: context.ws.textMuted.withValues(alpha: 0.35),
          width: 2,
        ),
      ),
    ),
    child: Padding(
      padding: const EdgeInsetsDirectional.only(start: WsMetrics.space4),
      child: child,
    ),
  );
}

class _Item extends StatelessWidget {
  const _Item({
    required this.kind,
    required this.depth,
    required this.marker,
    required this.checked,
    required this.style,
    required this.draft,
    required this.child,
  });

  static const _indent = 20.0;
  static const _bullets = ['•', '◦', '▪'];

  final LineKind kind;
  final int depth;
  final String marker;
  final bool checked;
  final TextStyle style;
  final RichDraft draft;
  final Widget child;

  void _check(BuildContext context) {
    final at = LineFieldState.lineOf(context);
    if (at == null) return;
    final (:field, :line) = at;
    final box = field.lines.shown(line).indexOf('[') + 1;
    if (box == 0) return;
    final start = field.lines.startOf(line) + box;
    _write(
      draft,
      field,
      TextRange(start: start, end: start + 1),
      checked ? ' ' : 'x',
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final size = MediaQuery.textScalerOf(context).scale(style.fontSize!);
    final mark = kind == LineKind.task
        ? LineSolid(
            child: Semantics(
              checked: checked,
              label: 'Task done',
              onTap: () => _check(context),
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => _check(context),
                  child: Icon(
                    checked ? LucideIcons.squareCheck : LucideIcons.square,
                    size: size,
                    color: checked ? ws.accent : ws.textMuted,
                  ),
                ),
              ),
            ),
          )
        : Text(
            kind == LineKind.ordered ? marker : _bullets[depth % 3],
            style: style.copyWith(color: ws.textMuted),
          );
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(width: _indent * depth),
        ConstrainedBox(
          constraints: const BoxConstraints(minWidth: _indent),
          child: Padding(
            padding: const EdgeInsetsDirectional.only(end: WsMetrics.space2),
            child: SizedBox(
              height: size * style.height!,
              child: Align(
                alignment: AlignmentDirectional.centerEnd,
                widthFactor: 1,
                child: mark,
              ),
            ),
          ),
        ),
        Expanded(child: child),
      ],
    );
  }
}

enum _Part { top, middle, bottom }

class _Slab extends CustomPainter {
  const _Slab(this.part, this.color, this.border);

  final _Part part;
  final Color color;
  final Color border;

  @override
  void paint(Canvas canvas, Size size) {
    const radius = WsMetrics.radius;
    final top = part == _Part.top ? 0.0 : -2 * radius;
    final bottom = size.height + (part == _Part.bottom ? 0 : 2 * radius);
    final box = RRect.fromRectAndRadius(
      Rect.fromLTRB(0, top, size.width, bottom),
      const Radius.circular(radius),
    );
    canvas
      ..save()
      ..clipRect(Offset.zero & size)
      ..drawRRect(box, Paint()..color = color)
      ..drawRRect(
        box.deflate(0.5),
        Paint()
          ..color = border
          ..style = PaintingStyle.stroke,
      )
      ..restore();
  }

  @override
  bool shouldRepaint(_Slab old) =>
      old.part != part || old.color != color || old.border != border;
}

class _CodePart extends StatelessWidget {
  const _CodePart({required this.part, required this.child});

  final _Part part;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: _Slab(part, context.ws.recess, context.ws.border),
    child: child,
  );
}

class _CodeLine extends StatelessWidget {
  const _CodeLine({required this.end, required this.child});

  final bool end;
  final Widget child;

  @override
  Widget build(BuildContext context) => _CodePart(
    part: end ? _Part.bottom : _Part.middle,
    child: Padding(padding: _codePadding, child: child),
  );
}

class _CodeEnd extends StatelessWidget {
  const _CodeEnd();

  @override
  Widget build(BuildContext context) => const _CodePart(
    part: _Part.bottom,
    child: SizedBox(height: WsMetrics.space3, width: double.infinity),
  );
}

class _CodeHeader extends StatelessWidget {
  const _CodeHeader({required this.language, required this.draft});

  final String language;
  final RichDraft draft;

  void _choose(BuildContext context, String chosen) {
    final at = LineFieldState.lineOf(context);
    if (at == null) return;
    final (:field, :line) = at;
    final block = draft.kinds.blockAt(line);
    if (block == null) return;
    final fence = draft.kinds[line].fence!;
    final start = field.lines.startOf(line) + fence.length;
    final range = TextRange(start: start, end: field.lines.endOf(line));
    final by = chosen.length - (range.end - range.start);
    final end = field.lines.endOf(block.closed ? block.last - 1 : block.last);
    _write(draft, field, range, chosen);
    field.select(TextSelection.collapsed(offset: end + by), null);
  }

  @override
  Widget build(BuildContext context) {
    final field = LineFieldState.lineOf(context)?.field;
    final known = languageOf('x.${language.toLowerCase()}');
    return _CodePart(
      part: _Part.top,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space4,
          WsMetrics.space2,
          WsMetrics.space4,
          WsMetrics.space1,
        ),
        child: LineSolid(
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            child: LanguagePicker(
              language: known.isEmpty ? language : known,
              onChosen: (chosen) => _choose(context, chosen),
              onClosed: () => field?.widget.focusNode.requestFocus(),
            ),
          ),
        ),
      ),
    );
  }
}
