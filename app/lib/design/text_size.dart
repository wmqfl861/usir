// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// Gives the pages below it text sizes that suit a phone, see [readable].
class TextSizes extends StatelessWidget {
  const TextSizes({super.key, required this.child});

  /// The pages.
  final Widget child;

  /// The text sizes to use on a phone that asks for [asked].
  ///
  /// iOS and older versions of Android give only one factor for all texts.
  /// With it a heading, which is large already, fills the screen and its
  /// words break in two. So headings grow less, by as many pixels as the
  /// other text: about what the apps that come with these phones do. Newer
  /// versions of Android do it by themselves.
  static TextScaler readable(TextScaler asked) {
    final factor = asked.scale(1);
    final isTheSameForAll = (asked.scale(100) / 100 - factor).abs() < 0.01;
    return factor > 1 && isTheSameForAll ? _HeadingsGrowLess(factor) : asked;
  }

  /// Whether the text is so large that only a few words fit on a line. What
  /// stands next to a text goes above it then.
  static bool areLarge(BuildContext context) =>
      MediaQuery.sizeOf(context).width <
      14 * MediaQuery.textScalerOf(context).scale(16);

  @override
  Widget build(BuildContext context) {
    final phone = MediaQuery.of(context);
    return MediaQuery(
      data: phone.copyWith(textScaler: readable(phone.textScaler)),
      child: child,
    );
  }
}

class _HeadingsGrowLess extends TextScaler {
  const _HeadingsGrowLess(this.factor);

  /// How much larger all other text gets.
  final double factor;

  /// The size of the largest text that is not a heading.
  static const double _text = 17;

  @override
  double scale(double fontSize) =>
      fontSize <= _text ? fontSize * factor : _text * factor + fontSize - _text;

  @override
  double get textScaleFactor => factor;

  @override
  bool operator ==(Object other) =>
      other is _HeadingsGrowLess && other.factor == factor;

  @override
  int get hashCode => Object.hash(_HeadingsGrowLess, factor);

  @override
  String toString() => 'headings grow less than ${factor}x';
}
