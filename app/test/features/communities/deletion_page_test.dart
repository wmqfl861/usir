// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/communities/deletion_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/fake_system.dart';
import '../conversation/conversations.dart' as talk;
import 'communities.dart';

const _official = UsirConstants.officialServerName;

/// What an operator may write, with a line break.
const _words = '群里有人报案，这个二维码收了押金就不见了。\n想申诉的话，说明你和收款的人是什么关系。';

/// A message that the user sent an hour before the pictures.
const _sent = 'sent';

/// A channel of [hiking] in which the operator of its server has just deleted
/// a message of the user.
MockConversation _channel({
  bool encrypted = false,
  bool told = true,
  ReportReason? reason,
  String? message,
}) =>
    MockConversation(
      'room-general',
      items: [
        talk.item(talk.outgoing(_sent, '扫码付定金', ago: const Duration(hours: 1))),
      ],
      clock: () => before(Duration.zero),
    )..deleteByOperator(
      _sent,
      encrypted: encrypted,
      told: told,
      reason: reason,
      message: message,
    );

DeletionPage _page(MockConversation channel) => DeletionPage(
  communityId: hiking,
  conversation: channel,
  message: channel.message(_sent)!,
);

/// The account of the user, who is in [hiking] on [server].
MockUsirApp _core({
  String server = _official,
  CommunityState state = const CommunityState.member(),
}) => signedIn(
  TestCommunities(
    views: [
      communityIn(
        state,
        server: server,
        wasIn: state is! CommunityState_Member,
      ),
    ],
  ),
);

final _appeal = key('deletion.appeal');
final _how = key('deletion.how');
final _said = key('why.words');

/// The row with [title], and what it says.
Finder _row(String title, String text) => find.byWidgetPredicate(
  (widget) =>
      widget is SectionRow && widget.title == title && widget.subtitle == text,
);

void main() {
  setUpGoldens();

  pageGolden(
    'deleted',
    size: Size(phone.width, 1000),
    page: () => _page(_channel(reason: ReportReason.scam, message: _words)),
    core: _core,
  );
  pageGolden(
    'deleted_elsewhere',
    page: () => _page(_channel(encrypted: true, told: false)),
    core: () => _core(server: elsewhere),
  );

  testWidgets('says when, which rule, and what the operator wrote', (
    tester,
  ) async {
    final channel = _channel(reason: ReportReason.scam, message: _words);
    await pumpPage(tester, _core(), _page(channel));
    expect(
      find.textContaining('你 2026年7月1日 13:30 在这个社群里发的那一条，被 $_official 的运营者删除了'),
      findsOneWidget,
    );
    expect(_row('删除的时间', '2026年7月1日 14:30'), findsOneWidget);
    expect(_row('理由', '诈骗'), findsOneWidget);
    // Their words are by themselves, below a title that says whose they are
    // and what no operator needs, and nothing in them can be tapped.
    final note = find.descendant(of: _said, matching: find.byType(NoticeCard));
    final card = tester.widget<NoticeCard>(note);
    expect((card.title, card.text), ('运营者写给你的话', _words));
    expect(find.byType(OperatorNeeds), findsOneWidget);
    await tester.tap(find.text(_words));
    await settle(tester);
    expect(systemOf(tester).opened, isEmpty);
  });

  testWidgets('says that phones keep what is encrypted', (tester) async {
    await pumpPage(tester, _core(), _page(_channel(encrypted: true)));
    expect(find.textContaining('从服务器上删除了'), findsOneWidget);
    expect(find.textContaining('已经收到它的手机上还留着'), findsOneWidget);
    // The operator deleted it and said nothing about it.
    expect(_row('理由', '运营者没有写明，可以去问。'), findsOneWidget);
    expect(_said, findsNothing);
  });

  testWidgets('names the server to ask when the own one knows nothing', (
    tester,
  ) async {
    final channel = _channel(told: false);
    await pumpPage(tester, _core(server: elsewhere), _page(channel));
    expect(_row('理由', '问不到理由。可以去问 $elsewhere 的运营者。'), findsOneWidget);
    expect(find.text('删除的时间'), findsNothing);
    expect(
      tester.widget<NoticeCard>(_appeal).text,
      contains('可以去找 $elsewhere 的运营者'),
    );
    expect(_how, findsNothing);
  });

  testWidgets('says how to appeal to the official server', (tester) async {
    await pumpPage(tester, _core(), _page(_channel()));
    await tester.scrollUntilVisible(_how, 100);
    expect(tester.widget<NoticeCard>(_appeal).text, contains('删掉的恢复不了'));
    await tapOn(tester, _how);
    expect(systemOf(tester).opened, [
      'https://${UsirConstants.websiteDomain}/appeals',
    ]);
  });

  testWidgets('says how to reach the operator of the own server', (
    tester,
  ) async {
    for (final words in [null, _words]) {
      final core = _core(server: here);
      core.phone.servers[here]!.update(contact: hereContact);
      await pumpPage(tester, core, _page(_channel(message: words)));
      await tester.scrollUntilVisible(find.text('help@usir.test'), 100);
      expect(find.text('怎样找到 $here 的运营者'), findsOneWidget);
      // What no operator needs stands there once, wherever that is.
      final needs = find.textContaining('运营者用不着', skipOffstage: false);
      expect(needs, findsOneWidget, reason: '$words');
    }

    // That of the official one is on the website, and the phone asks no
    // other server.
    for (final server in [_official, elsewhere]) {
      await pumpPage(tester, _core(server: server), _page(_channel()));
      await tester.scrollUntilVisible(_appeal, 100);
      expect(find.byType(OperatorContactSection), findsNothing, reason: server);
    }
  });

  testWidgets('asks again when the server did not answer', (tester) async {
    final channel = _channel(reason: ReportReason.spam);
    final answer = Completer<void>();
    channel
      ..fetch = (() => answer.future)
      ..deletionError = offline;
    await pumpPage(tester, _core(), _page(channel));
    expect(find.byType(ProgressLine), findsOneWidget);
    answer.complete();
    await settle(tester);
    // How to appeal does not wait for that.
    expect(_appeal, findsOneWidget);
    channel.deletionError = null;
    await tapOn(tester, key('why.retry'));
    expect(_row('理由', '垃圾广告、刷屏'), findsOneWidget);
  });

  testWidgets('answers somebody who is not in the community any more', (
    tester,
  ) async {
    final core = _core(state: const CommunityState.removed(byOperator: false));
    await pumpPage(tester, core, _page(_channel(reason: ReportReason.scam)));
    expect(_row('理由', '诈骗'), findsOneWidget);
  });
}
