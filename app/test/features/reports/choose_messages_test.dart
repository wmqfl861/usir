// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/features/reports/choose_messages_page.dart';
import 'package:usir_app/features/reports/operator_report_page.dart';
import 'package:usir_app/features/reports/operator_subject.dart';

import '../../support/read_aloud.dart';
import '../conversation/conversations.dart' as talk;
import 'operators.dart';
import 'reports.dart';

/// 小本's message in 综合聊天 and his file in 群文件.
const _said = (channel: 'general', messageId: 'said');
const _uploaded = (channel: 'files', messageId: 'uploaded');

void main() {
  /// Opens the page about [now]'s community.
  Future<EvidenceChoice> open(
    WidgetTester tester,
    Reporting now, [
    List<Evidence> messages = const [],
  ]) async {
    final choice = EvidenceChoice(messages);
    addTearDown(choice.dispose);
    await pumpPage(
      tester,
      now.core,
      ChooseMessagesPage(
        subject: ReportedCommunity.of(now.community.current),
        choice: choice,
      ),
    );
    return choice;
  }

  /// The messages of the page with a sign before them.
  List<String> offered(WidgetTester tester) => [
    for (final element in keyStarting('choose.').evaluate())
      if (element.widget.key case ValueKey<String>(:final value)
          when value != 'choose.done')
        value.substring('choose.'.length),
  ];

  /// Whether the sign before the message [id] says that it is picked.
  bool picked(WidgetTester tester, String id) => find
      .descendant(
        of: key('choose.$id'),
        matching: find.byIcon(Icons.check_circle),
      )
      .evaluate()
      .isNotEmpty;

  testWidgets('a tap picks a message, another takes it out again', (
    tester,
  ) async {
    final choice = await open(tester, Reporting());
    expect(find.text('点一条消息就选上，最多 20 条。自己发的不能选。'), findsOneWidget);
    expect(picked(tester, 'said'), isFalse);

    await tapOn(tester, key('choose.said'));
    expect(picked(tester, 'said'), isTrue);
    expect(picked(tester, 'asked'), isFalse);
    expect(choice.messages, const [_said]);
    expect(find.text('选了 1 条，最多 20 条'), findsOneWidget);
    await tapOn(tester, key('choose.asked'));
    expect(choice.count, 2);

    await tapOn(tester, key('choose.said'));
    expect(picked(tester, 'said'), isFalse);
    expect(choice.messages, const [(channel: 'general', messageId: 'asked')]);
    await tapOn(tester, key('choose.done'));
    expect(belowPage, findsOneWidget);
  });

  testWidgets('what is picked goes with the report, whichever way the user '
      'leaves', (tester) async {
    final now = Reporting();
    await pumpPage(
      tester,
      now.core,
      OperatorReportPage(subject: ReportedCommunity.of(now.community.current)),
    );
    await tapOn(tester, key('report.reason.scam'));
    await tapOn(tester, key('report.messages'));
    await tapOn(tester, key('choose.said'));
    await goBack(tester);
    expect(find.text('1 条'), findsOneWidget);
    await tapOn(tester, key('report.messages'));
    expect(picked(tester, 'said'), isTrue);
    await tapOn(tester, key('choose.asked'));
    await tapOn(tester, key('choose.done'));
    expect(find.text('2 条'), findsOneWidget);
  });

  testWidgets('offers what others sent, also when nobody vouches for it', (
    tester,
  ) async {
    await open(tester, Reporting());
    expect(offered(tester), unorderedEquals(['asked', 'said', 'unvouched']));
  });

  testWidgets('offers nothing of the user’s own', (tester) async {
    final core = withBen();
    // Nor when the core library sees nothing wrong with it.
    core.chatsApi.conversations['chat']!.receive(
      talk.outgoing('own', '再说一遍，请不要再找我。', actions: [MessageAction.report]),
    );
    final choice = EvidenceChoice();
    addTearDown(choice.dispose);
    await pumpPage(
      tester,
      core,
      ChooseMessagesPage(subject: ReportedChat(chatWithBen()), choice: choice),
    );
    expect(offered(tester), unorderedEquals(['first', 'threat', 'again']));
    for (final id in ['answer', 'own']) {
      await tester.tap(talk.bubble(id), warnIfMissed: false);
      await settle(tester);
    }
    expect(choice.count, 0);
    await tapOn(tester, key('choose.threat'));
    expect(choice.messages, const [(channel: null, messageId: 'threat')]);
  });

  testWidgets('does nothing else with a message, wherever the user taps it', (
    tester,
  ) async {
    final now = Reporting();
    now.general.receive(
      talk.incoming(
        'picture',
        '',
        sender: talk.ben,
        content: imageOf('收款码.jpg'),
      ),
    );
    final choice = await open(tester, now);
    // The field for writing is not there, and neither are the menus.
    expect(find.byType(TextField), findsNothing);
    await tester.longPress(key('choose.said'));
    await settle(tester);
    expect(find.text('转发'), findsNothing);

    // The picture itself, and not only the sign before it.
    await tester.tapAt(tester.getCenter(talk.bubble('picture')));
    await settle(tester);
    expect(find.byType(ChooseMessagesPage), findsOneWidget);
    expect(picked(tester, 'picture'), isTrue);
    expect(choice.has((channel: 'general', messageId: 'picture')), isTrue);
  });

  testWidgets('goes from channel to channel, the group files included', (
    tester,
  ) async {
    final choice = await open(tester, Reporting());
    await tapOn(tester, key('choose.said'));
    await tapOn(tester, key('channel.files'));
    expect(offered(tester), ['uploaded']);
    await tapOn(tester, key('choose.uploaded'));
    expect(find.text('选了 2 条，最多 20 条'), findsOneWidget);
    await tapOn(tester, key('channel.general'));
    expect(picked(tester, 'said'), isTrue);
    expect(choice.messages, const [_said, _uploaded]);
  });

  testWidgets('opens where the first message is that they picked', (
    tester,
  ) async {
    final now = Reporting();
    now.community.channels['general'] = MockConversation(
      'room-general',
      items: talk.chatter(60),
    );
    await open(tester, now, const [
      (channel: 'general', messageId: '5'),
      _uploaded,
    ]);
    // Far above the end, where a conversation opens otherwise.
    expect(offered(tester), contains('5'));
    expect(offered(tester), isNot(contains('60')));

    // Another channel than the one that shows first otherwise.
    await open(tester, now, const [
      _uploaded,
      (channel: 'general', messageId: '5'),
    ]);
    expect(offered(tester), ['uploaded']);
  });

  testWidgets('takes up to 20', (tester) async {
    final now = Reporting();
    final before = [
      for (var i = 0; i < EvidenceChoice.max; i++)
        (channel: 'news', messageId: 'news-$i'),
    ];
    final choice = await open(tester, now, before);
    await tapOn(tester, key('channel.general'));
    await tapOn(tester, key('choose.said'));
    expect(find.text('最多选 20 条'), findsOneWidget);
    expect(picked(tester, 'said'), isFalse);
    expect(choice.messages, before);
    // One less makes room for another.
    choice.toggle(before.first);
    await tester.pump();
    await tapOn(tester, key('choose.said'));
    expect(picked(tester, 'said'), isTrue);
  });

  testWidgets('says of every message who sent it, what it says, when that '
      'was, and whether it is picked', (tester) async {
    final semantics = tester.ensureSemantics();
    await open(tester, Reporting());
    const label = '小本\n低价出全套登山装备，先付款再发货，加我私聊。\n14:10';
    Matcher said({required bool picked}) => isSemantics(
      label: label,
      hasCheckedState: true,
      isChecked: picked,
      hasTapAction: true,
      hasLongPressAction: false,
    );
    expect(
      tester.getSemantics(key('choose.said')),
      said(picked: false),
      reason: '${readAloud(tester)}',
    );
    await tapOn(tester, key('choose.said'));
    expect(tester.getSemantics(key('choose.said')), said(picked: true));
    semantics.dispose();
  });

  testWidgets('shows what this phone kept of a community that the user has '
      'left', (tester) async {
    final now = Reporting();
    now.community.out(const CommunityState.left());
    final choice = await open(tester, now);
    await tapOn(tester, key('choose.said'));
    expect(choice.messages, const [_said]);
  });

  testWidgets('says when a message is gone that was picked, and shows the '
      'others', (tester) async {
    final now = Reporting();
    await open(tester, now, const [(channel: 'general', messageId: 'gone')]);
    expect(find.text('找不到这条消息了'), findsOneWidget);
    expect(offered(tester), contains('said'));
  });

  testWidgets('says when there is nothing on this phone', (tester) async {
    final view = communityIn(
      const CommunityState.member(),
      channels: [channelIn('general', '综合聊天', created: false)],
    );
    final core = signedIn(TestCommunities(views: [view]));
    final choice = EvidenceChoice();
    addTearDown(choice.dispose);
    await pumpPage(
      tester,
      core,
      ChooseMessagesPage(subject: ReportedCommunity.of(view), choice: choice),
    );
    expect(find.text('这台手机上没有这个社群的消息'), findsOneWidget);
    expect(offered(tester), isEmpty);
  });
}
