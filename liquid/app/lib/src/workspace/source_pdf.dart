import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'pdf_pages.dart';
import 'source_cards.dart';

const _unshown = 'Liquid could not show this PDF.';

class const SourcePdf({
  super.key,
  required final Uint8List bytes,
  required final String path,
  required final VoidCallback onOpen,
}) extends StatefulWidget {
  @override
  State<SourcePdf> createState() => _PdfSourceState();
}

class _PdfSourceState() extends State<SourcePdf> {
  PdfPages? _pdf;
  String? _failure;

  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  Future<void> _open() async {
    try {
      final pdf = await PdfPages.open(widget.bytes);
      if (!mounted) {
        await pdf.close();
        return;
      }
      setState(() => _pdf = pdf);
    } on Object catch (error) {
      _fail(error is PdfUnsupported ? noPdfOnLinux : _unshown);
    }
  }

  void _fail(String failure) {
    if (mounted) setState(() => _failure = failure);
  }

  @override
  void dispose() {
    unawaited(_pdf?.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_failure case final failure?) {
      return Align(
        alignment: .topStart,
        child: SourceCard(
          text: failure,
          path: widget.path,
          onOpen: widget.onOpen,
        ),
      );
    }
    final pdf = _pdf;
    if (pdf == null) return const SizedBox(height: 200);
    return ListView.builder(
      key: const Key('source pdf'),
      itemCount: pdf.sizes.length,
      itemBuilder: (context, at) => Padding(
        padding: const .only(bottom: WsMetrics.space3),
        child: _PdfPage(
          pdf: pdf,
          at: at,
          size: pdf.sizes[at],
          onFailed: () => _fail(_unshown),
        ),
      ),
    );
  }
}

class const _PdfPage({
  required final PdfPages pdf,
  required final int at,
  required final ui.Size size,
  required final VoidCallback onFailed,
}) extends StatefulWidget {
  @override
  State<_PdfPage> createState() => _PdfPageState();
}

class _PdfPageState() extends State<_PdfPage> {
  ui.Image? _image;

  @override
  void initState() {
    super.initState();
    unawaited(_render());
  }

  Future<void> _render() async {
    try {
      final image = await widget.pdf.render(widget.at, 1400);
      if (!mounted) {
        image.dispose();
        return;
      }
      setState(() => _image = image);
    } on Object {
      if (mounted) widget.onFailed();
    }
  }

  @override
  void dispose() {
    _image?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AspectRatio(
    aspectRatio: widget.size.width / widget.size.height,
    child: _image == null
        ? ColoredBox(color: context.ws.subtle)
        : RawImage(image: _image, fit: .contain),
  );
}
