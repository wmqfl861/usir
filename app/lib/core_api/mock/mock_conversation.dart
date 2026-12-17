// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/conversation.dart';
import 'mock_support.dart';

/// The mock of [Conversation], on fake data in memory. WP3 adds a fake
/// here for every function it gives the Rust object; WP5 adds the parts
/// of private chats.
class MockConversation with MockOpaque implements Conversation {
  MockConversation(this.id);

  /// The private chat or channel this conversation is.
  final String id;
}
