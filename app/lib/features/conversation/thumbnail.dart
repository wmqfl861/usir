// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import 'attachments.dart';

/// The small version of an image, which the core library has or fetches.
/// Flutter keeps the latest ones in its image cache.
@immutable
class Thumbnail extends ImageProvider<Thumbnail> {
  const Thumbnail({
    required this.conversation,
    required this.conversationId,
    required this.messageId,
    this.isProven = true,
  });

  /// That of [message].
  Thumbnail.of(
    MessageView message, {
    required Conversation conversation,
    required String conversationId,
  }) : this(
         conversation: conversation,
         conversationId: conversationId,
         messageId: message.messageId,
         isProven: isVouchedFor(message),
       );

  /// The conversation, which has to be there while the image loads.
  final Conversation conversation;

  /// Names the conversation in the cache.
  final String conversationId;

  /// The message.
  final String messageId;

  /// Whether somebody vouches for that. It tells the message in the cache from
  /// the one whose place it has taken ([isVouchedFor]).
  final bool isProven;

  @override
  Future<Thumbnail> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(Thumbnail key, ImageDecoderCallback decode) =>
      MultiFrameImageStreamCompleter(codec: _load(key, decode), scale: 1);

  static Future<ui.Codec> _load(
    Thumbnail key,
    ImageDecoderCallback decode,
  ) async {
    try {
      final bytes = await key.conversation.thumbnail(messageId: key.messageId);
      return await decode(await ui.ImmutableBuffer.fromUint8List(bytes));
    } catch (_) {
      // The cache would keep the failure for the next time. It may not know
      // of this image yet.
      scheduleMicrotask(() => PaintingBinding.instance.imageCache.evict(key));
      rethrow;
    }
  }

  @override
  bool operator ==(Object other) =>
      other is Thumbnail &&
      other.conversationId == conversationId &&
      other.messageId == messageId &&
      other.isProven == isProven;

  @override
  int get hashCode => Object.hash(conversationId, messageId, isProven);
}
