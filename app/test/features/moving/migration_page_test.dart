// SPDX-License-Identifier: AGPL-3.0-only

// Moving everything from the old phone to the new one, on either of them.

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/moving/migration_errors.dart';
import 'package:usir_app/features/moving/migration_page.dart';
import 'package:usir_app/shell/core_scope.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/user_action.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/read_aloud.dart';
import '../../support/taps.dart';
import 'pages.dart';

const _digits = '482913';

final _field = key('migration.field');
final _again = key('migration.again');

/// The connection broke while everything was on its way.
const _interrupted = UsirError(
  kind: ErrorKind.network,
  code: MigrationErrorCodes.interrupted,
  message: 'the other phone is gone',
);

TaskProgress _progress(int megabytes, {String stage = 'messages'}) =>
    TaskProgress(
      done: BigInt.from(megabytes * 1000000),
      total: BigInt.from(1200000000),
      stage: stage,
    );

/// The page on the new phone, or on the old one after scanning [codeOfPhone].
class _Page extends StatelessWidget {
  const _Page({required this.isNewPhone});

  final bool isNewPhone;

  @override
  Widget build(BuildContext context) {
    final backup = CoreScope.of(context).backup();
    return MigrationPage(
      isNewPhone: isNewPhone,
      start: isNewPhone
          ? backup.receiveFromOldPhone
          : () => backup.sendToNewPhone(link: codeOfPhone),
    );
  }
}

void main() {
  setUpGoldens();

  late MockUsirApp core;

  /// The new phone, or the old one once it has scanned the code.
  MockUsirApp phoneOf({required bool isNewPhone}) {
    core = isNewPhone ? newPhoneOf() : oldPhoneOf();
    if (!isNewPhone) core.backupApi.migrationLinks.add(codeOfPhone);
    return core;
  }

  MockMigration migration() => core.backupApi.migrations.last;

  void picture(
    String name, {
    required bool isNewPhone,
    void Function(MockMigration migration)? then,
    Future<void> Function(WidgetTester tester)? act,
  }) => pageGolden(
    name,
    core: () => phoneOf(isNewPhone: isNewPhone),
    page: () => _Page(isNewPhone: isNewPhone),
    act: (tester) async {
      then?.call(migration());
      await settle(tester);
      await act?.call(tester);
    },
  );

  picture('migration_code', isNewPhone: true);
  picture(
    'migration_code_again',
    isNewPhone: true,
    then: (migration) => migration
      ..connect()
      ..showNextQrCode(),
  );
  picture('migration_connecting', isNewPhone: false);
  picture(
    'migration_digits',
    isNewPhone: false,
    then: (migration) => migration.connect(digits: _digits),
  );
  picture(
    'migration_enter',
    isNewPhone: true,
    then: (migration) => migration.connect(digits: _digits),
    act: (tester) => typeInto(tester, _field, '482931'),
  );
  picture(
    'migration_moving',
    isNewPhone: true,
    then: (migration) => migration.report(_progress(450)),
  );
  picture(
    'migration_here',
    isNewPhone: true,
    then: (migration) => migration.finish(
      report: const TransferReport(
        conversations: 5,
        messages: 1284,
        messageKeys: 40,
        files: 213,
        leftOut: 3,
        needsUpdate: true,
        unsent: 0,
        noMessageKeys: false,
      ),
    ),
  );
  picture(
    'migration_files_left',
    isNewPhone: true,
    then: (migration) => migration
      ..report(_progress(450, stage: 'files'))
      ..finish(error: _interrupted),
  );
  picture(
    'migration_sent',
    isNewPhone: false,
    then: (migration) => migration.finish(),
  );
  picture(
    'migration_far',
    isNewPhone: false,
    then: (migration) =>
        migration.finish(error: MockBackupErrors.migrationNotNearby),
  );
  for (final isNewPhone in [true, false]) {
    picture(
      'migration_refused_${isNewPhone ? 'new' : 'old'}',
      isNewPhone: isNewPhone,
      then: (migration) =>
          migration.finish(error: MockBackupErrors.migrationRefused),
    );
  }

  /// What the page has closed with; empty as long as it is open.
  final closedWith = <bool?>[];
  setUp(closedWith.clear);

  Future<FakeSystem> open(
    WidgetTester tester, {
    required bool isNewPhone,
    MockUsirApp? on,
  }) async {
    if (on == null) {
      phoneOf(isNewPhone: isNewPhone);
    } else {
      core = on;
    }
    await pumpPage(tester, core, const SizedBox.shrink());
    openPage<bool>(
      tester.element(find.byType(SizedBox).last),
      _Page(isNewPhone: isNewPhone),
    ).then(closedWith.add);
    await settle(tester);
    return systemOf(tester);
  }

  /// The other phone, or the user there, does something.
  Future<void> then(
    WidgetTester tester,
    void Function(MockMigration migration) change,
  ) async {
    change(migration());
    await settle(tester);
  }

  String codeShown(WidgetTester tester) =>
      tester.widget<QrCodeImage>(key('migration.code')).data;

  group('on the new phone', () {
    testWidgets('everything comes over', (tester) async {
      final system = await open(tester, isNewPhone: true);
      expect(codeShown(tester), startsWith('usir://m#'));
      const id = 'MOCKNEWPHONEAAAA';
      expect(find.text(id), findsOneWidget);
      expect(spelledIn(tester, '这台手机的编号\n$id'), [id]);
      // It says what to tap, as it stands on the old phone.
      expect(find.textContaining('另一台手机正在登录'), findsOneWidget);
      expect(find.textContaining('“传到新手机”'), findsOneWidget);
      // The code holds a secret, and the phone must not fall asleep.
      expect(system.screenHidden, isTrue);
      expect(system.screenStaysOn, isTrue);

      await then(tester, (migration) => migration.connect(digits: _digits));
      expect(find.text('输入旧手机上的六位数字'), findsOneWidget);
      // This phone does not have them.
      expect(find.textContaining(_digits), findsNothing);
      await typeInto(tester, _field, '482931');
      expect(find.text('不对。再看一眼旧手机的屏幕。'), findsOneWidget);
      await typeInto(tester, _field, _digits);
      expect(find.text('正在传过来'), findsOneWidget);
      expect(find.text('正在处理密钥'), findsOneWidget);
      await then(tester, (migration) => migration.report(_progress(450)));
      expect(find.textContaining('共'), findsOneWidget);
      expect(system.screenStaysOn, isTrue);
      expect(system.screenHidden, isFalse);
      // Nobody leaves it by accident.
      await tester.binding.handlePopRoute();
      await settle(tester);
      expect(key('transfer.stop'), findsOneWidget);

      await then(tester, (migration) => migration.finish());
      expect(find.text('都过来了'), findsOneWidget);
      expect(find.byType(NoticeCard), findsNothing);
      expect(system.screenStaysOn, isFalse);
      expect(hasKeys(core), isTrue);
      await tapOn(tester, key('migration.done'));
      expect(closedWith, [true]);
      expect(migration().isDisposed, isTrue);
    });

    testWidgets('a key identity types nothing', (tester) async {
      await open(
        tester,
        isNewPhone: true,
        on: MockUsirApp(
          phone: MockPhone.keyIdentity(phase: SessionPhase.takeoverPending),
        ),
      );
      await then(tester, (migration) => migration.connect());
      expect(find.text('正在连接旧手机'), findsOneWidget);
      await then(tester, (migration) => migration.report(_progress(1)));
      expect(find.text('正在传过来'), findsOneWidget);
    });

    testWidgets('shows one code after the other', (tester) async {
      await open(tester, isNewPhone: true);
      final first = codeShown(tester);
      // It has expired.
      await then(tester, (migration) => migration.showNextQrCode());
      final second = codeShown(tester);
      expect(second, isNot(first));
      expect(find.textContaining('刚才没有连上'), findsNothing);
      // An attempt with it has failed.
      await then(tester, (migration) => migration.connect());
      expect(key('migration.code'), findsNothing);
      await then(tester, (migration) => migration.showNextQrCode());
      expect(codeShown(tester), isNot(second));
      expect(find.textContaining('刚才没有连上'), findsOneWidget);
    });

    testWidgets('wrong digits end it the third time', (tester) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.connect(digits: _digits));
      for (final wrong in ['111111', '222222', '333333']) {
        expect(find.text('没有连上旧手机'), findsNothing);
        await typeInto(tester, _field, wrong);
      }
      expect(find.text('没有连上旧手机'), findsOneWidget);
      expect(find.textContaining('可能有人在冒充它'), findsOneWidget);
      expect(hasKeys(core), isFalse);

      await tapOn(tester, _again);
      expect(core.backupApi.migrations, hasLength(2));
      expect(core.backupApi.migrations.first.isDisposed, isTrue);
      expect(key('migration.code'), findsOneWidget);
      // That was not the fault of the code.
      expect(find.textContaining('刚才没有连上'), findsNothing);
      await then(tester, (migration) => migration.connect(digits: _digits));
      expect(find.textContaining('不对'), findsNothing);
    });

    testWidgets('asks anew after the phones have lost each other', (
      tester,
    ) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.connect(digits: _digits));
      // The user types the last digit in that very moment.
      await then(tester, (migration) {
        migration.showNextQrCode();
        tester.testTextInput.enterText(_digits);
      });
      expect(key('migration.code'), findsOneWidget);
      await then(tester, (migration) => migration.connect(digits: _digits));
      expect(_field, findsOneWidget);
      expect(find.byType(ErrorNotice), findsNothing);
      await typeInto(tester, _field, _digits);
      expect(migration().state, isA<MigrationState_Transferring>());
    });

    testWidgets('no digits on the old phone are a warning', (tester) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.connect(digits: _digits));
      expect(find.text('旧手机上没有数字？'), findsOneWidget);
      await tapOn(tester, key('migration.noDigits'));
      expect(migration().state, isA<MigrationState_Failed>());
      // It is more than that the user has stopped it.
      expect(find.textContaining('可能有人在冒充它'), findsOneWidget);
      expect(find.text('已经停下'), findsNothing);
      await tapOn(tester, key('migration.over'));
      expect(closedWith, [null]);
    });

    testWidgets('ends for both when the user leaves', (tester) async {
      final system = await open(tester, isNewPhone: true);
      await goBack(tester);
      expect(closedWith, [null]);
      expect(migration().state, isA<MigrationState_Failed>());
      expect(migration().isDisposed, isTrue);
      expect(system.screenHidden, isFalse);
      expect(system.screenStaysOn, isFalse);
    });

    testWidgets('has no space for everything', (tester) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.report(_progress(450)));
      await then(
        tester,
        (migration) => migration.finish(error: MockErrors.storageFull),
      );
      expect(find.text('这台手机放不下了'), findsOneWidget);
      expect(find.textContaining('已经过来的会留着'), findsOneWidget);
      expect(find.textContaining('什么也没有保存'), findsNothing);
      await tapOn(tester, _again);
      expect(key('migration.code'), findsOneWidget);
    });

    testWidgets('has every message, and no space for the pictures', (
      tester,
    ) async {
      await open(tester, isNewPhone: true);
      // The first of them did not fit any more.
      await then(tester, (migration) => migration.report(_progress(450)));
      await then(
        tester,
        (migration) => migration.finish(error: MockBackupErrors.filesDoNotFit),
      );
      expect(find.text('消息都在这台手机上了'), findsOneWidget);
      expect(find.textContaining('这台手机放不下'), findsOneWidget);
      expect(find.textContaining('腾出一些地方再试一次'), findsOneWidget);
      expect(find.textContaining('都还在旧手机上'), findsOneWidget);
      await tapOn(tester, key('filesLeft.again'));
      expect(key('migration.code'), findsOneWidget);
      // The messages stay, however this one goes.
      await goBack(tester);
      expect(closedWith, [true]);
    });

    testWidgets('has every message when only pictures are missing', (
      tester,
    ) async {
      for (final (error, why) in const [
        (_interrupted, '图片、语音和文件还缺一些：连接断了。'),
        (MockErrors.cancelled, '图片、语音和文件还缺一些。'),
        (UserAction.unexpected, '图片、语音和文件还缺一些。'),
      ]) {
        await open(tester, isNewPhone: true);
        await then(
          tester,
          (migration) => migration
            ..report(_progress(450))
            ..report(_progress(1100, stage: 'files')),
        );
        await then(tester, (migration) => migration.finish(error: error));
        expect(find.text('消息都在这台手机上了'), findsOneWidget);
        expect(find.text(why), findsOneWidget);
        expect(find.text('大约 95.4 MB'), findsOneWidget);
        expect(
          find.byType(ErrorNotice),
          error == UserAction.unexpected ? findsOneWidget : findsNothing,
        );
        await tapOn(tester, key('filesLeft.go'));
        expect(closedWith, [true]);
        closedWith.clear();
      }
    });

    testWidgets('is through with it whichever way the user leaves', (
      tester,
    ) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.finish());
      expect(find.text('都过来了'), findsOneWidget);
      await goBack(tester);
      expect(closedWith, [true]);
    });

    testWidgets('can be stopped half way', (tester) async {
      await open(tester, isNewPhone: true);
      await then(tester, (migration) => migration.report(_progress(450)));
      await tapOn(tester, key('transfer.stop'));
      expect(find.text('已经停下'), findsOneWidget);
      expect(find.textContaining('只传还缺的'), findsOneWidget);
      await tapOn(tester, _again);
      expect(key('migration.code'), findsOneWidget);
      // Nothing has come over with this one.
      await then(
        tester,
        (migration) => migration.finish(error: MockErrors.cancelled),
      );
      expect(find.text('什么都没有传。'), findsOneWidget);
    });

    testWidgets('says when it cannot begin', (tester) async {
      final phone = newPhoneOf(phase: SessionPhase.signedIn);
      await open(tester, isNewPhone: true, on: phone);
      expect(find.text('没有传成'), findsOneWidget);
      expect(find.byType(ErrorNotice), findsOneWidget);
      final session = phone.phone.session;
      session.value = SessionState(
        phase: SessionPhase.takeoverPending,
        userId: session.value.userId,
      );
      await tapOn(tester, _again);
      expect(key('migration.code'), findsOneWidget);
    });

    testWidgets('says what is missing', (tester) async {
      await open(tester, isNewPhone: true);
      await then(
        tester,
        (migration) => migration.finish(
          report: const TransferReport(
            conversations: 2,
            messages: 20,
            messageKeys: 4,
            files: 5,
            leftOut: 7,
            needsUpdate: false,
            unsent: 1,
            noMessageKeys: false,
          ),
        ),
      );
      expect(find.textContaining('20 条消息'), findsOneWidget);
      expect(find.textContaining('还有 5 个图片、语音和文件'), findsOneWidget);
      expect(find.textContaining('有 7 处读不出来'), findsOneWidget);
      expect(find.textContaining('有 1 条消息还没发出去'), findsOneWidget);
      expect(find.textContaining('更新这台手机上的 App'), findsNothing);
    });
  });

  group('on the old phone', () {
    testWidgets('everything goes', (tester) async {
      final system = await open(tester, isNewPhone: false);
      expect(find.text('正在连接新手机'), findsOneWidget);
      expect(system.screenStaysOn, isTrue);
      await then(tester, (migration) => migration.connect(digits: _digits));
      expect(find.text('482 913'), findsOneWidget);
      // One by one, not as a number.
      expect(find.bySemanticsLabel('4 8 2 9 1 3'), findsOneWidget);
      expect(_field, findsNothing);
      await then(tester, (migration) => migration.report(_progress(450)));
      expect(find.text('正在传过去'), findsOneWidget);
      await then(tester, (migration) => migration.finish());
      expect(find.text('都传过去了'), findsOneWidget);
      // The rest is up to the new phone.
      expect(find.textContaining('“开始使用”'), findsOneWidget);
      await tapOn(tester, key('migration.done'));
      expect(closedWith, [true]);
    });

    testWidgets('says why it ended, and scans again', (tester) async {
      for (final (error, texts) in [
        (MockBackupErrors.migrationNotNearby, ['两台手机连不上', '同一个 Wi-Fi']),
        (_interrupted, ['传到一半断了', '什么都没有丢']),
        (MockBackupErrors.migrationRefused, ['新手机没有接受', '什么都没有传过去']),
        (MockBackupErrors.migrationOtherPhone, ['这不是正在登录的那台手机', '什么都没有传出去']),
        (MockErrors.cancelled, ['已经停下', '什么都没有传']),
        (MockErrors.offline, ['没有传成', '连不上服务器']),
      ]) {
        closedWith.clear();
        await open(tester, isNewPhone: false);
        await then(tester, (migration) => migration.finish(error: error));
        for (final text in texts) {
          expect(find.textContaining(text), findsOneWidget, reason: text);
        }
        // Android has no such permission.
        expect(key('migration.settings'), findsNothing);
        await tapOn(tester, _again);
        expect(closedWith, [false], reason: error.code);
      }
    });

    testWidgets('an iPhone may lack a permission', (tester) async {
      final system = await open(tester, isNewPhone: false);
      await then(
        tester,
        (migration) =>
            migration.finish(error: MockBackupErrors.migrationNotNearby),
      );
      expect(find.textContaining('同一个 Wi-Fi'), findsOneWidget);
      expect(find.text('“本地网络”打开了吗？'), findsOneWidget);
      await tapOn(tester, key('migration.settings'));
      expect(system.appSettingsOpened, 1);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('says when it cannot begin', (tester) async {
      await open(tester, isNewPhone: false, on: oldPhoneOf());
      expect(find.text('这不是正在登录的那台手机'), findsOneWidget);
      await tapOn(tester, _again);
      expect(closedWith, [false]);
    });
  });
}
