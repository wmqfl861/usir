// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/members_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/community_admin/applications_page.dart';
import 'package:usir_app/features/community_admin/bans_page.dart';
import 'package:usir_app/features/community_admin/dissolve_page.dart';
import 'package:usir_app/features/community_admin/edit_channels_page.dart';
import 'package:usir_app/features/community_admin/edit_profile_page.dart';
import 'package:usir_app/features/community_admin/file_usage_page.dart';
import 'package:usir_app/features/community_admin/invite_page.dart';
import 'package:usir_app/features/community_admin/join_mode_page.dart';
import 'package:usir_app/features/community_admin/join_question_page.dart';
import 'package:usir_app/features/community_admin/listing_page.dart';
import 'package:usir_app/features/community_admin/manage_page.dart';
import 'package:usir_app/features/community_admin/mute_page.dart';
import 'package:usir_app/features/community_admin/retention_page.dart';
import 'package:usir_app/features/community_admin/transfer_page.dart';
import 'package:usir_app/features/community_admin/waiting_page.dart';
import 'package:usir_app/features/reports/received_reports_page.dart';

import 'people.dart';

const _page = ManagePage(communityId: hiking);

/// [hiking] with somebody who applied and somebody who was not invited into
/// every channel yet.
TestCommunities _communities({
  CommunityRole role = CommunityRole.admin,
  JoinMode joinMode = JoinMode.approval,
}) => TestCommunities(
  views: [managed(role: role, joinMode: joinMode, applications: 1)],
  members: [memberIn('noor', 'Noor', viewer: role)],
  applications: [applicationOf(songci, '宋词')],
  waiting: [
    waitingFor(noor, 'Noor', ['general']),
  ],
);

/// [_communities], while the operator closes [hiking], for the user as its
/// owner.
TestCommunities _closing() {
  final communities = _communities(role: CommunityRole.owner);
  communities.inside.close(dissolvesAtMs: dissolution);
  return communities;
}

/// The number next to a row.
int? _count(WidgetTester tester, String row) {
  final badge = find.descendant(
    of: key(row),
    matching: find.byType(CountBadge),
  );
  return badge.evaluate().isEmpty
      ? null
      : tester.widget<CountBadge>(badge).count;
}

void main() {
  setUpGoldens();

  pageGolden(
    'manage',
    page: () => ManagePage(communityId: DemoCommunity.hiking.id),
    core: demoCore,
  );
  pageGolden(
    'manage_settings',
    page: () => ManagePage(communityId: DemoCommunity.hiking.id),
    core: demoCore,
    act: (tester) async {
      await tester.scrollUntilVisible(key('manage.dissolve'), 200);
      await tester.drag(find.byType(Scrollable).first, const Offset(0, -400));
      await settle(tester);
    },
  );

  testWidgets('leads to what the owner and admins look after', (tester) async {
    final communities = _communities();
    communities.inside.reports.receive(
      reporter: 'noor',
      target: const ReportTarget.member(handle: 'noor'),
    );
    await pumpPage(
      tester,
      signedIn(communities),
      const CommunityProfilePage(communityId: hiking),
    );
    expect(_count(tester, 'profile.manage'), 3);
    await tapOn(tester, key('profile.manage'));
    expect(find.byType(ManagePage), findsOneWidget);
    for (final (row, count, page) in [
      ('manage.applications', 1, ApplicationsPage),
      ('manage.waiting', 1, WaitingPage),
      ('manage.reports', 1, ReceivedReportsPage),
      ('manage.invite', null, InvitePage),
      ('manage.members', null, MembersPage),
      ('manage.mute', null, MutePage),
      ('manage.bans', null, BansPage),
      ('manage.files', null, FileUsagePage),
    ]) {
      expect(_count(tester, row), count, reason: row);
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
    }
  });

  testWidgets('counts the reports that wait for the user', (tester) async {
    final communities = _communities();
    final reports = communities.inside.reports;
    String report() => reports.receive(
      reporter: 'noor',
      target: const ReportTarget.member(handle: 'noor'),
    );
    await pumpPage(tester, signedIn(communities), _page);
    expect(_count(tester, 'manage.reports'), isNull);
    final first = report();
    report();
    await settle(tester);
    expect(_count(tester, 'manage.reports'), 2);
    reports.setDone(first, done: true);
    await settle(tester);
    expect(_count(tester, 'manage.reports'), 1);
  });

  testWidgets('leads the owner to everything about the community', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(800, 2000);
    addTearDown(tester.view.reset);
    await pumpPage(
      tester,
      signedIn(_communities(role: CommunityRole.owner)),
      _page,
    );
    for (final (row, page) in [
      ('manage.profile', EditProfilePage),
      ('manage.channels', EditChannelsPage),
      ('manage.joinMode', JoinModePage),
      ('manage.question', JoinQuestionPage),
      ('manage.retention', RetentionPage),
      ('manage.listing', ListingPage),
      ('manage.transfer', TransferPage),
      ('manage.dissolve', DissolvePage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
      expect(find.byType(ManagePage), findsOneWidget, reason: row);
    }
  });

  testWidgets('says how the community is set up', (tester) async {
    final communities = _communities(role: CommunityRole.owner);
    await pumpPage(tester, signedIn(communities), _page);
    void says(String row, String value) => expect(
      find.descendant(of: key(row), matching: find.text(value)),
      findsOneWidget,
      reason: row,
    );
    await tester.scrollUntilVisible(key('manage.listing'), 100);
    says('manage.joinMode', '申请后审核');
    says('manage.question', '没有设置');
    says('manage.retention', '90 天');
    says('manage.listing', '没有上架');
    for (final change in const [
      CommunityChange.joinQuestion(question: '走过哪条线？'),
      CommunityChange.retention(days: 30),
      CommunityChange.list(category: 'outdoors', tags: ['爬山'], lang: 'zh-Hans'),
    ]) {
      await communities.inside.change(change: change);
    }
    await settle(tester);
    says('manage.question', '走过哪条线？');
    says('manage.retention', '30 天');
    says('manage.listing', '已上架');
    // Nobody applies any more, and the directory is not for invited people.
    await communities.inside.change(
      change: const CommunityChange.joinMode(joinMode: JoinMode.invite),
    );
    await settle(tester);
    says('manage.joinMode', '仅限邀请');
    expect(key('manage.question'), findsNothing);
    expect(key('manage.listing'), findsNothing);
  });

  testWidgets('says that the directory refuses the community', (tester) async {
    final communities = _communities(role: CommunityRole.owner);
    final community = communities.inside;
    const refused = ListingStatus(
      state: ListingState.refused(reason: ListingRefusal.communityRemoved),
    );
    Future<void> shows(String value) async {
      await pumpPage(tester, signedIn(communities), _page);
      await tester.scrollUntilVisible(key('manage.listing'), 100);
      await settle(tester);
      final row = find.descendant(
        of: key('manage.listing'),
        matching: find.text(value),
      );
      expect(row, findsOneWidget);
    }

    // Nobody has listed it.
    community.directoryAnswer = refused;
    await shows('没有上架');
    expect(community.listingAsked, 0);
    await community.change(
      change: const CommunityChange.list(
        category: 'outdoors',
        tags: ['爬山'],
        lang: 'zh-Hans',
      ),
    );
    await shows('目录不收');
    // What the page says about it may have changed by then.
    community.directoryAnswer = null;
    await tapOn(tester, key('manage.listing'));
    expect(find.text('目录收下了'), findsOneWidget);
    await tapOn(tester, find.byType(BackButton));
    expect(find.text('已上架'), findsOneWidget);
    // Without the network it is as the owner has it.
    community.listingStatusError = MockErrors.offline;
    await shows('已上架');
  });

  testWidgets('switches what new members see and who uploads files', (
    tester,
  ) async {
    final communities = _communities(role: CommunityRole.owner);
    CommunitySettings settings() => communities.inside.current.settings!;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('manage.history'));
    expect(settings().historyVisible, isFalse);
    await tapOn(tester, key('manage.history'));
    expect(settings().historyVisible, isTrue);
    await tapOn(tester, key('manage.uploads'));
    expect(settings().fileUploaders, FileUploaders.admins);
    await tapOn(tester, key('manage.uploads'));
    expect(settings().fileUploaders, FileUploaders.members);
  });

  testWidgets('leaves the community itself to the owner', (tester) async {
    await pumpPage(tester, signedIn(_communities()), _page);
    await tester.scrollUntilVisible(key('manage.files'), 100);
    for (final row in [
      'profile',
      'channels',
      'joinMode',
      'question',
      'retention',
      'history',
      'uploads',
      'listing',
      'transfer',
      'dissolve',
    ]) {
      expect(key('manage.$row'), findsNothing, reason: row);
    }
  });

  testWidgets('counts along', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside
      ..receiveApplication(applicationOf('@ulate:usir.test', '晚到'))
      ..withdrawApplication(songci)
      ..withdrawApplication('@ulate:usir.test');
    await communities.inside.removeMember(userId: noor);
    await settle(tester);
    expect(_count(tester, 'manage.applications'), isNull);
    // There is a list of unfinished invitations only while there are some.
    expect(key('manage.waiting'), findsNothing);
  });

  testWidgets('offers no applications where nobody can apply', (tester) async {
    for (final joinMode in [JoinMode.open, JoinMode.invite]) {
      await pumpPage(tester, signedIn(_communities(joinMode: joinMode)), _page);
      expect(key('manage.applications'), findsNothing, reason: '$joinMode');
      expect(key('manage.invite'), findsOneWidget, reason: '$joinMode');
    }
  });

  testWidgets('says while everyone is muted', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.text('全员禁言中'), findsNothing);
    await communities.inside.change(
      change: const CommunityChange.muteAll(muted: true),
    );
    await settle(tester);
    expect(find.text('全员禁言中'), findsOneWidget);
  });

  testWidgets('says what the server rejected after all, until it is changed '
      'again', (tester) async {
    final communities = _communities(role: CommunityRole.owner);
    final inside = communities.inside..confirmsChanges = false;
    await inside.change(change: const CommunityChange.muteAll(muted: true));
    await inside.change(change: const CommunityChange.addChannel(name: '拼车'));
    inside.rejectUnconfirmed(RejectReason.limitExceeded);
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.text('全员禁言的改动没有生效'), findsOneWidget);
    expect(find.text('频道的改动没有生效'), findsOneWidget);
    expect(find.text('超过了服务器的上限。'), findsNWidgets(2));

    inside.confirmsChanges = true;
    await inside.change(change: const CommunityChange.muteAll(muted: true));
    await settle(tester);
    expect(keyStarting('rejected.').evaluate(), hasLength(1));
    expect(find.text('频道的改动没有生效'), findsOneWidget);
  });

  testWidgets('names every part and every reason', (tester) async {
    final said = <String>{};
    for (final (index, about) in CommunityPart.values.indexed) {
      final reason = RejectReason.values[index % RejectReason.values.length];
      final view = managed(role: CommunityRole.owner);
      await pumpPage(
        tester,
        signedIn(
          TestCommunities(
            views: [
              MockCommunity.copyView(
                view,
                hints: [
                  ...view.hints,
                  CommunityHint.changeRejected(about: about, reason: reason),
                ],
              ),
            ],
          ),
        ),
        _page,
      );
      final notice = tester.widget<NoticeCard>(
        find.descendant(
          of: keyStarting('rejected.'),
          matching: find.byType(NoticeCard),
          matchRoot: true,
        ),
      );
      said.add(notice.title!);
      if (index < RejectReason.values.length) said.add(notice.text);
    }
    expect(
      said,
      hasLength(CommunityPart.values.length + RejectReason.values.length),
    );
  });

  pageGolden(
    'manage_closing',
    page: () => _page,
    core: () => signedIn(_closing()),
  );
  pageGolden(
    'manage_closing_page',
    page: () => const MutePage(communityId: hiking),
    core: () => signedIn(_closing()),
  );

  testWidgets('has only the end of a community that is being closed', (
    tester,
  ) async {
    final communities = _communities(role: CommunityRole.owner);
    await pumpPage(tester, signedIn(communities), _page);
    expect(key('manage.closing'), findsNothing);
    expect(key('manage.mute'), findsOneWidget);

    communities.inside.close(dissolvesAtMs: dissolution);
    await settle(tester);
    expect(
      find.descendant(
        of: key('manage.closing'),
        matching: find.textContaining('2026年7月8日 14:30 解散，在那之前可能撤销'),
      ),
      findsOneWidget,
    );
    expect(
      [
        for (final row in tester.widgetList<SectionRow>(
          find.byType(SectionRow),
        ))
          row.key,
      ],
      const [Key('manage.reports'), Key('manage.dissolve')],
    );
    await tapOn(tester, key('manage.reports'));
    expect(find.byType(ReceivedReportsPage), findsOneWidget);
    expect(key('admin.closing'), findsNothing);
    await goBack(tester);

    // Those who run it can no longer write to its members, but end it now.
    await tapOn(tester, key('manage.dissolve'));
    await tapOn(tester, key('dissolve.know'));
    await tapOn(tester, key('setting.dissolve'));
    expect(communities.state, isA<CommunityState_Dissolved>());
  });

  testWidgets('says on every page why nothing is managed any more', (
    tester,
  ) async {
    final community = _communities(role: CommunityRole.owner).inside.current;
    for (final page in [
      const ApplicationsPage(communityId: hiking),
      const InvitePage(communityId: hiking),
      const WaitingPage(communityId: hiking),
      const MutePage(communityId: hiking),
      const BansPage(communityId: hiking),
      const FileUsagePage(communityId: hiking),
      const EditChannelsPage(communityId: hiking),
      EditProfilePage(community: community),
      const JoinModePage(communityId: hiking),
      JoinQuestionPage(community: community),
      const RetentionPage(communityId: hiking),
      ListingPage(community: community),
      const TransferPage(communityId: hiking),
    ]) {
      final communities = _communities(role: CommunityRole.owner);
      await pumpPage(tester, signedIn(communities), page);
      expect(key('admin.closing'), findsNothing, reason: '$page');
      communities.inside.close(dissolvesAtMs: dissolution);
      await settle(tester);
      expect(
        find.descendant(
          of: key('admin.closing'),
          matching: find.textContaining('2026年7月8日 14:30 解散'),
        ),
        findsOneWidget,
        reason: '$page',
      );
      expect(find.byType(UsirButton), findsNothing, reason: '$page');
    }
  });

  testWidgets('is over for somebody who is no longer an admin', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.demoted();
    await settle(tester);
    expect(keyStarting('manage.'), findsNothing);
    expect(find.text('你现在不能管理这个社群'), findsOneWidget);
  });

  testWidgets('is nothing for other members', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities(role: CommunityRole.member)),
      const CommunityProfilePage(communityId: hiking),
    );
    expect(key('profile.manage'), findsNothing);
  });

  testWidgets('closes to what is left when the user is removed', (
    tester,
  ) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(keyStarting('manage.'), findsNothing);
    expect(find.text('你被移出了社群'), findsOneWidget);
  });

  testWidgets('shows how things stand on a phone that can only read', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(_communities(), phase: SessionPhase.readOnly),
      _page,
    );
    expect(_count(tester, 'manage.applications'), 1);
    expect(_count(tester, 'manage.waiting'), 1);
  });
}
