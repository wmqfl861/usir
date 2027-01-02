// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/communities/member_parts.dart';
import 'package:usir_app/features/communities/members_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/verify_in_person_page.dart';
import 'package:usir_app/features/reports/report_page.dart';

import '../../support/fake_system.dart';
import 'communities.dart';

void main() {
  setUpGoldens();

  const page = MembersPage(communityId: hiking);

  /// The members, as the user sees them in the role [viewer].
  List<MemberEntry> people({CommunityRole viewer = CommunityRole.member}) => [
    memberIn('ada', 'Ada', role: CommunityRole.owner, viewer: viewer),
    memberIn('ben', '小本', role: CommunityRole.admin, viewer: viewer),
    memberIn('cleo', 'Cleo', viewer: viewer, muted: const Duration(hours: 3)),
    memberIn('me', '小满', role: viewer, viewer: viewer),
    memberIn('nobody', null, viewer: viewer),
    memberIn('dora', '朵拉', viewer: viewer, invited: true),
  ];

  TestCommunities communities({
    CommunityRole role = CommunityRole.member,
    JoinMode joinMode = JoinMode.approval,
    List<MemberEntry>? members,
  }) => TestCommunities(
    views: [
      communityIn(
        const CommunityState.member(),
        role: role,
        joinMode: joinMode,
      ),
    ],
    members: members ?? people(viewer: role),
  );

  /// Opens the list on a phone so tall that all of [people] show.
  Future<void> open(WidgetTester tester, TestCommunities communities) async {
    tester.view.physicalSize = const Size(360, 1200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await pumpPage(tester, signedIn(communities), page);
  }

  /// Who is in the list, from above.
  List<String> names(WidgetTester tester) => [
    for (final row in tester.widgetList<MemberRow>(find.byType(MemberRow)))
      row.member.handle,
  ];

  pageGolden(
    'members_owner',
    core: demoCore,
    page: () => MembersPage(communityId: DemoCommunity.hiking.id),
    size: const Size(360, 1080),
  );
  pageGolden(
    'members',
    core: demoCore,
    page: () => MembersPage(communityId: DemoCommunity.games.id),
  );
  pageGolden(
    'members_nobody',
    core: demoCore,
    page: () => MembersPage(communityId: DemoCommunity.translation.id),
    act: (tester) => typeInto(tester, key('members.find'), 'zzz'),
  );
  pageGolden(
    'member',
    core: demoCore,
    page: () => MemberPage(
      communityId: DemoCommunity.film.id,
      memberId: demoHandle(DemoPerson.yelan),
    ),
  );
  pageGolden(
    'member_owner',
    core: demoCore,
    page: () => MemberPage(
      communityId: DemoCommunity.hiking.id,
      memberId: demoHandle(DemoPerson.mika),
    ),
  );
  pageGolden(
    'member_invited',
    core: demoCore,
    page: () => MemberPage(
      communityId: DemoCommunity.hiking.id,
      memberId: demoHandle(DemoPerson.xiaotang),
    ),
  );
  pageGolden(
    'member_me',
    core: demoCore,
    page: () => MemberPage(
      communityId: DemoCommunity.film.id,
      memberId: demoHandle(DemoPerson.me),
    ),
  );
  pageGolden(
    'member_gone',
    core: demoCore,
    page: () => MemberPage(
      communityId: DemoCommunity.film.id,
      memberId: 'gone',
      name: '阿周',
    ),
  );

  testWidgets('lists the owner and the admins, the members, then the invited', (
    tester,
  ) async {
    await open(tester, communities());
    expect(names(tester), ['ada', 'ben', 'cleo', 'me', 'nobody', 'dora']);
    expect(find.text('群主和管理员（2）'), findsOneWidget);
    expect(find.text('成员（3）'), findsOneWidget);
    expect(find.text('已经邀请，还没有加入（1）'), findsOneWidget);
    expect(find.text('没有名字的成员'), findsOneWidget);
    expect(find.textContaining('也加密给了他们'), findsOneWidget);
    // Nobody has keys where nothing is encrypted.
    await open(tester, communities(joinMode: JoinMode.open));
    expect(find.textContaining('也加密给了他们'), findsNothing);
  });

  testWidgets('shows accounts only to the owner and the admins', (
    tester,
  ) async {
    await open(tester, communities());
    expect(find.textContaining('usir.test'), findsNothing);
    // Not even by a search that finds nobody.
    await typeInto(tester, key('members.find'), '@uben');
    expect(names(tester), isEmpty);
    expect(find.text('没有找到'), findsOneWidget);
    await tapOn(tester, key('members.clear'));
    await tapOn(tester, key('member.ben'));
    expect(find.byType(MemberPage), findsOneWidget);
    expect(find.textContaining('usir.test'), findsNothing);

    for (final role in [CommunityRole.admin, CommunityRole.owner]) {
      await open(tester, communities(role: role));
      expect(find.textContaining('@uben:usir.test'), findsOneWidget);
      await typeInto(tester, key('members.find'), '@uben');
      expect(names(tester), ['ben']);
      await tapOn(tester, key('member.ben'));
      expect(find.text('@uben:usir.test'), findsOneWidget);
    }
  });

  testWidgets('finds a member by the nickname', (tester) async {
    await open(tester, communities());
    await typeInto(tester, key('members.find'), ' CLEO ');
    expect(names(tester), ['cleo']);
    expect(find.text('成员（1）'), findsOneWidget);
    await typeInto(tester, key('members.find'), '小');
    expect(names(tester), ['ben', 'me']);
    await tapOn(tester, key('members.clear'));
    expect(names(tester), hasLength(6));
  });

  testWidgets('says who is muted only to those whom it concerns', (
    tester,
  ) async {
    await open(tester, communities());
    expect(find.textContaining('禁言到'), findsNothing);
    await open(tester, communities(role: CommunityRole.admin));
    expect(find.text('禁言到 2026年7月1日 17:30'), findsOneWidget);
    await open(
      tester,
      communities(
        members: [
          memberIn('ada', 'Ada', role: CommunityRole.owner),
          memberIn('me', '小满', muted: const Duration(hours: 3)),
        ],
      ),
    );
    expect(find.text('禁言到 2026年7月1日 17:30'), findsOneWidget);
  });

  testWidgets('follows who comes, goes and changes', (tester) async {
    final now = communities(role: CommunityRole.owner);
    await open(tester, now);
    now.inside.memberLeft('cleo');
    await now.inside.change(
      change: const CommunityChange.revokeAdmin(userId: '@uben:usir.test'),
    );
    await settle(tester);
    expect(names(tester), isNot(contains('cleo')));
    expect(find.text('管理员'), findsNothing);
    expect(find.text('群主和管理员（2）'), findsOneWidget);
  });

  testWidgets('builds only what is on the screen of 5000 members', (
    tester,
  ) async {
    await open(
      tester,
      communities(
        members: [
          memberIn('ada', 'Ada', role: CommunityRole.owner),
          for (var number = 1; number < 5000; number++)
            memberIn('$number', 'member $number'),
        ],
      ),
    );
    expect(find.text('成员（4999）'), findsOneWidget);
    expect(names(tester).length, lessThan(30));
    await typeInto(tester, key('members.find'), 'member 4999');
    expect(names(tester), ['4999']);
  });

  testWidgets('finds members from the top of the list, wherever the user was', (
    tester,
  ) async {
    await open(
      tester,
      communities(
        members: [
          memberIn('ada', 'Ada', role: CommunityRole.owner),
          for (var number = 1; number < 5000; number++)
            memberIn('$number', 'member $number'),
        ],
      ),
    );
    final field = key('members.find');
    final list = find.byType(CustomScrollView);
    for (var times = 0; times < 5; times++) {
      await tester.drag(list, const Offset(0, -1000));
    }
    await settle(tester);
    expect(names(tester), isNot(contains('1')));
    expect(field.hitTestable(), findsNothing);

    // The field comes back as soon as the user turns round.
    await tester.drag(list, const Offset(0, 100));
    await settle(tester);
    expect(names(tester), isNot(contains('1')));
    expect(field.hitTestable(), findsOneWidget);
    expect(tester.getTopLeft(field).dy, lessThan(100));

    await typeInto(tester, field, 'member 1');
    expect(names(tester).take(3), ['1', '10', '11']);
    expect(field.hitTestable(), findsOneWidget);
  });

  testWidgets('has room beside the keyboard of a phone on its side', (
    tester,
  ) async {
    await pumpPage(tester, signedIn(communities()), page);
    await layOnItsSide(tester);
    await typeInto(tester, key('members.find'), 'cleo');
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -90));
    await settle(tester);
    await tapOn(tester, key('member.cleo'));
    expect(find.byType(MemberPage), findsOneWidget);
  });

  testWidgets('says why the members do not show, and tries again', (
    tester,
  ) async {
    final now = communities()..openError = offline;
    await open(tester, now);
    expect(names(tester), isEmpty);
    now.openError = null;
    await tapOn(tester, key('page.retry'));
    expect(names(tester), hasLength(6));
  });

  testWidgets('closes to those who are out', (tester) async {
    final now = communities();
    await open(tester, now);
    now.inside.out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(names(tester), isEmpty);
    expect(find.text('你被移出了社群'), findsOneWidget);
  });

  group('A member', () {
    MockChatsApi chats() => MockChatsApi(
      userId: me,
      members: {
        (hiking, 'cleo'): const MockMember(
          userId: '@ucleo:usir.test',
          name: 'Cleo',
        ),
      },
    );

    Future<void> open(
      WidgetTester tester,
      String handle, {
      TestCommunities? inside,
      MockChatsApi? chatting,
      SessionPhase phase = SessionPhase.signedIn,
    }) => pumpPage(
      tester,
      signedIn(inside ?? communities(), chats: chatting, phase: phase),
      MemberPage(communityId: hiking, memberId: handle),
    );

    testWidgets('is asked for a private chat with the community named', (
      tester,
    ) async {
      final chatting = chats();
      await open(tester, 'cleo', chatting: chatting);
      await tapOn(tester, key('member.chat'));
      expect(find.byType(ComposeRequestPage), findsOneWidget);
      expect(find.textContaining('周末爬山'), findsOneWidget);
      await tapOn(tester, key('compose.send'));
      final chat = chatting.chats.single;
      expect(chat.request?.sourceCommunityId, hiking);
      expect(chat.peerUserId, isNull);
    });

    testWidgets('is blocked after a question', (tester) async {
      final chatting = chats();
      await open(tester, 'cleo', chatting: chatting);
      final blocked = <List<BlockedAccount>>[];
      addTearDown(chatting.blockedAccounts().listen(blocked.add).cancel);
      await tapOn(tester, key('member.block'));
      await tapOn(tester, refuse);
      expect(blocked.last, isEmpty);
      await tapOn(tester, key('member.block'));
      expect(find.text('拉黑Cleo？'), findsOneWidget);
      await tapOn(tester, agree);
      expect(blocked.last.single.name, 'Cleo');
      expect(find.text('已拉黑'), findsOneWidget);
    });

    testWidgets('is blocked by an admin who reads what that costs', (
      tester,
    ) async {
      final inside = communities(role: CommunityRole.admin);
      await open(tester, 'cleo', inside: inside, chatting: chats());
      await tapOn(tester, key('member.block'));
      expect(find.textContaining('对方也在你管理的“周末爬山”里。'), findsOneWidget);
    });

    testWidgets('is verified in person', (tester) async {
      const person = DemoPerson.mika;
      await pumpPage(
        tester,
        demoCore(),
        MemberPage(
          communityId: DemoCommunity.games.id,
          memberId: demoHandle(person),
        ),
      );
      await tapOn(tester, key('member.verify'));
      // Somebody else shows their code: the list does not tell the account,
      // and neither does this.
      systemOf(tester).showCode(demoUserLink(DemoPerson.qiao));
      await settle(tester);
      expect(find.text(DemoPerson.qiao.id), findsOneWidget);
      expect(find.text(person.id), findsNothing);

      await tapOn(tester, key('verify.again'));
      systemOf(tester).showCode(demoUserLink(person));
      await settle(tester);
      expect(find.byIcon(Icons.verified_user_outlined), findsOneWidget);
      expect(find.text(person.id), findsNothing);
      await tapOn(tester, key('verify.done'));
      expect(find.byType(MemberPage), findsOneWidget);
    });

    testWidgets('is reported to the owner and the admins', (tester) async {
      await open(tester, 'cleo');
      await tapOn(tester, key('member.report'));
      expect(
        tester.widget<ReportPage>(find.byType(ReportPage)).subject.target,
        const ReportTarget.member(handle: 'cleo'),
      );
      expect(find.text('举报“Cleo”'), findsOneWidget);
      expect(keyStarting('report.reason.'), findsWidgets);
    });

    testWidgets('who has not joined yet takes no private chat', (tester) async {
      await open(tester, 'dora');
      expect(find.text('还没有接受邀请'), findsOneWidget);
      expect(key('member.chat'), findsNothing);
      // Nor have they done anything here yet.
      expect(key('member.report'), findsNothing);
      expect(key('member.block'), findsOneWidget);
    });

    testWidgets('who is the user gets the way to the nickname', (tester) async {
      await open(tester, 'me');
      expect(key('member.chat'), findsNothing);
      expect(key('member.report'), findsNothing);
      expect(key('member.block'), findsNothing);
      await tapOn(tester, key('community.nickname'));
      expect(key('nickname.field'), findsOneWidget);
    });

    testWidgets('who leaves is no longer there', (tester) async {
      final inside = communities();
      await open(tester, 'cleo', inside: inside);
      inside.inside.memberLeft('cleo');
      await settle(tester);
      expect(find.text('已经不在这个社群里'), findsOneWidget);
      expect(key('member.chat'), findsNothing);
      // What they did is still there.
      await tapOn(tester, key('member.report'));
      expect(keyStarting('report.reason.'), findsWidgets);
    });

    testWidgets('who left can still be blocked', (tester) async {
      final chatting = chats();
      final blocked = <List<BlockedAccount>>[];
      addTearDown(chatting.blockedAccounts().listen(blocked.add).cancel);
      await pumpPage(
        tester,
        signedIn(communities(members: []), chats: chatting),
        const MemberPage(communityId: hiking, memberId: 'cleo', name: 'Cleo'),
      );
      expect(find.text('Cleo'), findsOneWidget);
      await tapOn(tester, key('member.block'));
      expect(find.text('拉黑Cleo？'), findsOneWidget);
      await tapOn(tester, agree);
      expect(blocked.last.single.name, 'Cleo');
    });

    testWidgets('can only be looked at while the account is read only', (
      tester,
    ) async {
      await open(tester, 'cleo', phase: SessionPhase.readOnly);
      expect(find.text('Cleo'), findsOneWidget);
      expect(canTap(tester, key('member.chat')), isFalse);
      await tapOn(tester, key('member.verify'));
      expect(find.byType(VerifyInPersonPage), findsNothing);
      await tapOn(tester, key('member.block'));
      expect(agree, findsNothing);
      await tapOn(tester, key('member.report'));
      expect(find.byType(ReportPage), findsNothing);
    });

    testWidgets('can be verified and blocked by a suspended account', (
      tester,
    ) async {
      final chatting = chats();
      final core = signedIn(communities(), chats: chatting)
        ..phone.suspend(MockPhone.suspension());
      await pumpPage(
        tester,
        core,
        const MemberPage(communityId: hiking, memberId: 'cleo'),
      );
      expect(canTap(tester, key('member.chat')), isFalse);
      await tapOn(tester, key('member.report'));
      expect(find.byType(ReportPage), findsNothing);

      await tapOn(tester, key('member.verify'));
      expect(find.byType(VerifyInPersonPage), findsOneWidget);
      await tapOn(tester, find.byType(CloseButton));
      final blocked = <List<BlockedAccount>>[];
      addTearDown(chatting.blockedAccounts().listen(blocked.add).cancel);
      await tapOn(tester, key('member.block'));
      await tapOn(tester, agree);
      expect(blocked.last.single.name, 'Cleo');
    });
  });
}
