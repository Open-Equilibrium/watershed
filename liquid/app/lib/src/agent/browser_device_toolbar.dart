import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_viewport.dart';
import '../controls.dart';
import '../menu.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_device_frame.dart';

const _dimensionsMinWidth = 560.0;

DeviceViewport _withRatio(DeviceViewport viewport, double? ratio) => (
  width: viewport.width,
  height: viewport.height,
  preset: viewport.preset,
  aspectRatio: ratio,
);

class BrowserDeviceToolbar extends StatefulWidget {
  const BrowserDeviceToolbar({
    super.key,
    required this.viewport,
    required this.onChanged,
  });

  final DeviceViewport viewport;
  final ValueChanged<DeviceViewport?> onChanged;

  @override
  State<BrowserDeviceToolbar> createState() => _BrowserDeviceToolbarState();
}

class _BrowserDeviceToolbarState extends State<BrowserDeviceToolbar> {
  final _width = TextEditingController();
  final _height = TextEditingController();
  final _widthFocus = FocusNode(debugLabel: 'viewport width');
  final _heightFocus = FocusNode(debugLabel: 'viewport height');
  bool? _byWidth;

  @override
  void initState() {
    super.initState();
    _widthFocus.addListener(_leftFields);
    _heightFocus.addListener(_leftFields);
    _show();
  }

  @override
  void didUpdateWidget(BrowserDeviceToolbar old) {
    super.didUpdateWidget(old);
    final viewport = widget.viewport;
    final before = old.viewport;
    if ((before.width, before.height, before.preset) !=
        (viewport.width, viewport.height, viewport.preset)) {
      _show();
    }
  }

  @override
  void dispose() {
    _widthFocus.removeListener(_leftFields);
    _heightFocus.removeListener(_leftFields);
    _width.dispose();
    _height.dispose();
    _widthFocus.dispose();
    _heightFocus.dispose();
    super.dispose();
  }

  void _show() {
    final viewport = widget.viewport;
    writeText(_width, TextEditingValue(text: '${viewport.width}'));
    writeText(_height, TextEditingValue(text: '${viewport.height}'));
  }

  void _leftFields() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted && !_widthFocus.hasFocus && !_heightFocus.hasFocus) _commit();
  });

  DeviceViewport? _typed() {
    final width = int.tryParse(_width.text);
    final height = int.tryParse(_height.text);
    if (width == null || height == null) return null;
    if (!deviceDimensionFits(width) || !deviceDimensionFits(height)) {
      return null;
    }
    final size = _lockedSize(width, height);
    if (!deviceViewportFits(size.width, size.height)) return null;
    return (
      width: size.width,
      height: size.height,
      preset: null,
      aspectRatio: widget.viewport.aspectRatio,
    );
  }

  DeviceSize _lockedSize(int width, int height) {
    final ratio = widget.viewport.aspectRatio;
    final byWidth = _byWidth;
    if (ratio == null || byWidth == null) return (width: width, height: height);
    return sizeAtAspectRatio(
      (byWidth ? width : height).toDouble(),
      ratio,
      byWidth: byWidth,
    );
  }

  void _typedSize({required bool byWidth}) {
    _byWidth = byWidth;
    final ratio = widget.viewport.aspectRatio;
    final typed = int.tryParse((byWidth ? _width : _height).text);
    if (ratio != null && typed != null && deviceDimensionFits(typed)) {
      final fit = sizeAtAspectRatio(typed.toDouble(), ratio, byWidth: byWidth);
      writeText(
        byWidth ? _height : _width,
        TextEditingValue(text: '${byWidth ? fit.height : fit.width}'),
      );
    }
    setState(() {});
  }

  DeviceViewport? _pending() {
    final typed = _typed();
    final current = widget.viewport;
    final same =
        typed != null &&
        typed.width == current.width &&
        typed.height == current.height;
    return same ? null : typed;
  }

  void _commit() {
    final next = _pending();
    if (next == null) {
      _show();
    } else {
      widget.onChanged(next);
    }
  }

  void _rotate() {
    final base = _pending() ?? widget.viewport;
    final ratio = base.aspectRatio;
    widget.onChanged((
      width: base.height,
      height: base.width,
      preset: base.preset,
      aspectRatio: ratio == null ? null : 1 / ratio,
    ));
  }

  void _toggleLock() {
    final viewport = widget.viewport;
    if (viewport.aspectRatio != null) {
      widget.onChanged(_withRatio(viewport, null));
      return;
    }
    final typed = _typed();
    if (typed != null) {
      widget.onChanged(_withRatio(viewport, typed.width / typed.height));
    }
  }

  Widget _sizeField(String name, TextEditingController text, FocusNode focus) {
    final ws = context.ws;
    final byWidth = name == 'width';
    final invalid = _typed() == null;
    return Semantics(
      label: 'Viewport $name',
      child: SizedBox(
        width: 56,
        height: WsMetrics.rowMenu,
        child: TextField(
          key: Key('viewport $name'),
          controller: text,
          focusNode: focus,
          keyboardType: TextInputType.number,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          onChanged: (_) => _typedSize(byWidth: byWidth),
          onSubmitted: (_) => _commit(),
          style: monoStyle(context, color: invalid ? ws.danger : ws.text),
          decoration: InputDecoration(
            isDense: true,
            contentPadding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space2,
              vertical: WsMetrics.space1,
            ),
            border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Browser device toolbar',
      child: _bar(context, withDimensions: box.maxWidth >= _dimensionsMinWidth),
    ),
  );

  Widget _bar(BuildContext context, {required bool withDimensions}) {
    final ws = context.ws;
    final viewport = widget.viewport;
    return Container(
      key: const Key('browser device toolbar'),
      height: browserToolbarHeight,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Expanded(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  if (withDimensions)
                    Text(
                      'Dimensions',
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textMuted,
                      ),
                    ),
                  MenuButton<DevicePreset?>(
                    key: const Key('device preset'),
                    width: 220,
                    entries: (choose) => [
                      MenuRow(
                        label: 'Responsive',
                        checked: viewport.preset == null,
                        onTap: () => choose(null),
                      ),
                      const MenuHeading('Standard'),
                      for (final preset in devicePresets)
                        MenuRow(
                          label: preset.label,
                          detail: preset.detail,
                          checked: preset == viewport.preset,
                          onTap: () => choose(preset),
                        ),
                    ],
                    onSelected: (preset) {
                      final ratio = viewport.aspectRatio;
                      widget.onChanged(
                        preset == null
                            ? (
                                width: viewport.width,
                                height: viewport.height,
                                preset: null,
                                aspectRatio: ratio,
                              )
                            : (
                                width: preset.width,
                                height: preset.height,
                                preset: preset,
                                aspectRatio: ratio == null
                                    ? null
                                    : preset.width / preset.height,
                              ),
                      );
                    },
                    trigger: (open) => SecondaryButton(
                      label: viewport.preset?.label ?? 'Responsive',
                      semanticsLabel: 'Browser device preset',
                      onPressed: open,
                    ),
                  ),
                  _sizeField('width', _width, _widthFocus),
                  Text(
                    '×',
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      color: ws.textMuted,
                    ),
                  ),
                  _sizeField('height', _height, _heightFocus),
                  LiquidIconButton(
                    key: const Key('aspect ratio lock'),
                    icon: viewport.aspectRatio == null
                        ? LucideIcons.unlink2
                        : LucideIcons.link2,
                    on: viewport.aspectRatio != null,
                    tooltip: viewport.aspectRatio == null
                        ? 'Lock aspect ratio'
                        : 'Unlock aspect ratio',
                    semanticsLabel: viewport.aspectRatio == null
                        ? 'Lock viewport aspect ratio'
                        : 'Unlock viewport aspect ratio',
                    disabledReason: 'Enter a size from 240 to 3840 pixels.',
                    onPressed: _typed() == null ? null : _toggleLock,
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.rotateCw,
                    tooltip: 'Rotate viewport',
                    onPressed: _rotate,
                  ),
                ],
              ),
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close device toolbar',
            onPressed: () => widget.onChanged(null),
          ),
        ],
      ),
    );
  }
}
