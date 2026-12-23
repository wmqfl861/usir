// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/me/own_code_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/scan/scan_page.dart';
import 'package:usir_app/shell/code_camera.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/clipboard.dart';
import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';

const _migration = 'usir://m#1';
const _web = 'https://usir.exampel.org/u#login';

MockUsirApp _core() => demoCore()
  ..links[_migration] = const LinkTarget.migration(
    deviceId: 'ABCDEFGH23456723',
  );

/// Opens the page from another one.
Future<(MockUsirApp, FakeSystem)> _open(WidgetTester tester) async {
  final core = _core();
  await withClock(Clock.fixed(pictureTime), () async {
    await tester.pumpWidget(
      UsirShell(
        key: UniqueKey(),
        core: core,
        system: FakeSystem(core),
        locale: const Locale('zh'),
        home: Builder(
          builder: (context) => TextButton(
            key: const Key('first'),
            onPressed: () =>
                openPage<void>(context, const ScanPage(), modal: true),
            child: const Text('first'),
          ),
        ),
      ),
    );
    // The app shows its pages once it knows that it is not locked.
    await tester.pump();
    await tapOn(tester, key('first'));
  });
  return (core, systemOf(tester));
}

/// The camera sees [code].
Future<void> _scan(WidgetTester tester, String code) async {
  systemOf(tester).showCode(code);
  await settle(tester);
}

Future<void> _closeDialog(WidgetTester tester) =>
    tapOn(tester, key('dialog.ok'));

void main() {
  setUpGoldens();

  for (final (name, camera) in [
    ('scan', CameraState.running),
    ('scan_not_allowed', CameraState.notAllowed),
    ('scan_busy', CameraState.busy),
    ('scan_missing', CameraState.missing),
  ]) {
    pageGolden(
      name,
      core: _core,
      page: () => const ScanPage(),
      act: (tester) async => systemOf(tester).camera = camera,
    );
  }

  // The host of an address stands on its own.
  pageGolden(
    'scan_web',
    core: _core,
    page: () => const ScanPage(),
    act: (tester) => _scan(tester, _web),
  );

  testWidgets('opens from the tabs', (tester) async {
    await startApp(tester, demoCore(hasNews: false));
    for (final tab in ['messages', 'communities']) {
      await tapOn(tester, key('tab.$tab'));
      await tapOn(tester, key('scan.open'));
      expect(find.byType(ScanPage), findsOneWidget, reason: tab);
      expect(systemOf(tester).openedCamera, isNotNull);
      await tapOn(tester, find.byType(CloseButton));
      expect(systemOf(tester).openedCamera, isNull);
    }
  });

  testWidgets('goes on to the person whose code it is', (tester) async {
    await _open(tester);
    final link = demoUserLink(DemoPerson.values[1]);
    await _scan(tester, link);
    final page = tester.widget<PersonPage>(find.byType(PersonPage));
    expect(page.target.userId, DemoPerson.values[1].id);
    // The page compares the keys in it with what the servers show.
    expect(page.link, link);

    // Back leads to where the user came from, not to the scanner.
    await goBack(tester);
    expect(find.byType(ScanPage), findsNothing);
    expect(key('first'), findsOneWidget);
  });

  testWidgets('goes on to the community whose code it is', (tester) async {
    await _open(tester);
    await _scan(tester, demoCommunityLink(DemoCommunity.translation));
    final page = tester.widget<CommunityPreviewPage>(
      find.byType(CommunityPreviewPage),
    );
    expect(page.communityId, DemoCommunity.translation.id);
    // It is on another server.
    expect(page.askFirst, isTrue);
  });

  testWidgets('says why a code leads nowhere, and goes on', (tester) async {
    final (_, system) = await _open(tester);
    for (final (code, title, text) in [
      (_migration, '这是换手机用的二维码', '换手机的话，要用旧手机来扫：打开“我的”里的“聊天记录和换手机”，点“传到新手机”。'),
      ('usir://u#broken', '这个二维码不完整', '重新打开二维码'),
      ('javascript:alert(1)', '这不是 U社 的二维码', '别人和社群的二维码'),
    ]) {
      await _scan(tester, code);
      expect(find.text(title), findsOneWidget, reason: code);
      expect(find.textContaining(text), findsOneWidget);
      expect(system.openedCamera!.paused, isTrue);
      await _closeDialog(tester);
      expect(find.text(title), findsNothing);
      expect(system.openedCamera!.paused, isFalse);
    }
    expect(system.opened, isEmpty);
  });

  testWidgets('opens a web address only when the user says so', (tester) async {
    final (_, system) = await _open(tester);
    await _scan(tester, _web);
    // The host stands out: only its end says whose page it is.
    expect(find.text('usir.exampel.org'), findsOneWidget);
    expect(find.text(_web), findsOneWidget);
    await tapOn(tester, find.text('取消'));
    expect(system.opened, isEmpty);

    await tester.pump(const Duration(seconds: 2));
    await _scan(tester, _web);
    await tapOn(tester, key('dialog.confirm'));
    expect(system.opened, [_web]);
    expect(find.byType(ScanPage), findsOneWidget);
  });

  testWidgets('takes a link from the clipboard', (tester) async {
    watchClipboard(tester, text: ' ${demoUserLink(DemoPerson.values[2])}\n');
    final (_, system) = await _open(tester);
    system.camera = CameraState.missing;
    await tapOn(tester, key('scan.paste'));
    expect(
      tester.widget<PersonPage>(find.byType(PersonPage)).target.userId,
      DemoPerson.values[2].id,
    );
  });

  testWidgets('speaks of a link when it was pasted', (tester) async {
    watchClipboard(tester, text: 'hello');
    await _open(tester);
    await tapOn(tester, key('scan.paste'));
    expect(find.text('这不是 U社 的链接'), findsOneWidget);
  });

  testWidgets('says when there is nothing to paste', (tester) async {
    watchClipboard(tester, text: '  ');
    await _open(tester);
    await tapOn(tester, key('scan.paste'));
    expect(find.text('剪贴板里没有文字'), findsOneWidget);
  });

  testWidgets('leads to the own code and back', (tester) async {
    final (_, system) = await _open(tester);
    await tapOn(tester, key('scan.ownCode'));
    expect(find.byType(OwnCodePage), findsOneWidget);
    expect(system.openedCamera, isNull);
    await tapOn(tester, key('code.scan'));
    expect(find.byType(OwnCodePage), findsNothing);
    expect(system.openedCamera, isNotNull);

    // One of them is open at a time.
    await tapOn(tester, key('scan.ownCode'));
    await goBack(tester);
    expect(key('first'), findsOneWidget);
  });
}
