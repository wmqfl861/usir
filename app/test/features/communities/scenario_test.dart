// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios of the communities on the mock core. The same ones run on real
// servers: with two people (integration_test/two_people_test.dart), and with
// an operator who deletes a message in one and closes it
// (integration_test/suspended_test.dart).

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_directory.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/conversation/attachments.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/communities.dart';
import '../../scenarios/messages.dart';
import '../../scenarios/private_chats.dart';
import '../../support/clipboard.dart';
import '../../support/pictures.dart';
import '../conversation/conversations.dart' as talk;
import '../messages/pages.dart' show knowPeer;
import 'group_files.dart';

/// Starts the app of somebody else than before. The phone does [system] for
/// it.
Future<void> _show(
  WidgetTester tester,
  UsirApp core, {
  SystemServices system = const NoSystemServices(),
}) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(
    UsirShell(core: core, system: system, locale: const Locale('zh')),
  );
}

/// The app of an account on another server, whose user has just got [link] to
/// [community], or finds [card] in the directory.
MockUsirApp _guest(
  CommunityView community, {
  String? link,
  DirectoryCard? card,
  required String name,
  required JoinMode mode,
  String? question,
}) => MockUsirApp(
  phone: MockPhone.regular(userId: '@uben:other.test'),
  directory: MockDirectoryApi(cards: [?card]),
  links: {
    ?link: LinkTarget.community(
      communityId: community.communityId,
      serverName: community.serverName,
      askFirst: true,
    ),
  },
  communities: MockCommunitiesApi(
    previews: {
      community.communityId: previewOf(
        id: community.communityId,
        name: name,
        joinMode: mode,
        question: question,
      ),
    },
  ),
);

Future<MockCommunity> _community(MockUsirApp core, String id) async =>
    await core.communitiesApi.openCommunity(communityId: id) as MockCommunity;

/// A channel whose server does at once what the user asks for.
class _QuickChannel extends MockConversation {
  _QuickChannel(super.id, {this.picture}) {
    onSend = _send;
  }

  /// What every picture in it shows.
  final Uint8List? picture;

  /// Gives what the user has sent to the app of somebody else.
  void Function(MessageView message)? handOn;

  /// Has it go from the app of somebody else once the user took it back.
  void Function(String messageId, RecalledBy by)? takeBack;

  void _send(String messageId) {
    if (attachmentOf(message(messageId)!.content) != null) _isHere(messageId);
    setSending(messageId, const SendState.sent());
    handOn?.call(message(messageId)!);
  }

  @override
  Future<void> recall({required String messageId}) async {
    await super.recall(messageId: messageId);
    takeBack?.call(messageId, RecalledBy.sender);
  }

  @override
  Future<void> delete({required String messageId}) async {
    await super.delete(messageId: messageId);
    takeBack?.call(messageId, RecalledBy.admin);
  }

  /// What somebody else called [from] has [sent] gets here. Whoever it
  /// mentions is the user, who may delete it as a [moderator].
  void hear(MessageView sent, {required String from, bool moderator = false}) {
    final MessageView(:messageId, :sentAtMs, :content, :quote) = sent;
    if (content is MessageContent_Image) thumbnailBytes[messageId] = picture!;
    receive(
      talk.incoming(
        messageId,
        '',
        at: DateTime.fromMillisecondsSinceEpoch(sentAtMs),
        sender: MessageSender(memberId: from, name: from),
        content: switch (content) {
          MessageContent_Text(:final text, :final mentions) =>
            MessageContent.text(
              text: text,
              mentions: [
                for (final Mention(:start, :end) in mentions)
                  Mention(
                    start: start,
                    end: end,
                    target: const MentionTarget.me(),
                  ),
              ],
            ),
          MessageContent_Image() => imageOf(
            '图片.jpg',
            state: const AttachmentState.remote(),
          ),
          _ => content,
        },
        quote: quote,
        actions: [...talk.incomingActions, if (moderator) MessageAction.delete],
      ),
    );
  }

  @override
  Future<void> download({required String messageId}) async {
    await super.download(messageId: messageId);
    _isHere(messageId);
  }

  void _isHere(String messageId) {
    if (picture case final picture?) mediaBytes[messageId] = picture;
    finishTransfer(messageId);
  }
}

/// Has [guest] join the community [made] of [owner], who sees them as [name].
/// What one of the two sends or takes back in its first channel gets to the
/// other at once; all pictures there show [picture]. Gives the channel in both
/// apps.
Future<(_QuickChannel, _QuickChannel)> _connect(
  MockUsirApp owner,
  MockUsirApp guest,
  CommunityView made, {
  String name = nameless,
  required Uint8List picture,
}) async {
  final CommunityView(:communityId) = made;
  final owners = _QuickChannel('owners', picture: picture);
  final guests = _QuickChannel('guests', picture: picture);
  owners
    ..handOn = ((sent) => guests.hear(sent, from: nameless))
    ..takeBack = ((id, by) => guests.recallByOther(id, by: by));
  guests
    ..handOn = ((sent) => owners.hear(sent, from: name, moderator: true))
    ..takeBack = ((id, by) => owners.recallByOther(id, by: by));
  await guest.communitiesApi.joinCommunity(communityId: communityId);
  (await _community(guest, communityId)).channels['general'] = guests;
  (await _community(owner, communityId))
    ..memberJoined(guest.phone.session.value.userId!, name: name)
    ..channels['general'] = owners;
  return (owners, guests);
}

/// The list of communities counts what the user has not read in [channel] of
/// the community [made].
Future<void> _countUnread(
  MockUsirApp core,
  CommunityView made,
  MockConversation channel,
) async {
  final community = await _community(core, made.communityId);
  community.current = MockCommunity.copyView(
    community.current,
    unread: channel.current.unread,
  );
}

void main() {
  testWidgets('people meet in a community that anybody can join', (
    tester,
  ) async {
    const name = '周末爬山';
    final copied = watchClipboard(tester);
    final owner = MockUsirApp(phone: MockPhone.regular());
    await _show(tester, owner);
    await makeCommunity(tester, name: name, mode: JoinMode.open);
    await copyCommunityLink(tester);

    final guest = _guest(
      owner.communitiesApi.communities.single,
      link: copied.single,
      name: name,
      mode: JoinMode.open,
    );
    await _show(tester, guest);
    await joinByLink(tester, name: name, asksFirst: true);
    await takeNickname(tester, nickname: '小本');
    await findMember(tester, nickname: '小本');
  });

  testWidgets('people see the picture of a community and share a file there', (
    tester,
  ) async {
    const name = '周末爬山';
    const file = '下山路线.gpx';
    const green = Color(0xff3d7a4f);
    final picture = await plainPicture(tester, green);
    final owner = MockUsirApp(phone: MockPhone.regular());
    final ownersPhone = FakeSystem(owner)..picture = picture;
    await _show(tester, owner, system: ownersPhone);
    await makeCommunity(tester, name: name, mode: JoinMode.open);
    await changeCommunityPicture(tester);

    // The servers hand the picture on, and then the file.
    final made = owner.communitiesApi.communities.single;
    final id = made.communityId;
    final guest = _guest(made, name: name, mode: JoinMode.open)
      ..pictures[made.avatar!] = picture;
    await guest.communitiesApi.joinCommunity(communityId: id);
    final guestsFiles = _QuickChannel('room-files');
    final joined = await _community(guest, id)
      ..channels['files'] = guestsFiles;
    joined.current = MockCommunity.copyView(
      joined.current,
      avatar: () => made.avatar,
    );
    final guestsPhone = FakeSystem(guest)..kept[file] = anyFile;
    await _show(tester, guest, system: guestsPhone);
    await findCommunityPicture(tester, name: name, color: green);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await uploadGroupFile(tester, name: file);

    (await _community(owner, id)).channels['files'] = _QuickChannel(
      'room-files',
    )..receive(fileOf('from-ben', file, moderator: true));
    await _show(tester, owner, system: ownersPhone);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await keepGroupFile(tester, name: file);
    expect(ownersPhone.keptTexts, [file]);
    await _show(tester, owner, system: ownersPhone);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await deleteGroupFile(tester, name: file);

    final uploaded = mockItemId(guestsFiles.items.single);
    guestsFiles.recallByOther(uploaded, by: RecalledBy.admin);
    await _show(tester, guest, system: guestsPhone);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await findNoGroupFile(tester);
  });

  testWidgets('people talk in a community and send a picture on to another', (
    tester,
  ) async {
    const name = '周末爬山';
    const family = '家里人';
    const nickname = '小本';
    const greeting = '大家好，我是新来的';
    const reply = '欢迎！';
    const green = Color(0xff3d7a4f);
    final picture = await plainPicture(tester, green);
    final owner = MockUsirApp(phone: MockPhone.regular());
    final ownersPhone = FakeSystem(owner)..pictures = [FakePicture(picture)];
    await _show(tester, owner);
    await makeCommunity(tester, name: name, mode: JoinMode.open);
    await _show(tester, owner);
    await makeCommunity(tester, name: family, mode: JoinMode.invite);

    // Somebody else is in both, with a nickname only in the first one.
    final [hiking, home] = owner.communitiesApi.communities;
    final guest = _guest(hiking, name: name, mode: JoinMode.open);
    final guestsPhone = FakeSystem(guest);
    guest.communitiesApi
      ..previews[home.communityId] = previewOf(
        id: home.communityId,
        name: family,
        joinMode: JoinMode.invite,
      )
      ..receiveInvitation(home.communityId);
    final (ownersHiking, guestsHiking) = await _connect(
      owner,
      guest,
      hiking,
      name: nickname,
      picture: picture,
    );
    final (_, guestsHome) = await _connect(
      owner,
      guest,
      home,
      picture: picture,
    );

    await _show(tester, guest);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await writeMessage(tester, greeting);
    await findMarks(tester, greeting, ['已发出']);

    await _countUnread(owner, hiking, ownersHiking);
    await _show(tester, owner);
    await findUnread(tester, name: name, count: 1);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await findMessage(tester, greeting, from: nickname);
    await answerMessage(tester, to: greeting, text: reply);
    final plan = await mentionMember(
      tester,
      nickname: nickname,
      text: '周六去爬山吗？',
    );

    await _countUnread(guest, hiking, guestsHiking);
    await _show(tester, guest);
    await findUnread(tester, name: name, count: 2);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await findAnswer(tester, to: greeting, text: reply);
    await findMention(tester, plan, nickname: nickname);

    await _show(tester, owner, system: ownersPhone);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await sendPicture(tester);

    await _show(tester, guest, system: guestsPhone);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findPicture(tester, from: nameless, color: green);
    await keepPicture(tester);
    expect(guestsPhone.savedPictures, hasLength(1));
    await forwardPicture(tester, community: name, channel: 'general');
    final (:messageId, :to) = guestsHome.forwarded.single;
    final ForwardTarget_Channel(:communityId, :key) =
        to as ForwardTarget_Channel;
    expect((communityId, key), (hiking.communityId, 'general'));

    final MessageView(:content, :sentAtMs) = guestsHome.message(messageId)!;
    final sentOn = talk.outgoing(
      messageId,
      '',
      at: DateTime.fromMillisecondsSinceEpoch(sentAtMs),
      content: content,
    );
    guestsHiking.receive(sentOn);
    ownersHiking.hear(sentOn, from: nickname, moderator: true);
    await _show(tester, owner);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await findPicture(tester, from: nickname, color: green);

    // The owner deletes that, and takes the first one back.
    await deletePicture(tester);
    await _show(tester, owner);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await takePictureBack(tester);

    await _show(tester, guest);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await findTakenBack(tester, line: '管理员删除了你的一条消息');
    await _show(tester, guest);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findTakenBack(tester, line: '$nameless 撤回了一条消息');
  });

  testWidgets('somebody reads why their message was deleted', (tester) async {
    const reason = ReportReason.scam;
    const message = '这个二维码收了押金就不见了。\n要申诉就写信给我。';
    const advert = '扫码付定金';
    final owner = MockUsirApp(phone: MockPhone.regular());
    await _show(tester, owner);
    await makeCommunity(tester, name: '周末爬山', mode: JoinMode.open);
    await writeMessage(tester, advert);
    final made = owner.communitiesApi.communities.single;
    final channels = (await _community(owner, made.communityId)).channels;
    final sent = channels['general']!.items.single as TimelineItem_Message;
    channels['general']!.deleteByOperator(
      sent.message.messageId,
      reason: reason,
      message: message,
    );
    await readWhyDeleted(tester, reason: reason, message: message);
    expect(find.text(advert), findsNothing);
  });

  testWidgets('somebody reads why their community is being closed', (
    tester,
  ) async {
    const reason = ReportReason.scam;
    const message = '说好免费的，去了要交钱。\n要申诉就写信给我。';
    final owner = MockUsirApp(phone: MockPhone.regular());
    await _show(tester, owner);
    await makeCommunity(tester, name: '周末爬山', mode: JoinMode.open);
    final made = owner.communitiesApi.communities.single;
    final community = await _community(owner, made.communityId);
    community.close(
      dissolvesAtMs: dissolution,
      reason: reason,
      message: message,
    );
    await readWhyClosing(tester, reason: reason, message: message);
    community.close(dissolvesAtMs: null);
    await learnThatItStays(tester);
  });

  testWidgets('somebody reads why their community left the directory', (
    tester,
  ) async {
    const reason = ReportReason.impersonation;
    const message = '名字和头像用的是市登山协会的。\n换成你们自己的，再请我看一次。';
    final owner = MockUsirApp(
      phone: MockPhone.regular(),
      directory: MockDirectoryApi(categoryList: demoCategories),
    );
    await _show(tester, owner);
    await makeCommunity(tester, name: '周末爬山', mode: JoinMode.open);
    await listCommunity(tester, interest: '户外', tag: '新手友好');
    final made = owner.communitiesApi.communities.single;
    final community = await _community(owner, made.communityId);
    final now = DateTime.now().millisecondsSinceEpoch;
    community.directoryAnswer = ListingStatus(
      state: const ListingState.refused(
        reason: ListingRefusal.communityRemoved,
      ),
      sinceMs: now,
      answeredAtMs: now,
      removal: ListingRemoval(
        removedAtMs: now,
        reason: reason,
        message: message,
      ),
      directory: 'directory.example.org',
    );
    await readWhyRemoved(tester, tag: '爬山', reason: reason, message: message);
  });

  testWidgets('people find a community in the public directory', (
    tester,
  ) async {
    const name = '周末爬山';
    final owner = MockUsirApp(
      phone: MockPhone.regular(),
      directory: MockDirectoryApi(categoryList: demoCategories),
    );
    await _show(tester, owner);
    await makeCommunity(tester, name: name, mode: JoinMode.open);
    await listCommunity(tester, interest: '户外', tag: '新手友好');

    final made = owner.communitiesApi.communities.single;
    final listing = made.settings!.listing!;
    final guest = _guest(
      made,
      card: DirectoryCard(
        communityId: made.communityId,
        serverName: made.serverName,
        name: name,
        category: listing.category!,
        tags: listing.tags,
        lang: listing.lang!,
        joinMode: JoinMode.open,
        memberCount: 1,
        updatedAtMs: 0,
      ),
      name: name,
      mode: JoinMode.open,
    );
    await _show(tester, guest);
    await joinFromDirectory(tester, name: name);
  });

  testWidgets('an admin lets somebody from another server in', (tester) async {
    const name = '读书会';
    const question = '为什么想加入？';
    const answer = '喜欢读科幻';
    const mode = JoinMode.approval;
    final copied = watchClipboard(tester);
    final owner = MockUsirApp(phone: MockPhone.regular());
    await _show(tester, owner);
    await makeCommunity(tester, name: name, mode: mode);
    await askApplicants(tester, question: question);
    await copyCommunityLink(tester);

    final made = owner.communitiesApi.communities.single;
    final id = made.communityId;
    final guest = _guest(
      made,
      link: copied.single,
      name: name,
      mode: mode,
      question: question,
    );
    await _show(tester, guest);
    await applyByLink(
      tester,
      name: name,
      question: question,
      answer: answer,
      asksFirst: true,
    );

    // The servers hand the application on, and then the invitations.
    final community = await _community(owner, id);
    community.receiveApplication(
      JoinApplication(
        userId: guest.phone.session.value.userId!,
        answer: guest.communitiesApi.answers[id],
        appliedAtMs: 0,
      ),
    );
    await _show(tester, owner);
    await approveApplicant(tester, name: name, answer: answer);
    expect(community.applicationList, isEmpty);
    (await _community(guest, id)).current = communityIn(
      const CommunityState.member(),
      id: id,
      name: name,
      joinMode: mode,
    );
    await _show(tester, guest);
    await enterCommunity(tester, name: name, mode: mode);
  });

  testWidgets('an admin invites somebody from another server', (tester) async {
    const name = '家里人';
    const mode = JoinMode.invite;
    final copied = watchClipboard(tester);
    final owner = MockUsirApp(phone: MockPhone.regular());
    await _show(tester, owner);
    await makeCommunity(tester, name: name, mode: mode);

    final made = owner.communitiesApi.communities.single;
    final guest = _guest(made, name: name, mode: mode);
    await _show(tester, guest);
    await copyAccountLink(tester);

    knowPeer(owner, link: copied.single, peer: guest);
    await _show(tester, owner);
    await inviteByLink(tester, name: name);

    // The servers hand the invitation on.
    guest.communitiesApi.receiveInvitation(made.communityId);
    await _show(tester, guest);
    await acceptInvitation(tester, name: name, mode: mode);
  });
}
