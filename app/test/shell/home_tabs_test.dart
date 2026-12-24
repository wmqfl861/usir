// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../features/communities/communities.dart' as communities;
import '../features/messages/pages.dart';
import '../support/page_goldens.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'tabs',
    opened: false,
    core: () => demoCore(hasNews: false),
    page: () => const HomeTabs(),
    act: (tester) => tester.tap(find.byKey(const Key('tab.me'))),
  );

  testWidgets('say how much waits on their pages', (tester) async {
    final chats = MockChatsApi(chats: [chatWith(unread: 2)]);
    final there = communities.TestCommunities(
      views: [communities.communityIn(const CommunityState.member())],
    );
    await pumpPage(
      tester,
      communities.signedIn(there, chats: chats),
      const HomeTabs(),
    );
    String label(String tab) => tester.getSemantics(key('tab.$tab')).label;
    Finder number(String tab, String text) =>
        find.descendant(of: key('tab.$tab'), matching: find.text(text));
    expect(number('messages', '2'), findsOneWidget);
    expect(label('messages'), contains('2 条未读'));
    expect(label('communities'), isNot(contains('未读')));

    // It is there on the other pages, too, and follows what comes and goes.
    await tapOn(tester, key('tab.me'));
    there.inside.current = communities.communityIn(
      const CommunityState.member(),
      unread: 120,
    );
    chats.updateChat(chatWith());
    await settle(tester);
    expect(number('communities', '99+'), findsOneWidget);
    expect(label('communities'), contains('120 条未读'));
    expect(label('messages'), isNot(contains('未读')));
  });

  testWidgets('say nothing for an account that can only be read', (
    tester,
  ) async {
    final there = communities.TestCommunities(
      views: [
        communities.communityIn(const CommunityState.member(), unread: 3),
      ],
    );
    await pumpPage(
      tester,
      communities.signedIn(
        there,
        phase: SessionPhase.readOnly,
        chats: MockChatsApi(chats: [chatWith(unread: 2)]),
      ),
      const HomeTabs(),
    );
    for (final tab in ['messages', 'communities']) {
      expect(
        tester.getSemantics(key('tab.$tab')).label,
        isNot(contains('未读')),
        reason: tab,
      );
    }
  });

  testWidgets('go on for a suspended account', (tester) async {
    final there = communities.TestCommunities(
      views: [
        communities.communityIn(const CommunityState.member(), unread: 3),
      ],
    );
    final core = communities.signedIn(
      there,
      chats: MockChatsApi(chats: [chatWith(unread: 2)]),
    )..phone.suspend(MockPhone.suspension());
    await pumpPage(tester, core, const HomeTabs());
    String label(String tab) => tester.getSemantics(key('tab.$tab')).label;
    expect(label('messages'), contains('2 条未读'));
    expect(label('communities'), contains('3 条未读'));

    // Not once somebody else has removed the phone.
    core.phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(label('messages'), isNot(contains('未读')));
    expect(label('communities'), isNot(contains('未读')));
  });
}
