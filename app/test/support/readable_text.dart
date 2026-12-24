// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// The contrast of two colours after WCAG 2.2, from 1 to 21.
double contrast(Color a, Color b) {
  final (light, dark) = (
    max(a.computeLuminance(), b.computeLuminance()),
    min(a.computeLuminance(), b.computeLuminance()),
  );
  return (light + 0.05) / (dark + 0.05);
}

/// Finds the texts and icons on the screen that do not stand out enough from
/// what is behind them (WCAG 2.2, level AA): 4.5 : 1 for text, 3 : 1 for
/// large text and icons.
///
/// It compares the colour of the text with the most common other colour of
/// [screen], a picture with one pixel per logical pixel, where the text is.
/// Flutter's own `textContrastGuideline` takes both colours from the
/// picture, where the thin lines of small text never have their full colour,
/// and complains about texts that are fine.
///
/// Skips what is off, which is half transparent and need not stand out, what
/// lies below a dialog, and what is scrolled out of sight.
Future<List<String>> textsThatFade(WidgetTester tester, ui.Image screen) async {
  final pixels = (await screen.toByteData())!;
  final faded = <String>[];

  void check(Element element, String text, TextStyle? style, bool icon) {
    final color = style?.color;
    if (text.trim().isEmpty || color == null || color.a < 1) return;
    if (!(ModalRoute.of(element)?.isCurrent ?? true)) return;
    if (_isHidden(element)) return;
    final area = _areaInSight(element.renderObject! as RenderBox).intersect(
      Offset.zero & Size(screen.width.toDouble(), screen.height.toDouble()),
    );
    if (area.width < 1 || area.height < 1) return;
    final behind = _colorBehind(pixels, screen.width, area, color, icon: icon);
    final size = style!.fontSize ?? 14;
    final bold = (style.fontWeight ?? FontWeight.normal).value >= 600;
    final large = icon || size >= 24 || (bold && size >= 18.66);
    final found = contrast(color, behind);
    if (found < (large ? 3 : 4.5)) {
      faded.add(
        '"$text" (${_hex(color)} on ${_hex(behind)}): '
        '${found.toStringAsFixed(2)} : 1',
      );
    }
  }

  for (final element in find.byType(RichText).evaluate()) {
    final icon = element.findAncestorWidgetOfExactType<Icon>();
    (element.widget as RichText).text.visitChildren((span) {
      if (span is TextSpan && span.text != null) {
        check(
          element,
          icon == null ? span.text! : 'icon ${icon.icon}',
          span.style ?? (element.widget as RichText).text.style,
          icon != null,
        );
      }
      return true;
    });
  }
  for (final element in find.byType(EditableText).evaluate()) {
    final field = element.widget as EditableText;
    check(element, field.controller.text, field.style, false);
  }
  return faded;
}

/// Finds the texts, the icons and the fields that lie behind what the phone
/// puts over the page: the clock, down to [top], or the buttons at the
/// bottom, which are [bottom] high. A list goes on behind them; its first
/// and last lines must be in the clear once the user has scrolled there.
///
/// Skips what lies below a dialog and what is out of sight.
List<String> textsBehindBars(
  WidgetTester tester, {
  double top = 0,
  double bottom = 0,
}) {
  final screen = Offset.zero & tester.binding.renderViews.single.size;
  final free = Rect.fromLTRB(
    screen.left,
    screen.top + top,
    screen.right,
    screen.bottom - bottom,
  );
  return [
    for (final element in [
      ...find.byType(RichText).evaluate(),
      ...find.byType(EditableText).evaluate(),
    ])
      if (ModalRoute.of(element)?.isCurrent ?? true)
        if (!_isHidden(element))
          if (_areaInSight(element.renderObject! as RenderBox).intersect(screen)
              case final area
              when area.width >= 1 &&
                  area.height >= 1 &&
                  (area.top < free.top || area.bottom > free.bottom))
            '${_whatIs(element)} at $area',
  ];
}

String _whatIs(Element element) => switch (element.widget) {
  EditableText(:final controller) => 'the field "${controller.text}"',
  _ => switch (element.findAncestorWidgetOfExactType<Icon>()) {
    null => '"${(element.widget as RichText).text.toPlainText()}"',
    final icon => 'icon ${icon.icon}',
  },
};

/// Whether something above [element] makes it invisible.
bool _isHidden(Element element) {
  var hidden = false;
  element.visitAncestorElements((ancestor) {
    final render = ancestor.renderObject;
    hidden =
        (render is RenderOpacity && render.opacity == 0) ||
        (render is RenderAnimatedOpacity && render.opacity.value == 0) ||
        (render is RenderOffstage && render.offstage);
    return !hidden;
  });
  return hidden;
}

/// The part of the screen where [box] is, without what a list or something
/// else around it cuts off.
Rect _areaInSight(RenderBox box) {
  var area = box.localToGlobal(Offset.zero) & box.size;
  RenderObject child = box;
  for (var parent = child.parent; parent != null; parent = child.parent) {
    if (parent.describeApproximatePaintClip(child) case final clip?) {
      area = area.intersect(
        MatrixUtils.transformRect(parent.getTransformTo(null), clip),
      );
    }
    child = parent;
  }
  return area;
}

/// The most common colour in [area] besides [own], the one of the text or of
/// the [icon]. When [own] covers more than the letters or the icon can, they
/// lie on their own colour: the strokes of letters cover less than half of
/// their box, while a solid icon can cover most of it.
Color _colorBehind(
  ByteData pixels,
  int width,
  Rect area,
  Color own, {
  required bool icon,
}) {
  final counts = <int, int>{};
  var all = 0;
  for (var y = area.top.floor(); y < area.bottom.floor(); y++) {
    for (var x = area.left.floor(); x < area.right.floor(); x++) {
      final rgb = pixels.getUint32((y * width + x) * 4) >> 8;
      counts[rgb] = (counts[rgb] ?? 0) + 1;
      all++;
    }
  }
  final covered = counts.remove(own.toARGB32() & 0xffffff) ?? 0;
  if (counts.isEmpty || covered > (icon ? 0.9 : 0.5) * all) return own;
  final rgb = counts.entries.reduce((a, b) => b.value > a.value ? b : a).key;
  return Color(0xff000000 | rgb);
}

String _hex(Color color) =>
    '#${(color.toARGB32() & 0xffffff).toRadixString(16).padLeft(6, '0')}';
