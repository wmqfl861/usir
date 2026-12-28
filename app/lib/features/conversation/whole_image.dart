// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';

/// An image as somebody sent it, unpacked no larger than a phone can bear:
/// enough to see the details of a photo, and to read a screenshot of a whole
/// page.
@immutable
class WholeImage extends ImageProvider<WholeImage> {
  const WholeImage(this.file);

  /// The file as it is.
  final Uint8List file;

  /// These take 64 MB of memory. A photo of a good camera would take 190 MB.
  static const _mostPixels = 4096 * 4096;

  /// What many phones can draw at most.
  static const _longestSide = 8192;

  /// The size in which an image of [width] by [height] pixels is unpacked.
  static ui.TargetImageSize sizeOf(int width, int height) {
    final scale = math.min(
      _longestSide / math.max(width, height),
      math.sqrt(_mostPixels / (width * height)),
    );
    if (scale >= 1) return const ui.TargetImageSize();
    int fits(int side) => math.max(1, (side * scale).floor());
    return ui.TargetImageSize(width: fits(width), height: fits(height));
  }

  @override
  Future<WholeImage> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(WholeImage key, ImageDecoderCallback decode) =>
      MultiFrameImageStreamCompleter(codec: _unpack(decode), scale: 1);

  Future<ui.Codec> _unpack(ImageDecoderCallback decode) async => decode(
    await ui.ImmutableBuffer.fromUint8List(file),
    getTargetSize: sizeOf,
  );

  @override
  bool operator ==(Object other) =>
      other is WholeImage && identical(other.file, file);

  @override
  int get hashCode => identityHashCode(file);
}
