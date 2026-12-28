// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/community_admin/closing_page.dart';
import 'package:usir_app/features/community_admin/dissolve_page.dart';
import 'package:usir_app/features/community_admin/manage_page.dart';
import 'package:usir_app/features/community_admin/transfer_page.dart';

import 'people.dart';

const _transfer = TransferPage(communityId: hiking);
const _dissolve = DissolvePage(communityId: hiking);

/// [hiking], which belongs to the user, with an admin and two members, one
/// of whom is on another server.
TestCommunities _owned({bool alone = false}) => TestCommunities(
  views: [managed(server: 'usir.test', role: CommunityRole.owner)],
  members: [
    memberIn(
      'me',
      '小满',
      role: CommunityRole.owner,
      viewer: CommunityRole.owner,
    ),
    if (!alone) ...[
      memberIn(
        'ada',
        'Ada',
        role: CommunityRole.admin,
        viewer: CommunityRole.owner,
      ),
      memberIn('noor', 'Noor', viewer: CommunityRole.owner),
    ],
    memberIn('songci', '宋词', far: true, viewer: CommunityRole.owner),
  ],
);

final _handOver = key('setting.transfer');
final _over = key('setting.dissolve');
final _know = key('dissolve.know');

void main() {
  setUpGoldens();

  pageGolden('transfer', page: () => _transfer, core: () => signedIn(_owned()));
  pageGolden(
    'transfer_none',
    page: () => _transfer,
    core: () => signedIn(_owned(alone: true)),
  );
  pageGolden(
    'transfer_to',
    page: () => TransferToPage(
      communityId: hiking,
      member: memberIn('noor', 'Noor', viewer: CommunityRole.owner),
    ),
    core: () => signedIn(_owned()),
  );
  pageGolden('dissolve', page: () => _dissolve, core: () => signedIn(_owned()));
  pageGolden(
    'dissolve_closing',
    page: () => _dissolve,
    core: () => signedIn(_owned()..inside.close(dissolvesAtMs: dissolution)),
  );

  group('handing a community over', () {
    testWidgets('works for members on the same server only', (tester) async {
      await pumpPage(tester, signedIn(_owned()), _transfer);
      expect(keyStarting('transfer.'), findsNWidgets(2));
      expect(key('transfer.ada'), findsOneWidget);
      expect(key('transfer.noor'), findsOneWidget);
      expect(find.textContaining('账号也在 usir.test 的成员'), findsOneWidget);
      // By account, too: two people can have the same name.
      await typeInto(tester, key('members.find'), '@unoor');
      expect(keyStarting('transfer.'), findsOneWidget);
      await typeInto(tester, key('members.find'), '宋词');
      expect(keyStarting('transfer.'), findsNothing);
      expect(find.text('没有找到'), findsOneWidget);
    });

    testWidgets('says what comes of it, and leaves nothing to manage', (
      tester,
    ) async {
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        const CommunityProfilePage(communityId: hiking),
      );
      await tapOn(tester, key('profile.manage'));
      await tapOn(tester, key('manage.transfer'));
      await tapOn(tester, key('transfer.noor'));
      expect(find.text('转让给“Noor”？'), findsOneWidget);
      expect(find.text(noor), findsOneWidget);
      expect(find.textContaining('只有新群主能再转让给你'), findsOneWidget);
      await tapOn(tester, _handOver);
      expect(communities.inside.changes, const [
        CommunityChange.transferTo(userId: noor),
      ]);
      expect(find.text('“Noor”现在是群主'), findsOneWidget);
      expect(find.byType(TransferPage), findsNothing);
      expect(find.byType(ManagePage), findsNothing);
      expect(find.byType(CommunityProfilePage), findsOneWidget);
      expect(key('profile.manage'), findsNothing);
    });

    testWidgets('changes nothing when it does not go through', (tester) async {
      final communities = _owned();
      communities.inside.changeError = offline;
      await pumpPage(tester, signedIn(communities), _transfer);
      await tapOn(tester, key('transfer.noor'));
      await tapOn(tester, _handOver);
      expect(find.byType(TransferToPage), findsOneWidget);
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      expect(communities.inside.current.role, CommunityRole.owner);
      await goBack(tester);
      expect(key('transfer.noor'), findsOneWidget);
    });

    testWidgets('is over once the server confirms it late', (tester) async {
      final communities = _owned();
      communities.inside.confirmsChanges = false;
      await pumpPage(tester, signedIn(communities), _transfer);
      await tapOn(tester, key('transfer.noor'));
      await tapOn(tester, _handOver);
      expect(find.textContaining('它还没有确认'), findsOneWidget);
      communities.inside.applyUnconfirmed();
      await settle(tester);
      expect(_handOver, findsNothing);
      expect(find.text('你现在不能管理这个社群'), findsOneWidget);
    });

    testWidgets('waits while the account is read only', (tester) async {
      await pumpPage(
        tester,
        signedIn(_owned(), phase: SessionPhase.readOnly),
        _transfer,
      );
      await tapOn(tester, key('transfer.noor'));
      expect(canTap(tester, _handOver), isFalse);
    });

    testWidgets('has nobody when there is nobody on the same server', (
      tester,
    ) async {
      await pumpPage(tester, signedIn(_owned(alone: true)), _transfer);
      expect(find.text('没有可以转让的成员'), findsOneWidget);
      expect(key('members.find'), findsNothing);
    });
  });

  group('dissolving a community', () {
    testWidgets('takes a tick first', (tester) async {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _dissolve);
      expect(canTap(tester, _over), isFalse);
      await tapOn(tester, _know);
      expect(canTap(tester, _over), isTrue);
      await tapOn(tester, _know);
      expect(canTap(tester, _over), isFalse);
      await tapOn(tester, _know);
      await tapOn(tester, _over);
      expect(communities.inside.changes, const [CommunityChange.dissolve()]);
      expect(belowPage, findsOneWidget);
      expect(find.text('社群已经解散'), findsOneWidget);
    });

    testWidgets('leads back to the community, which says that it is over', (
      tester,
    ) async {
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        const CommunityPage(communityId: hiking),
      );
      await tapOn(tester, key('channels.profile'));
      await tapOn(tester, key('profile.manage'));
      await tapOn(tester, key('manage.dissolve'));
      await tapOn(tester, _know);
      await tapOn(tester, _over);
      expect(find.byType(DissolvePage), findsNothing);
      expect(find.byType(ManagePage), findsNothing);
      expect(find.byType(CommunityProfilePage), findsNothing);
      expect(find.textContaining('频道都已经关闭'), findsOneWidget);
    });

    testWidgets('stays on the page when it does not go through', (
      tester,
    ) async {
      final communities = _owned();
      communities.inside.changeError = offline;
      await pumpPage(tester, signedIn(communities), _dissolve);
      await tapOn(tester, _know);
      await tapOn(tester, _over);
      expect(find.byType(DissolvePage), findsOneWidget);
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      expect(communities.state, const CommunityState.member());
    });

    testWidgets('waits while the account is read only', (tester) async {
      await pumpPage(
        tester,
        signedIn(_owned(), phase: SessionPhase.readOnly),
        _dissolve,
      );
      await tapOn(tester, _know);
      expect(canTap(tester, _over), isFalse);
    });

    testWidgets('warns whoever wants to appeal against the closing', (
      tester,
    ) async {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _dissolve);
      final closing = key('dissolve.closing');
      expect(closing, findsNothing);

      communities.inside.close(dissolvesAtMs: dissolution);
      await settle(tester);
      expect(
        tester.widget<NoticeCard>(closing).text,
        '想申诉的话，先不要自己解散：解散以后，申诉成功也恢复不了。',
      );
      await tapOn(tester, key('dissolve.why'));
      expect(find.byType(ClosingPage), findsOneWidget);
      await goBack(tester);
      // The owner may still end it now.
      await tapOn(tester, _know);
      expect(canTap(tester, _over), isTrue);
    });

    testWidgets('is nothing for somebody who is no longer the owner', (
      tester,
    ) async {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _dissolve);
      communities.inside.demoted();
      await settle(tester);
      expect(_over, findsNothing);
      expect(find.text('你现在不能管理这个社群'), findsOneWidget);
    });
  });
}
