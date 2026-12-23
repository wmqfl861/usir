// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import 'core_scope.dart';

/// A picture that the core library fetches, by its `mxc://` address, such as
/// the one of an account or a community. Flutter keeps it in its image cache
/// for as long as there is room. A moving picture shows its first frame.
///
/// ```dart
/// Avatar(
///   id: account.userId,
///   image: CorePicture.maybe(context, account.avatar, width: 48),
/// )
/// ```
@immutable
class CorePicture extends ImageProvider<CorePicture> {
  const CorePicture(this.core, this.uri, {required this.size});

  /// The picture at [uri] for something [width] wide and high on the page of
  /// [context]; null when there is no address.
  static CorePicture? maybe(
    BuildContext context,
    String? uri, {
    required double width,
  }) => uri == null
      ? null
      : CorePicture(
          CoreScope.of(context),
          uri,
          size: (width * MediaQuery.devicePixelRatioOf(context)).ceil(),
        );

  /// Fetches it.
  final UsirApp core;

  /// Its address.
  final String uri;

  /// How many pixels wide and high it has to be, at least.
  final int size;

  @override
  Future<CorePicture> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(
    CorePicture key,
    ImageDecoderCallback decode,
  ) => OneFrameImageStreamCompleter(key._load(decode));

  Future<ImageInfo> _load(ImageDecoderCallback decode) async {
    try {
      final bytes = await core.picture(uri: uri, size: size);
      final codec = await decode(
        await ui.ImmutableBuffer.fromUint8List(bytes),
        getTargetSize: _targetSize,
      );
      final frame = await codec.getNextFrame();
      codec.dispose();
      return ImageInfo(image: frame.image);
    } catch (_) {
      // Whoever shows it the next time asks again.
      scheduleMicrotask(() => PaintingBinding.instance.imageCache.evict(this));
      rethrow;
    }
  }

  /// No larger than it has to be: the picture is somebody else's, and a
  /// huge one would fill the memory.
  ui.TargetImageSize _targetSize(int width, int height) {
    final shorter = math.min(width, height);
    if (shorter <= size) {
      return ui.TargetImageSize(width: width, height: height);
    }
    return ui.TargetImageSize(
      width: (width * size / shorter).round(),
      height: (height * size / shorter).round(),
    );
  }

  @override
  bool operator ==(Object other) =>
      other is CorePicture &&
      identical(other.core, core) &&
      other.uri == uri &&
      other.size == size;

  @override
  int get hashCode => Object.hash(identityHashCode(core), uri, size);
}
