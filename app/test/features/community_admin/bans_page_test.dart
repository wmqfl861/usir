// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/community_admin/bans_page.dart';

import 'people.dart';

const _page = BansPage(communityId: hiking);

/// [noor], who was banned by the admin Ada for a reason.
final _noor = BannedAccount(
  userId: noor,
  displayName: 'Noor',
  bannedAtMs: before(const Duration(days: 12)),
  reason: '反复发布广告。',
  bannedBy: '@uada:usir.test',
);

/// [songci], who was banned by the operator of the server.
final _songci = BannedAccount(
  userId: songci,
  bannedAtMs: before(const Duration(days: 40)),
);

TestCommunities _communities({
  CommunityRole role = CommunityRole.owner,
  List<BannedAccount>? banned,
}) => TestCommunities(
  views: [managed(role: role)],
  members: [
    memberIn('ada', 'Ada', role: CommunityRole.admin, viewer: role),
    memberIn('me', '小满', role: role, viewer: role),
  ],
  banned: banned ?? [_noor, _songci],
);

/// The card of one account.
Finder _in(String user, Finder what) =>
    find.descendant(of: key('kept.$user'), matching: what);

void main() {
  setUpGoldens();

  pageGolden('bans', page: () => _page, core: () => signedIn(_communities()));
  pageGolden(
    'bans_lifted',
    page: () => _page,
    core: () => signedIn(_communities()),
    act: (tester) => tapOn(tester, key('unban.$noor')),
  );
  pageGolden(
    'bans_none',
    page: () => _page,
    core: () => signedIn(_communities(banned: const [])),
  );

  testWidgets('shows who was banned, why and by whom', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        _communities(
          banned: [
            _noor,
            _songci,
            BannedAccount(
              userId: '@uold:usir.test',
              displayName: '老陈',
              bannedBy: '@ugone:usir.test',
            ),
          ],
        ),
      ),
      _page,
    );
    expect(_in(noor, find.text('Noor')), findsOneWidget);
    expect(_in(noor, find.text(noor)), findsOneWidget);
    expect(_in(noor, find.text('反复发布广告。')), findsOneWidget);
    expect(_in(noor, find.text('Ada')), findsOneWidget);
    expect(_in(songci, find.text('没有名字的账号')), findsOneWidget);
    expect(_in(songci, find.text('理由')), findsNothing);
    expect(_in(songci, find.text('由服务器运营者执行')), findsOneWidget);
    // Somebody who is no longer in the community has no name there.
    await tester.scrollUntilVisible(key('unban.@uold:usir.test'), 100);
    expect(find.text('@ugone:usir.test'), findsOneWidget);
  });

  testWidgets('lifts a ban', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('unban.$noor'));
    expect(communities.inside.bannedList, [_songci]);
    // The card stays where it was, and says so.
    expect(_in(noor, find.text('已经解除拉黑。')), findsOneWidget);
    expect(key('unban.$noor'), findsNothing);

    // Banned again, by whomever.
    await communities.inside.ban(userId: noor);
    await settle(tester);
    expect(key('unban.$noor'), findsOneWidget);
  });

  testWidgets('says why it did not work, on the account that it is about', (
    tester,
  ) async {
    final communities = _communities()..inside.changeError = offline;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('unban.$songci'));
    expect(_in(songci, find.textContaining('连不上服务器')), findsOneWidget);
    expect(_in(noor, find.textContaining('连不上服务器')), findsNothing);
    communities.inside.changeError = null;
    await tapOn(tester, key('unban.$songci'));
    expect(_in(songci, find.text('已经解除拉黑。')), findsOneWidget);
  });

  testWidgets('says that somebody else lifted the ban', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    await communities.inside.unban(userId: noor);
    await settle(tester);
    expect(_in(noor, find.textContaining('别的管理员')), findsOneWidget);
    expect(key('unban.$noor'), findsNothing);
  });

  testWidgets('is over for somebody who is no longer an admin', (tester) async {
    final communities = _communities(role: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.demoted();
    await settle(tester);
    expect(keyStarting('kept.'), findsNothing);
    expect(find.text('你现在不能管理这个社群'), findsOneWidget);
  });

  testWidgets('changes nothing while the account is read only', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities(), phase: SessionPhase.readOnly),
      _page,
    );
    expect(
      tester
          .widgetList<UsirButton>(keyStarting('unban.'))
          .every((button) => button.onPressed == null),
      isTrue,
    );
  });
}
