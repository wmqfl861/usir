// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';

/// The inside of a bubble: what it says, a small line about it at the end,
/// and perhaps something above both.
///
/// The bubble gets as wide as its widest part, and no wider. When the last
/// line of a text leaves room, [meta] goes beside it instead of below. [top]
/// is as wide as the bubble.
class BubbleLayout
    extends SlottedMultiChildRenderObjectWidget<BubblePart, RenderBox> {
  const BubbleLayout({
    super.key,
    this.top,
    required this.body,
    required this.meta,
  });

  /// What goes above, such as the message that this one answers.
  final Widget? top;

  /// What the message says. A [Text] shares its last line with [meta].
  final Widget body;

  /// The small line.
  final Widget meta;

  @override
  Iterable<BubblePart> get slots => BubblePart.values;

  @override
  Widget? childForSlot(BubblePart slot) => switch (slot) {
    BubblePart.top => top,
    BubblePart.body => body,
    BubblePart.meta => meta,
  };

  @override
  SlottedContainerRenderObjectMixin<BubblePart, RenderBox> createRenderObject(
    BuildContext context,
  ) => _RenderBubble();
}

/// The parts of a [BubbleLayout], in the order in which screen readers read
/// them.
enum BubblePart { top, body, meta }

class _RenderBubble extends RenderBox
    with SlottedContainerRenderObjectMixin<BubblePart, RenderBox> {
  /// Between the last words and what is beside them.
  static const _besideGap = Gaps.m;

  /// Between the text and what is below it.
  static const _belowGap = 2.0;

  /// Between the top and the text.
  static const _topGap = Gaps.xs;

  @override
  void performLayout() {
    final top = childForSlot(BubblePart.top);
    final body = childForSlot(BubblePart.body)!;
    final meta = childForSlot(BubblePart.meta)!;
    final widest = constraints.maxWidth;
    final loose = BoxConstraints(maxWidth: widest);

    body.layout(loose, parentUsesSize: true);
    meta.layout(loose, parentUsesSize: true);
    final besideWidth = _endOfLastLine(body) + _besideGap + meta.size.width;
    final beside = besideWidth <= widest;
    final width = constraints.constrainWidth(
      [
        body.size.width,
        meta.size.width,
        if (beside) besideWidth,
        if (top != null) top.getMaxIntrinsicWidth(double.infinity),
      ].reduce(math.max),
    );

    var y = 0.0;
    if (top != null) {
      top.layout(BoxConstraints.tightFor(width: width), parentUsesSize: true);
      _place(top, Offset.zero);
      y = top.size.height + _topGap;
    }
    _place(body, Offset(0, y));
    y += body.size.height;
    if (!beside) y += _belowGap + meta.size.height;
    _place(
      meta,
      Offset(width - meta.size.width, math.max(0, y - meta.size.height)),
    );
    size = constraints.constrain(Size(width, y));
  }

  static void _place(RenderBox child, Offset offset) =>
      (child.parentData! as BoxParentData).offset = offset;

  /// How far the last line of a text reaches; what is no text leaves no room
  /// beside it.
  static double _endOfLastLine(RenderBox body) {
    if (body is! RenderParagraph) return double.infinity;
    final height = body.size.height;
    final length = body.text.toPlainText().length;
    // Text can run from the right as well. Its part of the line begins at
    // the position that is nearest to one of the two sides.
    final start = [
      body.getPositionForOffset(Offset(0, height - 1)).offset,
      body.getPositionForOffset(Offset(body.size.width, height - 1)).offset,
    ].reduce(math.min);
    return body
        .getBoxesForSelection(
          TextSelection(baseOffset: start, extentOffset: length),
        )
        .map((box) => box.right)
        .fold(0, math.max);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    for (final child in children) {
      context.paintChild(
        child,
        offset + (child.parentData! as BoxParentData).offset,
      );
    }
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    for (final child in children.toList().reversed) {
      final hit = result.addWithPaintOffset(
        offset: (child.parentData! as BoxParentData).offset,
        position: position,
        hitTest: (result, position) =>
            child.hitTest(result, position: position),
      );
      if (hit) return true;
    }
    return false;
  }
}
