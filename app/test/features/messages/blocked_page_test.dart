// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/messages/blocked_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = BlockedPage();

/// Two accounts with a name, one through a member list, and one without.
MockChatsApi _blocks() => MockChatsApi(
  chats: [
    chatWith(id: 'ben', name: 'Ben', user: ben, blocked: true),
    chatWith(blocked: true),
    chatWith(id: 'nameless', name: null, user: '@uc:usir.test', blocked: true),
    chatWith(id: 'member', name: 'Dana', user: null, blocked: true),
  ],
  peers: {'member': '@ud:usir.test'},
);

/// Private chats whose blocks cannot be lifted now.
class _Offline extends MockChatsApi {
  _Offline() : super(chats: [chatWith(blocked: true)]);

  UsirError? error = MockErrors.offline;

  @override
  Future<void> unblockAccount({required String blockId}) => switch (error) {
    final error? => Future.error(error),
    null => super.unblockAccount(blockId: blockId),
  };
}

void main() {
  setUpGoldens();

  pageGolden('blocked', page: () => _page, core: () => signedIn(_blocks()));

  pageGolden(
    'blocked_error',
    page: () => _page,
    core: () => signedIn(_Offline()),
    act: (tester) => tapOn(tester, keyStarting('unblock.')),
  );

  pageGolden('blocked_empty', page: () => _page);

  pageGolden(
    'blocked_loading',
    page: () => _page,
    core: () => signedIn(SilentChats()),
  );

  testWidgets('sorts the names and unblocks one', (tester) async {
    final chats = _blocks();
    await pumpPage(tester, signedIn(chats), _page);
    final top = [
      for (final name in ['@uc:usir.test', 'Ada', 'Ben', 'Dana'])
        tester.getTopLeft(find.text(name)).dy,
    ];
    expect(top, [...top]..sort());
    // The account of the one from a member list stays hidden.
    expect(find.text('@ud:usir.test'), findsNothing);

    await tapOn(
      tester,
      find.descendant(
        of: find.ancestor(
          of: find.text('Ada'),
          matching: keyStarting('blocked.'),
        ),
        matching: keyStarting('unblock.'),
      ),
    );
    expect(chats.blockedUserIds, isNot(contains(ada)));
    expect(find.text('Ada'), findsNothing);
    expect(find.text('Ben'), findsOneWidget);
    expect(find.text('已取消拉黑'), findsOneWidget);
  });

  testWidgets('keeps the account when unblocking fails', (tester) async {
    final chats = _Offline();
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, keyStarting('unblock.'));
    expect(find.text('Ada'), findsOneWidget);
    expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);

    chats.error = null;
    await tapOn(tester, keyStarting('unblock.'));
    expect(find.text('没有拉黑任何人'), findsOneWidget);
  });
}
