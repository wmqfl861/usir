// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/chats.dart';
import '../generated/api/conversation.dart';
import 'mock_conversation.dart';
import 'mock_support.dart';

/// The mock of [ChatsApi], on fake data in memory. WP5 adds a fake here
/// for every function it gives the Rust object.
class MockChatsApi with MockOpaque implements ChatsApi {
  /// The conversations opened so far, by chat.
  final Map<String, MockConversation> conversations = {};

  @override
  Future<Conversation> openConversation({required String chatId}) async =>
      conversations.putIfAbsent(chatId, () => MockConversation(chatId));
}
