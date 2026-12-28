// SPDX-License-Identifier: AGPL-3.0-only

// The banner of the app in Google Play, its "feature graphic": people of a
// community and a user, as the app shows them, and a lock. It says no word, so
// that it goes with every language, and nothing that matters is near an edge,
// which Google cuts off in some places. `flutter test --update-goldens` draws
// it; without that this test fails when the file is not what it should be.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../../integration_test/stores/content.dart';
import '../../integration_test/stores/view.dart';
import '../support/png.dart';

const _colours = UsirColors.light;

void main() => testWidgets('is the banner in docs/stores', (tester) async {
  await tester.runAsync(
    () => expectPicture(
      '../docs/stores/google/banner.png',
      _banner,
      width: 1024,
      height: 500,
      isOpaque: true,
    ),
  );
});

void _banner(Canvas canvas) {
  const all = Rect.fromLTWH(0, 0, 1024, 500);
  canvas.drawRect(
    all,
    Paint()
      ..shader = const LinearGradient(
        begin: Alignment.topLeft,
        end: Alignment.bottomRight,
        colors: AppIcon.background,
      ).createShader(all),
  );
  final light = Paint()..color = const Color(0x14ffffff);
  canvas
    ..drawCircle(const Offset(130, 470), 230, light)
    ..drawCircle(const Offset(900, 40), 280, light);

  _person(canvas, const Offset(196, 100), 6);
  _bubble(canvas, const Rect.fromLTRB(238, 60, 560, 140), _colours.peerBubble);
  _text(canvas, const Offset(262, 84), const [250, 170]);

  _person(canvas, const Offset(196, 204), 4);
  const photo = Rect.fromLTRB(246, 172, 516, 352);
  _bubble(canvas, photo.inflate(8), _colours.peerBubble);
  canvas
    ..save()
    ..clipRRect(RRect.fromRectAndRadius(photo, const Radius.circular(14)))
    ..translate(photo.left, photo.top)
    ..scale(photo.width / photoSize.width);
  drawView(canvas);
  canvas.restore();

  _person(canvas, const Offset(196, 420), 3);
  _bubble(canvas, const Rect.fromLTRB(238, 392, 448, 448), _colours.peerBubble);
  _text(canvas, const Offset(262, 416), const [150]);

  _bubble(canvas, const Rect.fromLTRB(566, 214, 858, 294), _colours.ownBubble);
  _text(canvas, const Offset(590, 238), const [220, 120]);

  _bubble(canvas, const Rect.fromLTRB(536, 326, 858, 406), _colours.ownBubble);
  _voice(canvas, const Offset(566, 366));

  _lock(canvas, const Offset(786, 124));
}

void _bubble(Canvas canvas, Rect place, Color colour) => canvas.drawRRect(
  RRect.fromRectAndRadius(place, const Radius.circular(20)),
  Paint()..color = colour,
);

/// Somebody who writes, in the colour that the app gives to some of the people.
void _person(Canvas canvas, Offset middle, int colour) {
  final all = Path()..addOval(Rect.fromCircle(center: middle, radius: 28));
  canvas
    ..drawPath(all, Paint()..color = Avatar.inks[colour])
    ..save()
    ..clipPath(all)
    ..drawCircle(
      middle.translate(0, -7),
      9.5,
      Paint()..color = _colours.onAccent,
    )
    ..drawOval(
      Rect.fromCenter(center: middle.translate(0, 23), width: 38, height: 36),
      Paint()..color = _colours.onAccent,
    )
    ..restore();
}

/// Lines of text of these widths.
void _text(Canvas canvas, Offset start, List<double> widths) {
  for (final (i, width) in widths.indexed) {
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        start.translate(0, 24.0 * i) & Size(width, 10),
        const Radius.circular(5),
      ),
      Paint()..color = _colours.muted.withValues(alpha: 0.45),
    );
  }
}

/// A voice message.
void _voice(Canvas canvas, Offset start) {
  final ink = Paint()
    ..color = _colours.accent
    ..strokeWidth = 5
    ..strokeCap = StrokeCap.round;
  canvas.drawPath(
    Path()..addPolygon([
      start.translate(0, -15),
      start.translate(26, 0),
      start.translate(0, 15),
    ], true),
    ink,
  );
  const heights = [
    ...[6, 12, 20, 14, 24, 17, 9, 15, 22, 13, 7, 11],
    ...[19, 24, 16, 10, 14, 21, 12, 8, 16, 11, 6, 9],
  ];
  for (final (i, height) in heights.indexed) {
    final x = 48.0 + 9.4 * i;
    canvas.drawLine(
      start.translate(x, -height.toDouble()),
      start.translate(x, height.toDouble()),
      ink,
    );
  }
}

/// What the app writes above a conversation that is encrypted end to end.
void _lock(Canvas canvas, Offset middle) {
  final ink = Paint()..color = _colours.accent;
  final line = Paint()
    ..color = _colours.accent
    ..style = PaintingStyle.stroke
    ..strokeWidth = 8;
  canvas
    ..drawCircle(middle, 56, Paint()..color = _colours.surface)
    ..drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(center: middle.translate(0, 13), width: 50, height: 38),
        const Radius.circular(8),
      ),
      ink,
    )
    ..drawPath(
      Path()
        ..moveTo(middle.dx - 15, middle.dy - 4)
        ..lineTo(middle.dx - 15, middle.dy - 14)
        ..arcToPoint(
          middle.translate(15, -14),
          radius: const Radius.circular(15),
        )
        ..lineTo(middle.dx + 15, middle.dy - 4),
      line,
    )
    ..drawCircle(middle.translate(0, 13), 6, Paint()..color = _colours.surface);
}
