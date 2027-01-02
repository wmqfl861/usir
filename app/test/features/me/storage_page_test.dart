// SPDX-License-Identifier: AGPL-3.0-only

// What takes up space on the phone, and clearing pictures and files.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/me/clear_files_page.dart';
import 'package:usir_app/features/me/storage_page.dart';
import 'package:usir_app/shell/connection_watch.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

const _mib = 1024 * 1024;

/// The chats of the demo data with something to clear, by their ids.
const _channel = 'demo-channel-hiking-photos';
const _yuan = 'demo-chat-yuan';

/// Counting fails until the test says otherwise.
class _Busy extends MockSettingsApi {
  _Busy() : super(storage: demoSettingsApi().storage);

  bool isBusy = true;

  @override
  Future<StorageUse> storageUse() async =>
      isBusy ? throw MockErrors.archiveBusy : storage;
}

Future<void> _start(WidgetTester tester, MockUsirApp core) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          key: UniqueKey(),
          core: core,
          system: FakeSystem(core),
          locale: const Locale('zh'),
          home: const StoragePage(),
        ),
      );
      await settle(tester);
    });

/// The chats that still have something, by their ids.
List<String> _left(MockUsirApp core) => [
  for (final conversation in core.settingsApi.storage.conversations)
    conversation.conversationId,
];

ConversationStorage _of(MockUsirApp core, String id) => core
    .settingsApi
    .storage
    .conversations
    .firstWhere((conversation) => conversation.conversationId == id);

void _report(MockUsirApp core, int done) =>
    core.settingsApi.clearings.last.report(
      TaskProgress(
        done: BigInt.from(done),
        total: BigInt.from(340),
        stage: 'files',
      ),
    );

final _clearPage = find.byType(ClearFilesPage);
final _go = key('clear.go');

void main() {
  setUpGoldens();

  pageGolden('storage', core: demoCore, page: () => const StoragePage());

  pageGolden(
    'storage_full',
    core: () => demoCore()..connectionNow.value = Connection.storageFull,
    page: () => const StoragePage(),
    act: (tester) => tester.pump(ConnectionWatch.patience),
  );

  pageGolden(
    'storage_none',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const StoragePage(),
  );

  pageGolden(
    'clear_files',
    core: demoCore,
    page: () => ClearFilesPage(
      conversations: demoSettingsApi().storage.conversations.sublist(1, 2),
    ),
  );

  pageGolden(
    'clear_files_sure',
    core: demoCore,
    page: () =>
        ClearFilesPage(conversations: demoSettingsApi().storage.conversations),
    act: (tester) => tapOn(tester, _go),
  );

  pageGolden(
    'clear_files_logged_out',
    core: () => demoCore()..phone.endSession(SessionReason.loggedOut),
    page: () =>
        ClearFilesPage(conversations: demoSettingsApi().storage.conversations),
    act: (tester) => tapOn(tester, _go),
  );

  late MockUsirApp clearing;
  pageGolden(
    'clear_files_running',
    core: () => clearing = demoCore()..settingsApi.holdTasks = true,
    page: () =>
        ClearFilesPage(conversations: demoSettingsApi().storage.conversations),
    act: (tester) async {
      await tapOn(tester, _go);
      await tapOn(tester, agree);
      _report(clearing, 120);
    },
  );

  testWidgets('lists the chats and what they take up', (tester) async {
    await _start(tester, demoCore());
    // Messages, everything else, and what comes back by itself.
    expect(find.text('86 MB'), findsOneWidget);
    expect(find.text('1.8 GB'), findsNWidgets(2));
    expect(find.text('57 MB'), findsOneWidget);
    expect(find.text('照片'), findsOneWidget);
    expect(find.text(DemoCommunity.hiking.title), findsOneWidget);
    expect(find.text('没有名字的账号'), findsOneWidget);
  });

  testWidgets('clears one chat after a question', (tester) async {
    final core = demoCore();
    await _start(tester, core);
    await tapOn(tester, key('storage.$_yuan'));
    expect(find.text('清理 360 MB'), findsOneWidget);
    expect(find.textContaining('消息都还在'), findsOneWidget);

    await tapOn(tester, _go);
    // Some of it cannot be fetched again.
    expect(find.textContaining('清理以后就没有了'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(core.settingsApi.clearings, isEmpty);

    await tapOn(tester, _go);
    await tapOn(tester, agree);
    expect(_clearPage, findsNothing);
    expect(find.text('清理好了'), findsOneWidget);
    expect(_left(core), isNot(contains(_yuan)));
    expect(_left(core), hasLength(3));
    expect(key('storage.$_yuan'), findsNothing);
    expect(core.settingsApi.storage.messagesBytes, 86 * _mib);
  });

  testWidgets('says what a phone cannot fetch again', (tester) async {
    const server = '以后点开可以再取';
    const login = '要重新登录才能再取';
    const nothing = '再也取不回来';
    for (final (reason, expected) in [
      (null, server),
      // Its login goes on.
      (SessionReason.accountSuspended, server),
      (SessionReason.loggedOut, login),
      (SessionReason.logInAgain, login),
      (SessionReason.deviceGone, login),
      (SessionReason.accountStopped, login),
      (SessionReason.takeoverEnded, login),
      (SessionReason.accountGone, nothing),
      (SessionReason.accountDeleted, nothing),
    ]) {
      final core = demoCore();
      if (reason != null) core.phone.endSession(reason);
      await _start(tester, core);
      final isLoggedIn = expected == server;
      expect(
        find.textContaining(isLoggedIn ? '要用时会再取' : '登录以后才会再取'),
        findsOneWidget,
        reason: '$reason',
      );
      await tapOn(tester, key('storage.$_yuan'));
      await tapOn(tester, _go);
      for (final text in [server, login, nothing]) {
        expect(
          find.textContaining(text),
          text == expected ? findsOneWidget : findsNothing,
          reason: '$reason',
        );
      }
      await tapOn(tester, agree);
      expect(_left(core), isNot(contains(_yuan)), reason: '$reason');
    }
  });

  testWidgets('only the kind that the user picks goes', (tester) async {
    final core = demoCore();
    await _start(tester, core);
    await tapOn(tester, key('storage.$_yuan'));
    await tapOn(tester, key('clear.files'));
    expect(find.text('清理 312 MB'), findsOneWidget);
    await tapOn(tester, key('clear.pictures'));
    expect(canTap(tester, _go), isFalse);

    await tapOn(tester, key('clear.pictures'));
    await tapOn(tester, _go);
    await tapOn(tester, agree);
    expect(_of(core, _yuan).picturesBytes, 0);
    expect(_of(core, _yuan).filesBytes, 48 * _mib);
    expect(
      find.descendant(of: key('storage.$_yuan'), matching: find.text('48 MB')),
      findsOneWidget,
    );
  });

  testWidgets('a chat without files asks only about pictures', (tester) async {
    await _start(tester, demoCore());
    await tapOn(tester, key('storage.$_channel'));
    expect(key('clear.pictures'), findsOneWidget);
    expect(key('clear.files'), findsNothing);
  });

  testWidgets('clears all chats at once', (tester) async {
    final core = demoCore();
    await _start(tester, core);
    await tapOn(tester, key('storage.all'));
    await tapOn(tester, _go);
    await tapOn(tester, agree);
    expect(_left(core), isEmpty);
    expect(find.text('哪个聊天里都没有图片、视频和文件。'), findsOneWidget);
    expect(key('storage.all'), findsNothing);
  });

  testWidgets('says how far it is, and stops when the user says so', (
    tester,
  ) async {
    final core = demoCore()..settingsApi.holdTasks = true;
    await _start(tester, core);
    await tapOn(tester, key('storage.all'));
    await tapOn(tester, _go);
    await tapOn(tester, agree);
    expect(find.text('正在清理'), findsOneWidget);
    _report(core, 12);
    await tester.pump();
    expect(find.text('12 / 340 个文件'), findsOneWidget);
    expect(
      tester.widget<ProgressLine>(find.byType(ProgressLine)).value,
      closeTo(12 / 340, 0.001),
    );

    // Nobody leaves by accident, and nothing changes meanwhile.
    await goBack(tester);
    expect(_clearPage, findsOneWidget);
    await tapOn(tester, key('clear.pictures'));
    expect(tester.widget<CheckRow>(key('clear.pictures')).value, isTrue);

    await tapOn(tester, key('clear.stop'));
    expect(core.settingsApi.clearings.single.cancelRequested, isTrue);
    expect(_clearPage, findsNothing);
    expect(find.text('清理好了'), findsNothing);
  });

  testWidgets('says why it did not go through', (tester) async {
    final core = demoCore()..settingsApi.holdTasks = true;
    await _start(tester, core);
    await tapOn(tester, key('storage.$_yuan'));
    await tapOn(tester, _go);
    await tapOn(tester, agree);
    core.settingsApi.clearings.single.finish(MockErrors.archiveBusy);
    await settle(tester);
    expect(_clearPage, findsOneWidget);
    expect(find.byType(NoticeCard), findsOneWidget);
    expect(canTap(tester, _go), isTrue);
  });

  testWidgets('the cache goes without a question', (tester) async {
    final core = demoCore();
    await _start(tester, core);
    await tapOn(tester, key('storage.clearCache'));
    expect(core.settingsApi.storage.cacheBytes, 0);
    expect(find.text('缓存清掉了'), findsOneWidget);
    expect(key('storage.clearCache'), findsNothing);
    expect(_left(core), hasLength(4));
  });

  testWidgets('can count again when that failed', (tester) async {
    final settings = _Busy();
    await _start(tester, MockUsirApp(settings: settings));
    expect(find.text('86 MB'), findsNothing);
    settings.isBusy = false;
    await tapOn(tester, find.text('重试'));
    expect(find.text('86 MB'), findsOneWidget);
  });
}
