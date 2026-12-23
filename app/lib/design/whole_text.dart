// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// A text whose words stay in one piece, such as a heading: when the phone
/// asks for large text and a word does not fit on a line, the text gets only
/// as large as fits. With [onOneLine] that goes for the whole text. Chinese
/// may start a new line after any character.
///
/// It never gets smaller than on a phone that does not ask for large text.
/// A text that does not fit then either breaks, or loses its end.
class WholeText extends StatelessWidget {
  const WholeText(
    this.text, {
    super.key,
    this.style,
    this.textAlign,
    this.onOneLine = false,
  });

  /// The text.
  final String text;

  /// Its style.
  final TextStyle? style;

  /// On which side its lines are.
  final TextAlign? textAlign;

  /// Whether it may not take more than one line.
  final bool onOneLine;

  @override
  Widget build(BuildContext context) {
    final whole = Text(
      text,
      style: style,
      textAlign: textAlign,
      maxLines: onOneLine ? 1 : null,
      overflow: onOneLine ? TextOverflow.ellipsis : null,
    );
    final scaler = MediaQuery.textScalerOf(context);
    return scaler.scale(1) <= 1
        ? whole
        : _Fitting(asked: scaler, onOneLine: onOneLine, child: whole);
  }
}

/// Makes the text in [child] as large as [asked], or as large as fits.
class _Fitting extends SingleChildRenderObjectWidget {
  const _Fitting({
    required this.asked,
    required this.onOneLine,
    required Text super.child,
  });

  final TextScaler asked;
  final bool onOneLine;

  @override
  _RenderFitting createRenderObject(BuildContext context) =>
      _RenderFitting(asked: asked, onOneLine: onOneLine);

  @override
  void updateRenderObject(BuildContext context, _RenderFitting renderObject) =>
      renderObject
        ..asked = asked
        ..onOneLine = onOneLine;
}

/// Finds the size of the text when it learns its width. A `LayoutBuilder`
/// could do so too, but not on pages that ask for the height of their
/// content in advance.
class _RenderFitting extends RenderProxyBox {
  _RenderFitting({required this._asked, required this._onOneLine});

  TextScaler get asked => _asked;
  TextScaler _asked;
  set asked(TextScaler value) {
    if (value == _asked) return;
    _asked = value;
    markNeedsLayout();
  }

  bool get onOneLine => _onOneLine;
  bool _onOneLine;
  set onOneLine(bool value) {
    if (value == _onOneLine) return;
    _onOneLine = value;
    markNeedsLayout();
  }

  RenderParagraph get _paragraph {
    RenderObject text = this;
    while (text is! RenderParagraph) {
      text = (text as RenderObjectWithChildMixin).child!;
    }
    return text;
  }

  /// Gives [use] the text with the sizes that [scaler] says, or [text] in
  /// its style.
  T _measure<T>(
    TextScaler scaler,
    T Function(TextPainter painter) use, {
    String? text,
  }) {
    final paragraph = _paragraph;
    final painter = TextPainter(
      text: text == null
          ? paragraph.text
          : TextSpan(text: text, style: paragraph.text.style),
      textAlign: paragraph.textAlign,
      textDirection: paragraph.textDirection,
      textScaler: scaler,
      maxLines: text == null ? paragraph.maxLines : null,
      ellipsis: onOneLine ? '\u2026' : null,
      locale: paragraph.locale,
      strutStyle: paragraph.strutStyle,
      textWidthBasis: paragraph.textWidthBasis,
      textHeightBehavior: paragraph.textHeightBehavior,
    );
    final result = use(painter);
    painter.dispose();
    return result;
  }

  /// Where a line may end: at a space, after a hyphen, and on both sides of
  /// a Chinese, Japanese or Korean character.
  static final _lineEnd = RegExp(
    '\\s+|(?<=[-$_characters])|(?=[$_characters])',
    unicode: true,
  );
  static const _characters = r'\p{sc=Han}\p{sc=Hira}\p{sc=Kana}\p{sc=Hang}';

  /// How wide the text must be at least with the sizes that [scaler] says.
  ///
  /// `TextPainter.minIntrinsicWidth` does not tell: for Chinese it can be
  /// the width of the whole text.
  double _needed(TextScaler scaler) => _measure(
    scaler,
    (painter) {
      painter.layout();
      return painter.maxIntrinsicWidth;
    },
    // The widest word is the longest line.
    text: onOneLine
        ? null
        : _paragraph.text.toPlainText().split(_lineEnd).join('\n'),
  );

  /// The text sizes to use where the text gets [width].
  TextScaler _scalerFor(double width) {
    final needed = _needed(asked);
    if (needed <= width) return asked;
    final size = _paragraph.text.style?.fontSize ?? kDefaultFontSize;
    // A little less than fits, for what gets lost in rounding.
    final fits = asked.scale(size) / size * width / needed * 0.99;
    return TextScaler.linear(math.max(1, fits));
  }

  Size _sizeFor(BoxConstraints constraints) =>
      _measure(_scalerFor(constraints.maxWidth), (painter) {
        painter.layout(
          minWidth: constraints.minWidth,
          maxWidth: constraints.maxWidth,
        );
        return constraints.constrain(painter.size);
      });

  @override
  void performLayout() {
    final scaler = _scalerFor(constraints.maxWidth);
    invokeLayoutCallback<BoxConstraints>(
      (constraints) => _paragraph.textScaler = scaler,
    );
    super.performLayout();
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) => _sizeFor(constraints);

  @override
  double? computeDryBaseline(
    BoxConstraints constraints,
    TextBaseline baseline,
  ) => _measure(_scalerFor(constraints.maxWidth), (painter) {
    painter.layout(
      minWidth: constraints.minWidth,
      maxWidth: constraints.maxWidth,
    );
    return painter.computeDistanceToActualBaseline(baseline);
  });

  @override
  double computeMinIntrinsicWidth(double height) =>
      _needed(TextScaler.noScaling);

  @override
  double computeMaxIntrinsicWidth(double height) => _measure(asked, (painter) {
    painter.layout();
    return painter.maxIntrinsicWidth;
  });

  @override
  double computeMinIntrinsicHeight(double width) =>
      _sizeFor(BoxConstraints(maxWidth: width)).height;

  @override
  double computeMaxIntrinsicHeight(double width) =>
      computeMinIntrinsicHeight(width);
}
