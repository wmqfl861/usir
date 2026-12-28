// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios of the communities on the mock core. The same ones run on real
// servers: with two people (integration_test/two_people_test.dart), and with
// an operator who deletes a message in one and closes it
// (integration_test/suspended_test.dart).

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
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/communities.dart';
import '../../scenarios/messages.dart';
import '../../scenarios/private_chats.dart';
import '../../support/clipboard.dart';
import '../../support/pictures.dart';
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

/// A channel for files whose server does at once what the user asks for.
class _QuickFiles extends MockConversation {
  _QuickFiles() : super('room-files') {
    onSend = (messageId) {
      finishTransfer(messageId);
      setSending(messageId, const SendState.sent());
    };
  }

  @override
  Future<void> download({required String messageId}) async {
    await super.download(messageId: messageId);
    finishTransfer(messageId);
  }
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
    final picture = (await tester.runAsync(
      () => pictureFile(
        60,
        40,
        (canvas) => canvas.drawColor(green, BlendMode.src),
      ),
    ))!;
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
    final joined = await _community(guest, id)
      ..channels['files'] = _QuickFiles();
    joined.current = MockCommunity.copyView(
      joined.current,
      avatar: () => made.avatar,
    );
    final guestsPhone = FakeSystem(guest)..kept[file] = anyFile;
    await _show(tester, guest, system: guestsPhone);
    await findCommunityPicture(tester, name: name, color: green);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await uploadGroupFile(tester, name: file);

    (await _community(owner, id)).channels['files'] = _QuickFiles()
      ..receive(fileOf('from-ben', file));
    await _show(tester, owner, system: ownersPhone);
    await enterCommunity(tester, name: name, mode: JoinMode.open);
    await keepGroupFile(tester, name: file);
    expect(ownersPhone.keptTexts, [file]);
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
