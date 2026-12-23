// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the group files share.

import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

import '../conversation/conversations.dart' as talk;
import 'communities.dart';

export '../../support/fake_system.dart';
export '../conversation/conversations.dart' show ada, ben, cleo, closed;
export 'communities.dart';

/// Some file on the phone or elsewhere: the tests only ask where it is.
const anyFile = MockBackup(userId: me, password: '');

/// What another member of the community may do with a file.
const _othersMay = [
  MessageAction.quote,
  MessageAction.forward,
  MessageAction.report,
];

AttachmentInfo _attachment(String? name, int? size, AttachmentState state) =>
    AttachmentInfo(
      name: name,
      size: size == null ? null : BigInt.from(size),
      state: state,
    );

/// A group file that [sender] uploaded [ago] before the pictures. The
/// [moderator] may delete it.
MessageView fileOf(
  String id,
  String? name, {
  int? size = 1_200_000,
  Duration ago = const Duration(hours: 2),
  MessageSender? sender = talk.ben,
  AttachmentState state = const AttachmentState.remote(),
  MessageContent? content,
  UnprovenReason? unproven,
  bool moderator = false,
}) => talk.incoming(
  id,
  '',
  ago: ago,
  sender: sender,
  content: content ?? MessageContent.file(file: _attachment(name, size, state)),
  unproven: unproven,
  actions: [..._othersMay, if (moderator) MessageAction.delete],
);

/// A group file that the user uploaded [ago] before the pictures.
MessageView ownFile(
  String id,
  String? name, {
  int size = 1_200_000,
  Duration ago = const Duration(hours: 2),
  AttachmentState state = const AttachmentState.local(),
  SendState sending = const SendState.sent(),
}) => talk.outgoing(
  id,
  '',
  ago: ago,
  content: MessageContent.file(file: _attachment(name, size, state)),
  sending: sending,
);

/// An image among the group files.
MessageContent imageOf(
  String name, {
  AttachmentState state = const AttachmentState.local(),
}) => MessageContent.image(
  file: _attachment(name, 250_000, state),
  width: 480,
  height: 360,
);

/// The channel for files, which writes what the app keeps elsewhere to
/// [core], once that is there.
class FilesChannel extends MockConversation {
  FilesChannel({super.items, super.state, super.route})
    : super('room-files', clock: () => before(Duration.zero));

  /// The core library with the files of the phone.
  MockUsirApp? core;

  /// What writing a file fails with, if anything.
  Object? exportError;

  /// Whether the core library can read what the app sends as a picture.
  bool readsPictures = true;

  /// What the app sent, the latest last.
  final List<NewContent> sent = [];

  @override
  Future<String> send({required NewMessage message}) async {
    if (message.content is NewContent_Image && !readsPictures) {
      throw MockErrors.invalidInput;
    }
    final id = await super.send(message: message);
    sent.add(message.content);
    return id;
  }

  @override
  Future<void> exportAttachment({
    required String messageId,
    required String path,
  }) async {
    if (exportError case final error?) throw error;
    await super.exportAttachment(messageId: messageId, path: path);
    core?.phone.files[path] = anyFile;
  }
}

/// The user's account with [hiking], and in it the channel for files with
/// [files], the oldest first.
({MockUsirApp core, TestCommunities communities, FilesChannel files}) withFiles(
  List<MessageView> files, {
  CommunityRole role = CommunityRole.member,
  CommunityState state = const CommunityState.member(),
  ChannelAccess access = const ChannelAccess.joined(
    history: HistoryAccess.full(),
  ),
  ConversationState? channel,
  FileRoute route = const FileRoute(),
}) {
  final communities = TestCommunities(
    views: [
      communityIn(
        state,
        role: role,
        wasIn: state is! CommunityState_Member,
        channels: [
          channelIn('general', '综合聊天', access: access),
          channelIn('files', '群文件', kind: ChannelKind.files, access: access),
        ],
      ),
    ],
    members: [
      memberIn('ada', 'Ada', role: CommunityRole.owner, viewer: role),
      memberIn('ben', '小本', viewer: role),
      memberIn('me', '小满', role: role),
    ],
  );
  final conversation = FilesChannel(
    items: [for (final file in files) talk.item(file)],
    state: channel ?? MockConversation.openState,
    route: route,
  );
  communities.inside.channels['files'] = conversation;
  final core = signedIn(communities);
  conversation.core = core;
  return (core: core, communities: communities, files: conversation);
}
