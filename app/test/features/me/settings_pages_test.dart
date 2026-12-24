// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/language_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/me/notifications_page.dart';
import 'package:usir_app/features/me/privacy_page.dart';
import 'package:usir_app/features/messages/blocked_page.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// Whether [choice] is the one that is chosen.
bool _isChosen(WidgetTester tester, Finder choice) =>
    tester.widget<ChoiceRow>(choice).selected;

/// Settings whose server answers only when the test says so.
class _SlowSettings extends MockSettingsApi {
  final answer = Completer<void>();

  @override
  Future<void> setAcceptNudges({required bool value}) async {
    await answer.future;
    await super.setAcceptNudges(value: value);
  }
}

void main() {
  setUpGoldens();

  pageGolden('privacy', core: demoCore, page: () => const PrivacyPage());

  pageGolden(
    'notifications',
    core: demoCore,
    page: () => const NotificationsPage(),
  );

  pageGolden('language', core: demoCore, page: () => const LanguagePage());

  testWidgets('every switch changes its setting', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const PrivacyPage());
    for (final (name, value) in <(String, bool Function(Settings))>[
      ('privacy.neverServer', (settings) => settings.neverServer),
      ('privacy.hideIp', (settings) => settings.hideIp),
      ('privacy.nudges', (settings) => settings.acceptNudges),
      (
        'privacy.fromCommunities',
        (settings) => settings.requestsFromCommunities,
      ),
    ]) {
      final before = value(settingsOf(phone));
      expect(switchIn(tester, key(name)), (before, true), reason: name);
      await tapOn(tester, key(name));
      expect(value(settingsOf(phone)), !before, reason: name);
      expect(switchIn(tester, key(name)), (!before, true), reason: name);
    }
  });

  testWidgets('says what goes through the server all the same', (tester) async {
    await showOn(tester, demoPhone(), const PrivacyPage());
    // R07-07: next to the switch.
    final row = key('privacy.neverServer');
    for (final part in ['不在任何服务器上保存', '登录、建立连接', '叫对方上线', '中继转发']) {
      expect(
        find.descendant(of: row, matching: find.textContaining(part)),
        findsOneWidget,
        reason: part,
      );
    }
  });

  testWidgets('hides no address without a relay', (tester) async {
    final phone = demoPhone();
    phone.ownServer!.update(relay: false);
    await showOn(tester, phone, const PrivacyPage());
    expect(switchIn(tester, key('privacy.hideIp')), (false, false));
    expect(find.text('你的服务器没有中继，不能隐藏 IP。'), findsOneWidget);
  });

  testWidgets('turns hiding off when the relay is gone', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const PrivacyPage());
    await tapOn(tester, key('privacy.hideIp'));
    phone.ownServer!.update(relay: false);
    await settle(tester);
    expect(find.byType(NoticeCard), findsOneWidget);
    await tapOn(tester, key('privacy.hideIp'));
    expect(settingsOf(phone).hideIp, isFalse);
    expect(find.byType(NoticeCard), findsNothing);
  });

  testWidgets('a switch goes back when its change does not go through', (
    tester,
  ) async {
    final phone = demoPhone()..serverError = MockErrors.offline;
    await showOn(tester, phone, const PrivacyPage());
    await tapOn(tester, key('privacy.nudges'));
    expect(switchIn(tester, key('privacy.nudges')), (true, true));
    expect(
      find.descendant(
        of: key('privacy.nudges'),
        matching: find.byType(ErrorNotice),
      ),
      findsOneWidget,
    );
    expect(find.byType(ErrorNotice), findsOneWidget);

    phone.serverError = null;
    await tapOn(tester, key('privacy.nudges'));
    expect(settingsOf(phone).acceptNudges, isFalse);
    expect(find.byType(ErrorNotice), findsNothing);
  });

  testWidgets('a switch moves before the server has answered', (tester) async {
    final phone = MockPhone.regular();
    final settings = _SlowSettings();
    await tester.pumpWidget(
      UsirShell(
        core: MockUsirApp(phone: phone, settings: settings),
        locale: const Locale('zh'),
        home: const PrivacyPage(),
      ),
    );
    await settle(tester);
    await tapOn(tester, key('privacy.nudges'));
    expect(switchIn(tester, key('privacy.nudges')), (false, true));
    expect(settingsOf(phone).acceptNudges, isTrue);
    // Another tap waits its turn.
    await tapOn(tester, key('privacy.nudges'));
    expect(switchIn(tester, key('privacy.nudges')), (false, true));

    settings.answer.complete();
    await settle(tester);
    expect(settingsOf(phone).acceptNudges, isFalse);
    expect(switchIn(tester, key('privacy.nudges')), (false, true));
  });

  testWidgets('leads to the blocked accounts', (tester) async {
    await showOn(tester, demoPhone(), const PrivacyPage());
    await tapOn(tester, key('privacy.blocked'));
    expect(find.byType(BlockedPage), findsOneWidget);
  });

  testWidgets('notifications show what the user chose', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const NotificationsPage());
    // Only the name at first (R08-10).
    expect(_isChosen(tester, key('notifications.nameOnly')), isTrue);
    await tapOn(tester, key('notifications.senderAndText'));
    expect(
      settingsOf(phone).notificationContent,
      NotificationContent.senderAndText,
    );
    expect(_isChosen(tester, key('notifications.senderAndText')), isTrue);
    expect(_isChosen(tester, key('notifications.nameOnly')), isFalse);
  });

  testWidgets('the whole app changes its language at once', (tester) async {
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    tester.platformDispatcher.localesTestValue = const [Locale('zh', 'CN')];
    final phone = demoPhone();
    await tester.pumpWidget(
      UsirShell(
        core: MockUsirApp(phone: phone),
        home: const MePage(),
      ),
    );
    await settle(tester);
    expect(find.text('跟随手机'), findsOneWidget);
    await tapOn(tester, key('me.language'));
    expect(_isChosen(tester, key('language.phone')), isTrue);

    await tapOn(tester, key('language.english'));
    expect(settingsOf(phone).language, AppLanguage.english);
    expect(find.text('Same as phone'), findsOneWidget);
    await goBack(tester);
    expect(find.text('My QR code'), findsOneWidget);

    // An app in Chinese on a phone in English, and following it again.
    tester.platformDispatcher.localesTestValue = const [Locale('en')];
    await tapOn(tester, key('me.language'));
    await tapOn(tester, key('language.chineseSimplified'));
    expect(find.text('跟随手机'), findsOneWidget);
    await tapOn(tester, key('language.phone'));
    expect(settingsOf(phone).language, isNull);
    expect(find.text('Same as phone'), findsOneWidget);
  });

  testWidgets('changes nothing while the account can only be read', (
    tester,
  ) async {
    final phone = MockPhone.regular(phase: SessionPhase.readOnly);
    await showOn(tester, phone, const PrivacyPage());
    for (final name in ['neverServer', 'hideIp', 'nudges', 'fromCommunities']) {
      final (_, canChange) = switchIn(tester, key('privacy.$name'));
      expect(canChange, isFalse, reason: name);
    }
    await showOn(tester, phone, const NotificationsPage());
    expect(
      tester.widget<ChoiceRow>(key('notifications.senderAndText')).onTap,
      isNull,
    );
    // The language belongs to the phone and not to the account.
    await showOn(tester, phone, const LanguagePage());
    await tapOn(tester, key('language.english'));
    expect(settingsOf(phone).language, AppLanguage.english);
  });

  testWidgets('a suspended account can change its settings', (tester) async {
    final phone = MockPhone.regular()..suspend(MockPhone.suspension());
    await showOn(tester, phone, const PrivacyPage());
    for (final name in ['neverServer', 'hideIp', 'nudges', 'fromCommunities']) {
      final (_, canChange) = switchIn(tester, key('privacy.$name'));
      expect(canChange, isTrue, reason: name);
    }
    await showOn(tester, phone, const NotificationsPage());
    await tapOn(tester, key('notifications.senderAndText'));
    expect(
      settingsOf(phone).notificationContent,
      NotificationContent.senderAndText,
    );
  });
}
