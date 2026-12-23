// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';
import 'package:qr/qr.dart';

import 'tokens.dart';

/// [data] as a QR code that another phone scans off this one. Black on
/// white in the dark theme, too, as not every scanner reads it the other way
/// round, and with the empty margin that scanners look for. It is as wide as
/// it can be, at most [maxWidth].
class QrCodeImage extends StatefulWidget {
  const QrCodeImage({
    super.key,
    required this.data,
    required this.semanticLabel,
  });

  /// What a scanner reads.
  final String data;

  /// What screen readers say.
  final String semanticLabel;

  /// The largest width and height, the margin included.
  static const double maxWidth = 280;

  @override
  State<QrCodeImage> createState() => _QrCodeImageState();
}

class _QrCodeImageState extends State<QrCodeImage> {
  late QrImage _modules = _encode();

  QrImage _encode() =>
      QrImage(QrCode(payload: QrPayload.fromString(widget.data)));

  @override
  void didUpdateWidget(QrCodeImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.data != widget.data) _modules = _encode();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    image: true,
    label: widget.semanticLabel,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: QrCodeImage.maxWidth),
      child: AspectRatio(
        aspectRatio: 1,
        child: CustomPaint(
          painter: _QrCodePainter(
            _modules,
            pixelRatio: MediaQuery.devicePixelRatioOf(context),
          ),
        ),
      ),
    ),
  );
}

class _QrCodePainter extends CustomPainter {
  const _QrCodePainter(this.modules, {required this.pixelRatio});

  final QrImage modules;
  final double pixelRatio;

  /// How many modules the margin is wide (ISO/IEC 18004).
  static const _margin = 4;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Offset.zero & size,
        const Radius.circular(Corners.small),
      ),
      Paint()..color = Colors.white,
    );
    final count = modules.moduleCount;
    // Every module is the same whole number of pixels wide, so that the
    // edges are sharp.
    final pixels = (size.width * pixelRatio / (count + 2 * _margin))
        .floorToDouble();
    final side = pixels / pixelRatio;
    final start = (size.width - side * count) / 2;
    final ink = Paint()
      ..color = Colors.black
      ..isAntiAlias = false;
    for (var row = 0; row < count; row++) {
      // One rectangle for all that stand side by side, without seams.
      var from = 0;
      while (from < count) {
        if (!modules.isDark(row, from)) {
          from++;
          continue;
        }
        var to = from + 1;
        while (to < count && modules.isDark(row, to)) {
          to++;
        }
        canvas.drawRect(
          Rect.fromLTRB(
            start + side * from,
            start + side * row,
            start + side * to,
            start + side * (row + 1),
          ),
          ink,
        );
        from = to;
      }
    }
  }

  @override
  bool shouldRepaint(_QrCodePainter oldDelegate) =>
      !identical(modules, oldDelegate.modules) ||
      pixelRatio != oldDelegate.pixelRatio;
}
