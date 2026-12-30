// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/reports/operator_receipt_page.dart';
import 'package:usir_app/features/reports/operator_subject.dart';

import '../../support/clipboard.dart';
import '../../support/read_aloud.dart';
import '../messages/pages.dart' as chats;
import 'operators.dart';
import 'reports.dart';

const _number = '01JH3ZK8Q7W5N2V4B6X9C0D1E2';

/// Private chats of an account whose server cannot be reached.
class _Offline extends MockChatsApi {
  _Offline({super.chats}) : super(userId: me);

  @override
  Future<void> blockPeer({required String chatId}) async =>
      throw MockErrors.offline;
}

void main() {
  /// Shows what became of a report with messages of which each has one of
  /// [results].
  Future<void> open(
    WidgetTester tester, {
    MockUsirApp? core,
    OperatorSubject subject = const ReportedCommunity(communityId: hiking),
    List<EvidenceResult> results = const [],
  }) => pumpPage(
    tester,
    core ?? Reporting().core,
    OperatorReceiptPage(
      subject: subject,
      receipt: OperatorReceipt(
        reportId: _number,
        recipients: const [
          OperatorRecipient(
            kind: OperatorKind.ownServer,
            serverName: 'usir.test',
          ),
          OperatorRecipient(
            kind: OperatorKind.communityServer,
            serverName: elsewhere,
          ),
          // The user's server does not say where the directory is.
          OperatorRecipient(kind: OperatorKind.directory, serverName: ''),
        ],
        messages: [
          for (final (index, result) in results.indexed)
            EvidenceCheck(messageId: 'message-$index', result: result),
        ],
      ),
    ),
  );

  testWidgets('gives the number, and says where the outcome will be', (
    tester,
  ) async {
    final copied = watchClipboard(tester);
    await open(tester);
    expect(find.textContaining('以后在“我的”的“交给运营者的举报”里看'), findsOneWidget);
    await tapOn(tester, key('receipt.number'));
    expect(copied, [_number]);
  });

  testWidgets('says who has it', (tester) async {
    final semantics = tester.ensureSemantics();
    await open(tester);
    final read = readAloud(tester);
    expect(read, contains('你的服务器的运营者\nusir.test'));
    expect(read, contains('社群所在服务器的运营者\nother.test'));
    expect(read, contains('U社 的项目方'));
    expect(
      tester.widget<SectionRow>(key('receipt.to.directory')).subtitle,
      isNull,
    );
    // Without messages there is nothing to say about them.
    expect(find.text('附上的消息'), findsNothing);
    semantics.dispose();
  });

  testWidgets('says what the server found of the messages', (tester) async {
    await open(
      tester,
      results: const [
        EvidenceResult.verified,
        EvidenceResult.unverified,
        EvidenceResult.failed,
        EvidenceResult.verified,
        EvidenceResult.notFound,
        EvidenceResult.verified,
      ],
    );
    for (final text in ['3 条核对过了', '1 条没有通过核对', '1 条在服务器上已经没有了', '1 条没有办法核对']) {
      await tester.scrollUntilVisible(find.text(text), 100);
      expect(find.text(text), findsOneWidget);
    }
    // Only the phone has the last one: a picture in it stays there.
    expect(find.textContaining('图片、语音和文件只看得到文件名'), findsOneWidget);
  });

  testWidgets('leaves out what became of none of them', (tester) async {
    await open(tester, results: const [EvidenceResult.verified]);
    await tester.scrollUntilVisible(find.text('1 条核对过了'), 100);
    for (final result in EvidenceResult.values) {
      expect(
        key('receipt.${result.name}'),
        result == EvidenceResult.verified ? findsOneWidget : findsNothing,
      );
    }
  });

  testWidgets('offers to block whom the report is about', (tester) async {
    // Also when it was about a request that still waits.
    const state = ChatState.incoming;
    final core = withBen(state: state);
    await open(
      tester,
      core: core,
      subject: ReportedChat(chatWithBen(state: state)),
    );
    expect(find.text('举报不会让对方停下来'), findsOneWidget);
    await tapOn(tester, key('receipt.block'));
    // They have just reported it.
    expect(find.textContaining('先举报再拉黑'), findsNothing);
    await tapOn(tester, refuse);
    expect(core.chatsApi.blockedUserIds, isEmpty);

    await tapOn(tester, key('receipt.block'));
    await tapOn(tester, agree);
    expect(core.chatsApi.blockedUserIds, {benHere});
    expect(key('receipt.block'), findsNothing);
    expect(find.text('举报不会让对方停下来'), findsNothing);
    // The rest of the receipt stays.
    expect(find.text(_number), findsOneWidget);
  });

  testWidgets('says when blocking did not work', (tester) async {
    await open(
      tester,
      core: chats.signedIn(_Offline(chats: [chatWithBen()])),
      subject: ReportedChat(chatWithBen()),
    );
    await tapOn(tester, key('receipt.block'));
    await tapOn(tester, agree);
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(key('receipt.block'), findsOneWidget);
  });

  testWidgets('offers no blocking where there is nobody left to block', (
    tester,
  ) async {
    for (final (core, subject) in <(MockUsirApp, OperatorSubject)>[
      (Reporting().core, const ReportedCommunity(communityId: hiking)),
      // They are blocked already, or the chat has been deleted since.
      (withBen(blocked: true), ReportedChat(chatWithBen(blocked: true))),
      (
        chats.signedIn(MockChatsApi(userId: me)),
        ReportedChat(chatWithBen(state: ChatState.peerLeft)),
      ),
    ]) {
      await open(tester, core: core, subject: subject);
      expect(find.text(_number), findsOneWidget);
      expect(key('receipt.block'), findsNothing);
    }
  });
}
