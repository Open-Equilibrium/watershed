import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../choice_rows.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/pdf_pages.dart';
import 'preview_failure.dart';

Widget unavailableFilePreview(BuildContext context, [Object? error]) => Center(
  child: Text(
    error is PdfUnreadable ? error.message : 'Unable to load file preview.',
    style: TextStyle(color: context.ws.textMuted),
  ),
);

String startOfText(Uint8List bytes, int most) {
  if (bytes.length <= most) return utf8.decode(bytes);
  var end = most;
  while (end > most - 4 && bytes[end] & 0xC0 == 0x80) {
    end--;
  }
  return utf8.decode(Uint8List.sublistView(bytes, 0, end));
}

class const FailedPreview(final Object reason, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const .all(WsMetrics.space4),
      child: Text(
        reason is String ? '$reason' : 'Unable to load file preview.',
        textAlign: .center,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

class const UnpreviewedFile(final Object reason, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final said = reason is String ? reason : previewFailed;
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 384),
        child: Column(
          mainAxisSize: .min,
          spacing: WsMetrics.space1,
          children: [
            Text(
              'No preview for this file',
              style: TextStyle(fontWeight: WsMetrics.fwMedium, color: ws.text),
            ),
            Text(
              '$said Save it or open it in another app.',
              textAlign: .center,
              style: smallStyle(ws.textMuted),
            ),
          ],
        ),
      ),
    );
  }
}

class const PreviewBar({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    padding: _barPadding,
    decoration: ruledBox(context.ws),
    child: child,
  );
}

class const PreviewChoice({
  super.key,
  required final String kind,
  required final List<String> names,
  required final int at,
  required final ValueChanged<int> onShow,
  final String? shown,
  final IconData? icon,
  final double width = 280,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final name = shown ?? names[at];
    return MenuButton<int>(
      width: width,
      fromChecked: true,
      entries: (choose) => choiceRows(names.indexed, at, choose),
      onSelected: onShow,
      trigger: (open) => SecondaryButton(
        label: name,
        icon: icon,
        semanticsLabel: '$kind: $name',
        onPressed: open,
      ),
    );
  }
}

class const PreviewSteps(
  final String kind, {
  super.key,
  required final int at,
  required final int count,
  required final ValueChanged<int> onShow,
  final int? previous,
  final int? next,
  final TextDirection? textDirection,
  final Widget? child,
}) extends StatelessWidget {
  Widget _step(IconData icon, String way, String end, int to) =>
      LiquidIconButton(
        icon: icon,
        tooltip: '$way $kind',
        disabledReason: 'This is the $end $kind',
        onPressed: to < 0 || to >= count ? null : () => onShow(to),
      );

  @override
  Widget build(BuildContext context) {
    final rightToLeft = textDirection == .rtl;
    const left = LucideIcons.chevronLeft;
    const right = LucideIcons.chevronRight;
    return PreviewBar(
      child: Row(
        textDirection: textDirection,
        spacing: WsMetrics.space2,
        children: [
          _step(
            rightToLeft ? right : left,
            'Previous',
            'first',
            previous ?? at - 1,
          ),
          Expanded(
            child:
                child ??
                Text(
                  '${capitalized(kind)} ${at + 1} of $count',
                  textAlign: .center,
                  style: smallStyle(context.ws.text),
                ),
          ),
          _step(rightToLeft ? left : right, 'Next', 'last', next ?? at + 1),
        ],
      ),
    );
  }
}

class const PreviewNotice(final String text, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    padding: _barPadding,
    color: context.ws.subtle,
    child: Text(text, style: smallStyle(context.ws.textMuted)),
  );
}

const _barPadding = EdgeInsets.symmetric(
  horizontal: WsMetrics.space3,
  vertical: WsMetrics.space2,
);

class const PdfPreview({
  super.key,
  required final Uint8List bytes,
  final Widget Function(String)? sourceCard,
}) extends StatefulWidget {
  @override
  State<PdfPreview> createState() => _PdfPreviewState();
}

class _PdfPreviewState() extends State<PdfPreview> {
  final _opening = PdfOpening();
  PdfPages? _pdf;
  String? _failure;

  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  Future<void> _open() async {
    try {
      final pdf = await _opening.open(() => widget.bytes);
      if (!mounted) {
        await pdf.close();
        return;
      }
      pdf.onFailure = _failed;
      setState(() => _pdf = pdf);
    } on Object catch (error) {
      _failed(error is PdfUnreadable ? error : const PdfUnreadable());
    }
  }

  void _failed(PdfUnreadable error) {
    if (!mounted) return;
    unawaited(_pdf?.close());
    setState(() {
      _pdf = null;
      _failure = error.message;
    });
  }

  @override
  void dispose() {
    _opening.cancel();
    unawaited(_pdf?.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final source = widget.sourceCard;
    if (_failure case final message?) {
      return Align(
        alignment: source == null ? .center : .topStart,
        child: Column(
          mainAxisSize: .min,
          children: [
            source?.call(message) ?? Text(message),
            SecondaryButton(
              label: 'Retry',
              onPressed: () {
                setState(() => _failure = null);
                unawaited(_open());
              },
            ),
          ],
        ),
      );
    }
    final pdf = _pdf;
    if (pdf == null) return const Center(child: LoadingRow());
    return ListView.builder(
      key: source == null ? null : const Key('source pdf'),
      padding: source == null ? const .all(WsMetrics.space3) : null,
      itemCount: pdf.sizes.length,
      itemBuilder: (context, index) => Padding(
        padding: const .only(bottom: WsMetrics.space3),
        child: AspectRatio(
          aspectRatio: pdf.sizes[index].aspectRatio,
          child: _PdfPageImage(
            pages: pdf,
            index: index,
            width: source == null ? 900 : 1400,
          ),
        ),
      ),
    );
  }
}

class const _PdfPageImage({
  required final PdfPages pages,
  required final int index,
  required final int width,
}) extends StatefulWidget {
  @override
  State<_PdfPageImage> createState() => _PdfPageImageState();
}

class _PdfPageImageState() extends State<_PdfPageImage> {
  late Future<ui.Image> _image = _render();

  Future<ui.Image> _render() => widget.pages.render(widget.index, widget.width);

  @override
  void dispose() {
    _image.then((image) => image.dispose()).ignore();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<ui.Image>(
    future: _image,
    builder: (context, snapshot) {
      if (snapshot.hasError) {
        return Center(
          child: SecondaryButton(
            label: 'Could not draw this page. Retry',
            onPressed: () => setState(() => _image = _render()),
          ),
        );
      }
      final image = snapshot.data;
      if (image == null) return ColoredBox(color: context.ws.subtle);
      return RawImage(
        key: const Key('file pdf page'),
        image: image,
        fit: .contain,
      );
    },
  );
}
