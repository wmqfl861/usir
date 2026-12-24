// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios of the communities on the mock core. The same ones run with
// two people on two real servers (integration_test/communities_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/communities.dart';
import '../../support/clipboard.dart';
import 'communities.dart';

/// Starts the app of somebody else than before.
Future<void> _show(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
}

/// The app of an account on another server, whose user has just got [link] to
/// [community].
MockUsirApp _guest(
  String link,
  CommunityView community, {
  required String name,
  required JoinMode mode,
  String? question,
}) => MockUsirApp(
  phone: MockPhone.regular(userId: '@uben:other.test'),
  links: {
    link: LinkTarget.community(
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
      copied.single,
      owner.communitiesApi.communities.single,
      name: name,
      mode: JoinMode.open,
    );
    await _show(tester, guest);
    await joinByLink(tester, name: name, asksFirst: true);
    await takeNickname(tester, nickname: '小本');
    await findMember(tester, nickname: '小本');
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
      copied.single,
      made,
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
}
