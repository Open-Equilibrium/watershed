import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/pdf_pages.dart';

Widget unavailableFilePreview(BuildContext context) => Center(
  child: Text(
    'Unable to load file preview.',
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

class FailedPreview extends StatelessWidget {
  const FailedPreview(this.reason, {super.key});

  final Object reason;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(
        reason is String ? '$reason' : 'Unable to load file preview.',
        textAlign: TextAlign.center,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

class UnpreviewedFile extends StatelessWidget {
  const UnpreviewedFile(this.reason, {super.key});

  final Object reason;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final said = reason is String ? reason : 'Could not preview this file.';
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 384),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Text(
              'No preview for this file',
              style: TextStyle(fontWeight: WsMetrics.fwMedium, color: ws.text),
            ),
            Text(
              '$said Save it or open it in another app.',
              textAlign: TextAlign.center,
              style: smallStyle(ws.textMuted),
            ),
          ],
        ),
      ),
    );
  }
}

class PreviewBar extends StatelessWidget {
  const PreviewBar({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Container(
    padding: _barPadding,
    decoration: ruledBox(context.ws),
    child: child,
  );
}

class PreviewNotice extends StatelessWidget {
  const PreviewNotice(this.text, {super.key});

  final String text;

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

class PdfPreview extends StatefulWidget {
  const PdfPreview({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  State<PdfPreview> createState() => _PdfPreviewState();
}

class _PdfPreviewState extends State<PdfPreview> {
  late final Future<PdfPages> _pages = PdfPages.open(widget.bytes);

  @override
  void dispose() {
    _pages.then((pages) => pages.close()).ignore();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<PdfPages>(
    future: _pages,
    builder: (context, snapshot) {
      if (snapshot.hasError) return unavailableFilePreview(context);
      final pages = snapshot.data;
      if (pages == null) return const Center(child: LoadingRow());
      return ListView.builder(
        padding: const EdgeInsets.all(WsMetrics.space3),
        itemCount: pages.sizes.length,
        itemBuilder: (context, index) =>
            _PdfPageImage(pages: pages, index: index),
      );
    },
  );
}

class _PdfPageImage extends StatefulWidget {
  const _PdfPageImage({required this.pages, required this.index});

  final PdfPages pages;
  final int index;

  @override
  State<_PdfPageImage> createState() => _PdfPageImageState();
}

class _PdfPageImageState extends State<_PdfPageImage> {
  static const _renderWidth = 900;

  late final Future<ui.Image> _image = widget.pages.render(
    widget.index,
    _renderWidth,
  );

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: FutureBuilder<ui.Image>(
      future: _image,
      builder: (context, snapshot) {
        if (snapshot.hasError) return unavailableFilePreview(context);
        final image = snapshot.data;
        if (image == null) {
          return const SizedBox(
            height: 120,
            child: Center(child: LoadingRow()),
          );
        }
        return SizedBox(
          width: double.infinity,
          child: RawImage(
            key: const Key('file pdf page'),
            image: image,
            fit: BoxFit.contain,
          ),
        );
      },
    ),
  );
}
