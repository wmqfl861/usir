// SPDX-License-Identifier: AGPL-3.0-only

// The shell against the mock core.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../scenarios/back_up.dart';
import '../scenarios/bring_keys_over.dart';
import '../scenarios/change_phones.dart';
import '../scenarios/change_settings.dart';
import '../scenarios/check_backup.dart';
import '../scenarios/delete_account.dart';
import '../scenarios/email_sign_up.dart';
import '../scenarios/first_start.dart';
import '../scenarios/google_sign_up.dart';
import '../scenarios/key_sign_up.dart';
import '../scenarios/log_out.dart';
import '../scenarios/login_passphrase.dart';
import '../scenarios/make_room.dart';
import '../scenarios/move_face_to_face.dart';
import '../scenarios/replace_key.dart';
import '../scenarios/save_own_data.dart';
import '../scenarios/see_own_account.dart';
import '../scenarios/start_over.dart';
import '../scenarios/three_tabs.dart';
import '../scenarios/two_phones.dart';
import '../support/core_harness.dart';
import '../support/fake_system.dart';
import '../support/mock_browser.dart';
import '../support/phone_screen.dart';
import '../support/pictures.dart';
import '../support/second_phone.dart';

/// Runs [scenario] as on the emulators, where it runs as well: with the ways of
/// each phone, such as how pages come and how lists scroll, and on its screen,
/// of which the keyboard takes the lower part.
void _onPhones(String name, WidgetTesterCallback scenario) => testWidgets(
  name,
  variant: const TargetPlatformVariant({
    TargetPlatform.android,
    TargetPlatform.iOS,
  }),
  (tester) async {
    usePhoneScreen(tester);
    await scenario(tester);
  },
);

void main() {
  setUpAll(installThrowingCore);

  _onPhones('starts without an account', (tester) async {
    await firstStart(tester, MockUsirApp());
  });

  _onPhones('starts and goes through the three tabs', (tester) async {
    await threeTabs(tester, MockUsirApp(phone: MockPhone.regular()));
  });

  _onPhones('signs up, uses the app and logs out', (tester) async {
    final core = MockUsirApp();
    final system = FakeSystem(core);
    Future<String> code() async => MockCodeCheck.code;
    await emailSignUp(
      tester,
      core,
      address: 'me@example.org',
      code: code,
      system: system,
    );
    await seeOwnAccount(tester);
    const green = Color(0xff3d7a4f);
    final picture = await plainPicture(tester, green);
    system.picture = picture;
    core.pictures['mxc://usir.test/avatar1'] = picture;
    await takePicture(tester, color: green);
    await changeSettings(tester);
    await saveOwnData(tester);
    expect(system.keptTexts, [endsWith('.json')]);
    await changeLoginPassphrase(tester, code: code);
    await logOutAndDelete(tester);
  });

  _onPhones('signs up on a self-hosted server, with the app closed in '
      'between', (tester) async {
    final core = MockUsirApp();
    await emailSignUp(
      tester,
      core,
      server: 'usir.test',
      address: 'me@example.org',
      code: () async => MockCodeCheck.code,
      reopen: () async => core,
    );
    await tapWhenFound(tester, find.byKey(const Key('tab.me')));
    await pumpUntilFound(tester, find.text('账号在 usir.test'));
  });

  _onPhones('signs up with a key identity and deletes it', (tester) async {
    final core = MockUsirApp();
    final system = FakeSystem(core);
    final words = await keySignUp(tester, core, system: system);
    await seeOwnCode(tester);
    await checkWords(tester, words);
    await backUp(tester);
    await logOutAndDelete(tester);
    await logInWithBackup(tester);
    await changePhones(
      tester,
      core: core,
      other: secondPhone(core),
      words: words,
      system: system,
    );
    await replaceKey(tester, words: words);
    await deleteKeyIdentity(tester);
  });

  _onPhones('backs up while logged in and afterwards', (tester) async {
    const address = 'me@example.org';
    final core = MockUsirApp(
      phone: MockPhone.regular(
        loginIdentity: const LoginIdentity.email(address: address),
      ),
    );
    await tester.pumpWidget(
      UsirShell(
        core: core,
        system: FakeSystem(core),
        locale: const Locale('zh'),
      ),
    );
    // The one chat in every file of the mock, without a message.
    Future<void> read() => readChat(tester, name: 'Alice', messages: const []);
    await backUp(tester, read: read);
    await comeBackWithBackup(
      tester,
      address: address,
      code: () async => MockCodeCheck.code,
    );
    await backUpAfterLogOut(tester, read: read);
    await writeContacts(tester, contacts: 5, communities: 2);
  });

  _onPhones('makes room on the phone', (tester) async {
    const reading = '读书会';
    const family = '家里人';
    final core = MockUsirApp(phone: MockPhone.regular());
    core.settingsApi.storage = const StorageUse(
      messagesBytes: 4096,
      conversations: [
        ConversationStorage(
          conversationId: 'files',
          kind: StoredKind.channel,
          name: '群文件',
          communityName: reading,
          picturesBytes: 0,
          filesBytes: 1024,
        ),
        ConversationStorage(
          conversationId: 'general',
          kind: StoredKind.channel,
          name: '综合聊天',
          communityName: family,
          picturesBytes: 512,
          filesBytes: 0,
        ),
      ],
      cacheBytes: 2048,
    );
    await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
    await makeRoom(tester, communities: [reading, family]);
  });

  _onPhones('signs up with a Google account, with the app closed in between, '
      'starts over and deletes it', (tester) async {
    final core = MockUsirApp();
    await googleSignUp(
      tester,
      core,
      browser: mockBrowser(core),
      reopen: () async => core,
    );
    final password = await startOver(tester);
    final other = secondPhone(core);
    final phones = TwoPhones(
      tester,
      first: core,
      firstSystem: mockBrowser(core),
      other: other,
      otherSystem: mockBrowser(other),
    );
    await bringKeysOver(tester, phones, password: password);
    await moveFaceToFace(tester, phones);
    await deleteGoogleAccount(tester);
  });

  testWidgets('the Me tab follows the account', (tester) async {
    final phone = MockPhone.regular(userId: '@alice:usir.test');
    await tester.pumpWidget(
      UsirShell(
        core: MockUsirApp(phone: phone),
        locale: const Locale('zh'),
      ),
    );
    await pumpUntilFound(tester, find.byKey(const Key('tab.me')));
    await tester.tap(find.byKey(const Key('tab.me')));
    await pumpUntilFound(tester, find.text('账号在 usir.test'));

    phone.endSession(SessionReason.deviceGone);
    await pumpUntilFound(tester, find.text('账号不在这台手机上登录了，现在只能看'));
  });

  testWidgets('speaks English', (tester) async {
    await tester.pumpWidget(
      UsirShell(
        core: MockUsirApp(phone: MockPhone.regular()),
        locale: const Locale('en'),
      ),
    );
    await pumpUntilFound(tester, find.text('No private chats yet'));
    expect(find.text('Messages'), findsWidgets);
    expect(find.text('Communities'), findsOneWidget);
    expect(find.text('Me'), findsOneWidget);
  });

  testWidgets('tells the core when the app goes to the background', (
    tester,
  ) async {
    final core = MockUsirApp();
    await tester.pumpWidget(UsirShell(core: core));
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    expect(core.foreground, isFalse);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    expect(core.foreground, isTrue);
  });
}
