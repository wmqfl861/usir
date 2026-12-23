// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// The icon of the app: a "u" that is also the bubble of a message one has
/// written oneself, with its corner at the bottom right.
///
/// `test/design/app_icon_test.dart` draws the icons of the Android and the
/// iOS project from this, and checks what those projects say once more.
abstract final class AppIcon {
  /// The square that everything here is drawn on, the one of Android's
  /// adaptive icons.
  static const area = Rect.fromLTRB(0, 0, 108, 108);

  /// What a square icon shows of [area]. Android cuts out less than that, in
  /// the shape that the phone has for its icons.
  static const square = Rect.fromLTRB(14, 14, 94, 94);

  /// The colours of the background, from the top of [area] to its bottom.
  static const background = [Color(0xff3d70f2), Color(0xff1f4fc6)];

  /// The colour of the mark on [background].
  static const ink = Color(0xffffffff);

  /// The "u".
  static Path mark() => Path()
    ..moveTo(31.5, 38)
    ..arcToPoint(const Offset(44.5, 38), radius: const Radius.circular(6.5))
    ..lineTo(44.5, 54)
    ..arcToPoint(
      const Offset(63.5, 54),
      radius: const Radius.circular(9.5),
      clockwise: false,
    )
    ..lineTo(63.5, 38)
    ..arcToPoint(const Offset(76.5, 38), radius: const Radius.circular(6.5))
    ..lineTo(76.5, 73.9)
    ..arcToPoint(const Offset(73.9, 76.5), radius: const Radius.circular(2.6))
    ..lineTo(54, 76.5)
    ..arcToPoint(const Offset(31.5, 54), radius: const Radius.circular(22.5))
    ..close();

  /// The paint of the background.
  static Paint backgroundPaint() => Paint()
    ..shader = const LinearGradient(
      begin: Alignment.topCenter,
      end: Alignment.bottomCenter,
      colors: background,
    ).createShader(area);

  /// The outline of a square icon: [square] with round corners.
  static RRect outline() =>
      RRect.fromRectAndRadius(square, const Radius.circular(18));
}

/// The icon of the app, beside its name. Screen readers pass over it.
class AppMark extends StatelessWidget {
  const AppMark({super.key, required this.size});

  /// How wide and high it is.
  final double size;

  @override
  Widget build(BuildContext context) =>
      CustomPaint(size: Size.square(size), painter: const _AppMarkPainter());
}

class _AppMarkPainter extends CustomPainter {
  const _AppMarkPainter();

  @override
  void paint(Canvas canvas, Size size) {
    canvas
      ..scale(size.width / AppIcon.square.width)
      ..translate(-AppIcon.square.left, -AppIcon.square.top)
      ..drawRRect(AppIcon.outline(), AppIcon.backgroundPaint())
      ..drawPath(AppIcon.mark(), Paint()..color = AppIcon.ink);
  }

  @override
  bool shouldRepaint(_AppMarkPainter old) => false;
}
