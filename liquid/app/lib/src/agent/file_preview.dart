import 'dart:async';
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
