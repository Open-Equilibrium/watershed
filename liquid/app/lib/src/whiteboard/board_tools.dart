import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/drawing.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'board.dart';
import 'board_controller.dart';
import 'board_painter.dart';

const _customGrid = [
  '#1e1e1e',
  '#e03131',
  '#2f9e44',
  '#1971c2',
  '#f08c00',
  '#9c36b5',
  '#868e96',
  '#c2255c',
  '#0ca678',
  '#1098ad',
  '#fab005',
  '#5f3dc4',
];

const _keys = {
  BoardTool.lasso: 'V',
  BoardTool.pen: 'P',
  BoardTool.highlighter: 'M',
  BoardTool.eraser: 'E',
  BoardTool.shape: 'S',
  BoardTool.text: 'T',
  BoardTool.hand: 'H',
};

const _zoomLabelWidth = 44.0;

const _barStroke = 14.0;

const _dotSizes = [5.0, 9.0, 14.0];

typedef _Options = (List<Widget>, ValueChanged<String>?);

IconData penIcon(BridgePen pen) => switch (pen) {
  BridgePen.ball => LucideIcons.pencil,
  BridgePen.brush => LucideIcons.brush,
  BridgePen.fountain || BridgePen.highlighter => LucideIcons.pen,
};

class BoardToolBars extends StatefulWidget {
  const BoardToolBars({super.key, required this.board});

  final BoardController board;

  @override
  State<BoardToolBars> createState() => _BoardToolBarsState();
}

class _BoardToolBarsState extends State<BoardToolBars> {
  BoardTool? _variantsOf;
  var _inkOpen = false;

  BoardController get board => widget.board;

  @override
  void initState() {
    super.initState();
    boardTools.addListener(_closePopovers);
  }

  @override
  void dispose() {
    boardTools.removeListener(_closePopovers);
    super.dispose();
  }

  void _closePopovers() {
    if (_variantsOf == null && !_inkOpen) return;
    setState(() {
      _variantsOf = null;
      _inkOpen = false;
    });
  }

  void _closeInk(BuildContext context) {
    setState(() => _inkOpen = false);
    Focus.maybeOf(context, createDependency: false)?.requestFocus();
  }

  void _press(BoardTool tool) {
    if (boardTools.tool != tool) {
      boardTools.tool = tool;
    } else {
      setState(() => _variantsOf = _variantsOf == tool ? null : tool);
    }
  }

  void _setWidth(BoardTool tool, int width) {
    boardTools.update(() {
      boardTools.widths[tool] = width;
    });
  }

  void _edit(
    List<BridgeElement> elements, {
    String? color,
    int? width,
    bool? arrowhead,
  }) => unawaited(
    board.edit(
      change: [
        for (final element in elements)
          changeOf(
            element,
            frame: width != null && element.kind == BridgeElementKind.text
                ? Rect.fromLTWH(
                    element.x,
                    element.y,
                    element.w,
                    BoardPainter.textHeight(
                      element.text,
                      element.w,
                      width,
                      board.handDrawn,
                    ),
                  )
                : null,
            color: color,
            width: width,
            arrowhead: arrowhead,
          ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final mouse = RendererBinding.instance.mouseTracker;
    return ListenableBuilder(
      listenable: Listenable.merge([boardTools, board, mouse]),
      builder: (context, _) {
        final pointer = mouse.mouseIsConnected;
        final (options, ink) = _options(context, pointer);
        return Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (_inkOpen && ink != null) ...[
              _InkPicker(
                onPick: (color) {
                  ink(color);
                  _closeInk(context);
                },
                onClose: () => _closeInk(context),
              ),
              const SizedBox(height: WsMetrics.space2),
            ],
            if (options.isNotEmpty) ...[
              _Bar(key: const Key('whiteboard options'), children: options),
              const SizedBox(height: WsMetrics.space2),
            ],
            Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (_variantsOf case final tool?) ...[
                  Padding(
                    padding: EdgeInsets.only(
                      left:
                          WsMetrics.space1 +
                          WsMetrics.rowMenu * (tool == BoardTool.pen ? 1 : 3),
                      bottom: WsMetrics.space2,
                    ),
                    child: tool == BoardTool.pen
                        ? _penVariants(context)
                        : _eraserVariants(),
                  ),
                ],
                _Bar(
                  key: const Key('whiteboard tools'),
                  children: [
                    _tool(BoardTool.lasso, LucideIcons.lasso, 'Lasso', pointer),
                    _tool(
                      BoardTool.pen,
                      penIcon(boardTools.pen),
                      'Pen',
                      pointer,
                      onPressed: () => _press(BoardTool.pen),
                    ),
                    _tool(
                      BoardTool.highlighter,
                      LucideIcons.highlighter,
                      'Highlighter',
                      pointer,
                    ),
                    _tool(
                      BoardTool.eraser,
                      boardTools.wholeEraser
                          ? LucideIcons.trash
                          : LucideIcons.eraser,
                      'Eraser',
                      pointer,
                      onPressed: () => _press(BoardTool.eraser),
                    ),
                    _tool(
                      BoardTool.shape,
                      LucideIcons.shapes,
                      'Shape',
                      pointer,
                    ),
                    _tool(BoardTool.text, LucideIcons.type, 'Text', pointer),
                    _tool(BoardTool.hand, LucideIcons.hand, 'Hand', pointer),
                    const _Separator(),
                    Segments<bool>(
                      key: const Key('whiteboard style'),
                      options: const [(true, 'Hand-drawn'), (false, 'Clean')],
                      selected: board.handDrawn,
                      onSelect: (hand) {
                        if (hand != board.handDrawn) {
                          unawaited(board.toggleStyle());
                        }
                      },
                    ),
                  ],
                ),
              ],
            ),
          ],
        );
      },
    );
  }

  Widget _penVariants(BuildContext context) => _Variants(
    key: const Key('pen variants'),
    choices: [
      for (final (pen, icon, name) in const [
        (BridgePen.ball, LucideIcons.pencil, 'Ball'),
        (BridgePen.fountain, LucideIcons.pen, 'Fountain'),
        (BridgePen.brush, LucideIcons.brush, 'Brush'),
      ])
        _Choice(
          key: ValueKey('variant ${pen.name}'),
          icon: icon,
          label: name,
          on: boardTools.pen == pen,
          onTap: () {
            boardTools.update(() => boardTools.pen = pen);
            setState(() => _variantsOf = null);
          },
        ),
    ],
    footer: Text(
      'Hold at the end of a stroke to snap a shape',
      style: TextStyle(
        fontSize: WsMetrics.fsSmall,
        color: context.ws.textFaint,
      ),
    ),
  );

  Widget _eraserVariants() => _Variants(
    key: const Key('eraser variants'),
    choices: [
      for (final (whole, icon, name) in const [
        (false, LucideIcons.eraser, 'Partial'),
        (true, LucideIcons.trash, 'Whole'),
      ])
        _Choice(
          key: ValueKey('variant ${name.toLowerCase()}'),
          icon: icon,
          label: name,
          on: boardTools.wholeEraser == whole,
          onTap: () {
            boardTools.update(() => boardTools.wholeEraser = whole);
            setState(() => _variantsOf = null);
          },
        ),
    ],
  );

  Widget _tool(
    BoardTool tool,
    IconData icon,
    String name,
    bool pointer, {
    VoidCallback? onPressed,
  }) {
    final key = _keys[tool]!;
    return LiquidIconButton(
      key: ValueKey('tool ${tool.name}'),
      icon: icon,
      tooltip: '$name ($key)',
      caption: pointer ? key : null,
      on: boardTools.tool == tool,
      onPressed:
          onPressed ??
          () {
            boardTools.tool = tool;
          },
    );
  }

  _Options _options(BuildContext context, bool pointer) {
    final tools = boardTools;
    final tool = tools.tool;
    final selection = board.selection;
    void pickTool(String color) =>
        tools.update(() => tools.colors[tool] = color);
    switch (tool) {
      case BoardTool.pen:
        return (
          [
            ..._inks(context, inkColors, tools.colorOf(tool), pickTool, tool),
            const _Separator(),
            ..._widths(tools.widthOf(tool), (width) => _setWidth(tool, width)),
          ],
          (color) => tools.keepInk(tool, color),
        );
      case BoardTool.shape:
        return (
          [
            for (final (kind, icon, name, key) in const [
              (
                ShapeKind.snap,
                LucideIcons.lineSquiggle,
                'Snap a drawn shape',
                null,
              ),
              (ShapeKind.rectangle, LucideIcons.square, 'Rectangle', 'R'),
              (ShapeKind.ellipse, LucideIcons.circle, 'Ellipse', 'O'),
              (ShapeKind.line, LucideIcons.slash, 'Line', 'L'),
              (ShapeKind.arrow, LucideIcons.moveUpRight, 'Arrow', 'A'),
            ])
              LiquidIconButton(
                key: ValueKey('shape ${kind.name}'),
                icon: icon,
                tooltip: key == null ? name : '$name ($key)',
                caption: key != null && pointer ? key : null,
                on: tools.shape == kind,
                onPressed: () {
                  tools.update(() => tools.shape = kind);
                },
              ),
            const _Separator(),
            ..._inks(context, inkColors, tools.colorOf(tool), pickTool, tool),
            const _Separator(),
            ..._widths(tools.widthOf(tool), (width) => _setWidth(tool, width)),
          ],
          (color) => tools.keepInk(tool, color),
        );
      case BoardTool.highlighter:
        return (
          [
            ..._inks(
              context,
              highlightColors,
              tools.colorOf(tool),
              pickTool,
              tool,
            ),
            const _Separator(),
            ..._widths(tools.widthOf(tool), (width) => _setWidth(tool, width)),
          ],
          (color) => tools.keepInk(tool, color),
        );
      case BoardTool.eraser:
        return (
          [
            Segments<bool>(
              options: const [(false, 'All ink'), (true, 'Highlighter only')],
              selected: tools.highlighterOnly,
              onSelect: (only) {
                tools.update(() => tools.highlighterOnly = only);
              },
            ),
            const _Separator(),
            ..._widths(
              tools.widthOf(tool),
              (width) => _setWidth(tool, width),
              dots: true,
            ),
          ],
          null,
        );
      case BoardTool.text:
        return (
          [
            ..._inks(context, inkColors, tools.colorOf(tool), pickTool, tool),
            const _Separator(),
            _textSizes(tools.widthOf(tool), (size) => _setWidth(tool, size)),
          ],
          (color) => tools.keepInk(tool, color),
        );
      case BoardTool.lasso when selection.isNotEmpty:
        final first = selection.first;
        final shapes = [
          for (final element in selection)
            if (element.kind != BridgeElementKind.text) element,
        ];
        final texts = [
          for (final element in selection)
            if (element.kind == BridgeElementKind.text) element,
        ];
        final lines = [
          for (final element in shapes)
            if (element.kind == BridgeElementKind.shape &&
                element.shape == BridgeShape.line)
              element,
        ];
        void pickSelected(String color) => _edit(selection, color: color);
        return (
          [
            ..._inks(context, inkColors, first.color, pickSelected, null),
            if (shapes.isNotEmpty) ...[
              const _Separator(),
              ..._widths(
                shapes.first.width,
                (width) => _edit(shapes, width: width),
              ),
            ],
            if (texts.isNotEmpty) ...[
              const _Separator(),
              _textSizes(
                texts.first.width,
                (size) => _edit(texts, width: size),
              ),
            ],
            if (lines.isNotEmpty) ...[
              const _Separator(),
              Segments<bool>(
                options: const [(false, 'No arrowhead'), (true, 'Arrowhead')],
                selected: lines.first.arrowhead,
                onSelect: (on) => _edit(lines, arrowhead: on),
              ),
            ],
            const _Separator(),
            LiquidIconButton(
              key: const Key('whiteboard delete'),
              icon: LucideIcons.trash,
              tooltip: 'Delete',
              onPressed: () =>
                  unawaited(board.edit(remove: [...board.selected])),
            ),
          ],
          pickSelected,
        );
      case BoardTool.lasso || BoardTool.hand:
        return (const [], null);
    }
  }

  List<Widget> _inks(
    BuildContext context,
    List<String> palette,
    String on,
    ValueChanged<String> pick,
    BoardTool? keep,
  ) {
    final ws = context.ws;
    final kept = keep == null ? null : boardTools.customInks[keep];
    return [
      for (final color in palette)
        _Swatch(
          key: ValueKey('color $color'),
          color: inkColor(ws, color),
          on: color == on,
          onTap: () => pick(color),
        ),
      if (kept != null)
        _Swatch(
          key: const ValueKey('custom ink'),
          color: inkColor(ws, kept),
          on: kept == on,
          onTap: () => pick(kept),
        ),
      LiquidIconButton(
        key: const ValueKey('custom color'),
        icon: LucideIcons.plus,
        tooltip: 'Custom color…',
        on: _inkOpen,
        onPressed: () => setState(() => _inkOpen = !_inkOpen),
      ),
    ];
  }

  List<Widget> _widths(int on, ValueChanged<int> pick, {bool dots = false}) => [
    for (var width = 0; width < 3; width++)
      _Width(
        key: ValueKey('width $width'),
        width: width,
        dot: dots,
        on: width == on,
        onTap: () => pick(width),
      ),
  ];

  Widget _textSizes(int on, ValueChanged<int> pick) => Segments<int>(
    key: const Key('whiteboard text sizes'),
    options: const [(0, 'S'), (1, 'M'), (2, 'L'), (3, 'XL')],
    selected: on,
    onSelect: pick,
  );
}

class ZoomBar extends StatelessWidget {
  const ZoomBar({super.key, required this.board, required this.size});

  final BoardController board;
  final Size Function() size;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: board,
    builder: (context, _) => _Bar(
      key: const Key('whiteboard zoom'),
      children: [
        LiquidIconButton(
          key: const Key('zoom out'),
          icon: LucideIcons.minus,
          tooltip: 'Zoom out',
          onPressed: () => board.zoomTo(board.zoom / 1.25, size()),
        ),
        SizedBox(
          width: _zoomLabelWidth,
          child: Text(
            '${(board.zoom * 100).round()} %',
            textAlign: TextAlign.center,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              color: context.ws.textMuted,
            ),
          ),
        ),
        LiquidIconButton(
          key: const Key('zoom in'),
          icon: LucideIcons.plus,
          tooltip: 'Zoom in',
          onPressed: () => board.zoomTo(board.zoom * 1.25, size()),
        ),
      ],
    ),
  );
}

class _Variants extends StatelessWidget {
  const _Variants({super.key, required this.choices, this.footer});

  final List<Widget> choices;
  final Widget? footer;

  @override
  Widget build(BuildContext context) => FloatingPanel(
    padding: const EdgeInsets.all(WsMetrics.space3),
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(mainAxisSize: MainAxisSize.min, children: choices),
        if (footer case final footer?) ...[
          const SizedBox(height: WsMetrics.space3),
          footer,
        ],
      ],
    ),
  );
}

class _Choice extends StatelessWidget {
  const _Choice({
    super.key,
    required this.icon,
    required this.label,
    required this.on,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool on;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final color = on ? ws.accent : ws.textMuted;
    return Semantics(
      button: true,
      selected: on,
      label: label,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        child: Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: BoxDecoration(
            color: on ? ws.accentSubtle : null,
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: WsMetrics.iconMd, color: color),
              const SizedBox(height: WsMetrics.space1),
              Text(
                label,
                style: TextStyle(fontSize: WsMetrics.fsCaption, color: color),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _InkPicker extends StatefulWidget {
  const _InkPicker({required this.onPick, required this.onClose});

  final ValueChanged<String> onPick;
  final VoidCallback onClose;

  @override
  State<_InkPicker> createState() => _InkPickerState();
}

class _InkPickerState extends State<_InkPicker> {
  final _hex = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _hex.dispose();
    super.dispose();
  }

  void _submit(String text) {
    final typed = text.trim().toLowerCase();
    final hex = typed.startsWith('#') ? typed : '#$typed';
    if (isHexInk(hex)) {
      widget.onPick(hex);
    } else {
      setState(() => _error = 'Use six hex digits, such as #1e90ff');
    }
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    onKeyEvent: (_, event) {
      if (event is KeyDownEvent &&
          event.logicalKey == LogicalKeyboardKey.escape) {
        widget.onClose();
      }
      return KeyEventResult.handled;
    },
    child: FloatingPanel(
      key: const Key('custom colors'),
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final row in [_customGrid.take(6), _customGrid.skip(6)])
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final hex in row)
                  _GridInk(
                    key: ValueKey('grid $hex'),
                    hex: hex,
                    onTap: () => widget.onPick(hex),
                  ),
              ],
            ),
          const SizedBox(height: WsMetrics.space3),
          SizedBox(
            width: WsMetrics.rowMenu * 6,
            child: TextField(
              key: const Key('custom hex'),
              controller: _hex,
              style: TextStyle(fontSize: WsMetrics.fsCompact),
              decoration: InputDecoration(
                isDense: true,
                hintText: '#rrggbb',
                errorText: _error,
              ),
              onChanged: (_) {
                if (_error != null) setState(() => _error = null);
              },
              onSubmitted: _submit,
            ),
          ),
        ],
      ),
    ),
  );
}

class _GridInk extends StatelessWidget {
  const _GridInk({super.key, required this.hex, required this.onTap});

  final String hex;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: hex,
    child: InkWell(
      onTap: onTap,
      customBorder: const CircleBorder(),
      child: SizedBox(
        width: WsMetrics.rowMenu,
        height: WsMetrics.rowMenu,
        child: Center(
          child: Container(
            width: WsMetrics.iconMd,
            height: WsMetrics.iconMd,
            decoration: BoxDecoration(
              color: inkColor(context.ws, hex),
              shape: BoxShape.circle,
            ),
          ),
        ),
      ),
    ),
  );
}

class _Bar extends StatelessWidget {
  const _Bar({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => FloatingPanel(
    padding: const EdgeInsets.all(WsMetrics.space1),
    child: Row(mainAxisSize: MainAxisSize.min, children: children),
  );
}

class _Separator extends StatelessWidget {
  const _Separator();

  @override
  Widget build(BuildContext context) => Container(
    width: 1,
    height: WsMetrics.lhUi,
    margin: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
    color: context.ws.border,
  );
}

class _Swatch extends StatelessWidget {
  const _Swatch({
    super.key,
    required this.color,
    required this.on,
    required this.onTap,
  });

  final Color color;
  final bool on;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final dot = Container(
      width: WsMetrics.iconMd,
      height: WsMetrics.iconMd,
      decoration: BoxDecoration(
        color: color,
        shape: BoxShape.circle,
        border: Border.all(color: ws.border),
      ),
    );
    return Semantics(
      button: true,
      selected: on,
      label: 'Color',
      child: InkWell(
        onTap: onTap,
        customBorder: const CircleBorder(),
        child: SizedBox(
          width: WsMetrics.rowMenu,
          height: WsMetrics.rowMenu,
          child: Center(
            child: on
                ? Container(
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: ws.text,
                        width: WsMetrics.focusWidth,
                      ),
                    ),
                    child: Container(
                      padding: const EdgeInsets.all(WsMetrics.focusWidth),
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        color: ws.surface,
                      ),
                      child: dot,
                    ),
                  )
                : dot,
          ),
        ),
      ),
    );
  }
}

class _Width extends StatelessWidget {
  const _Width({
    super.key,
    required this.width,
    required this.dot,
    required this.on,
    required this.onTap,
  });

  final int width;
  final bool dot;
  final bool on;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final color = on ? ws.accent : ws.textMuted;
    final mark = dot
        ? Container(
            width: _dotSizes[width],
            height: _dotSizes[width],
            decoration: BoxDecoration(color: color, shape: BoxShape.circle),
          )
        : Container(
            width: _barStroke,
            height: const [1.5, 3.0, 5.0][width],
            decoration: BoxDecoration(
              color: color,
              borderRadius: BorderRadius.circular(WsMetrics.focusWidth),
            ),
          );
    return Tooltip(
      message: const ['Thin', 'Medium', 'Bold'][width],
      child: Semantics(
        button: true,
        selected: on,
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Container(
            width: WsMetrics.rowMenu,
            height: WsMetrics.rowMenu,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: on ? ws.accentSubtle : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: mark,
          ),
        ),
      ),
    );
  }
}
