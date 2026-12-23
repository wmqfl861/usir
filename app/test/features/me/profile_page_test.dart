// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/name_page.dart';
import 'package:usir_app/features/me/profile_page.dart';
import 'package:usir_app/features/pictures/square_picture.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/pictures.dart';
import '../../support/taps.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  pageGolden('profile', core: demoCore, page: () => const ProfilePage());

  pageGolden(
    'profile_key_identity',
    core: () => MockUsirApp(phone: MockPhone.keyIdentity()),
    page: () => const ProfilePage(),
  );

  pageGolden(
    'name',
    core: demoCore,
    page: () => const NamePage(current: '小满'),
    act: (tester) => typeInto(tester, key('name.field'), '满' * 65),
  );

  testWidgets('changes the name', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    // Nothing to save yet.
    expect(canTap(tester, key('name.save')), isFalse);
    await typeInto(tester, key('name.field'), '  阿满 ');
    await tapOn(tester, key('name.save'));
    expect(find.byType(NamePage), findsNothing);
    expect(phone.profile.value!.name, '阿满');
    expect(find.text('阿满'), findsWidgets);
  });

  testWidgets('takes the name away', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    await typeInto(tester, key('name.field'), '   ');
    await tapOn(tester, key('name.save'));
    expect(phone.profile.value!.name, isNull);
    expect(find.text('没有名字'), findsWidgets);
  });

  testWidgets('counts the characters as the core library does', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const NamePage(current: null));
    // One picture on the screen, but seven characters.
    const family = '👨\u200d👩\u200d👧\u200d👦';
    await typeInto(tester, key('name.field'), family * 10);
    expect(find.text('太长了，最多 64 个字。'), findsOneWidget);
    expect(canTap(tester, key('name.save')), isFalse);
    await typeInto(tester, key('name.field'), ' ${'a' * 64} ');
    expect(canTap(tester, key('name.save')), isTrue);
  });

  testWidgets('keeps what was typed when the server does not answer', (
    tester,
  ) async {
    final phone = demoPhone()..serverError = MockErrors.offline;
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    await typeInto(tester, key('name.field'), '阿满');
    await tapOn(tester, key('name.save'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text('阿满'), findsOneWidget);

    phone.serverError = null;
    await tapOn(tester, key('name.save'));
    expect(phone.profile.value!.name, '阿满');
  });

  group('the picture', () {
    late Uint8List file;
    setUpAll(() async {
      file = await pictureFile(
        30,
        20,
        (canvas) => canvas.drawColor(const Color(0xff2e7d32), BlendMode.src),
      );
    });

    String? pictureOf(MockPhone phone) => phone.profile.value!.avatar;

    /// Opens the page on [phone], with [file] in the picker.
    Future<void> open(WidgetTester tester, MockPhone phone) async {
      await showOn(tester, phone, const ProfilePage());
      systemOf(tester).picture = file;
    }

    /// Has the user take what the page for cutting it proposes.
    Future<void> use(WidgetTester tester) async {
      bool isOpen() => find.byType(SquarePicturePage).evaluate().isNotEmpty;
      await letPicturesLoad(tester, until: isOpen);
      await tester.tap(key('picture.use'));
      await letPicturesLoad(tester, until: () => !isOpen());
    }

    testWidgets('is set, replaced and taken away', (tester) async {
      final phone = demoPhone();
      await open(tester, phone);
      expect(pictureOf(phone), isNull);
      await tapOn(tester, key('profile.picture'));
      await use(tester);
      final first = pictureOf(phone);
      expect(first, isNotNull);

      await tapOn(tester, key('profile.picture'));
      await tapOn(tester, find.text('换一张'));
      await use(tester);
      expect(pictureOf(phone), isNot(anyOf(isNull, first)));
      // The copies for the core library are gone.
      expect(systemOf(tester).written, isEmpty);

      phone.serverError = MockErrors.offline;
      await tapOn(tester, key('profile.picture'));
      await tapOn(tester, find.text('去掉头像'));
      expect(find.byType(ErrorNotice), findsOneWidget);
      expect(pictureOf(phone), isNotNull);

      phone.serverError = null;
      await tapOn(tester, key('profile.picture'));
      await tapOn(tester, find.text('去掉头像'));
      expect(find.byType(ErrorNotice), findsNothing);
      expect(pictureOf(phone), isNull);
    });

    testWidgets('says why it was not set', (tester) async {
      final phone = demoPhone();
      await open(tester, phone);
      await tapOn(tester, key('profile.picture'));
      for (final (error, text) in [
        (MockErrors.offline, '连不上服务器'),
        (
          MockCommunityErrors.noFileSpace(
            scope: 'account',
            limitBytes: 1 << 30,
            usedBytes: 1 << 30,
          ),
          '文件空间用完了',
        ),
        (MockSettingsErrors.pictureUnsupported, '这张图片用不了'),
      ]) {
        await letPicturesLoad(
          tester,
          until: () => key('picture.use').evaluate().isNotEmpty,
        );
        phone.serverError = error;
        await tester.tap(key('picture.use'));
        await letPicturesLoad(
          tester,
          until: () => find.textContaining(text).evaluate().isNotEmpty,
        );
        expect(systemOf(tester).written, isEmpty);
      }
      expect(pictureOf(phone), isNull);

      phone.serverError = null;
      await use(tester);
      expect(pictureOf(phone), isNotNull);
    });
  });

  testWidgets('copies the account ID', (tester) async {
    final copied = watchClipboard(tester);
    await showOn(tester, demoPhone(), const ProfilePage());
    await tapOn(tester, key('profile.id'));
    expect(copied, [DemoPerson.me.id]);
  });

  testWidgets('has nothing to change while the account can only be read', (
    tester,
  ) async {
    final phone = MockPhone.regular(phase: SessionPhase.readOnly);
    await showOn(tester, phone, const ProfilePage());
    for (final row in ['picture', 'name']) {
      expect(tester.widget<SectionRow>(key('profile.$row')).onTap, isNull);
    }
  });
}
