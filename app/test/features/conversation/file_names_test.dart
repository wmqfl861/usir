// SPDX-License-Identifier: AGPL-3.0-only

// How the names of files show: they come from other people, and the ending
// says what a file is, so it must stay in sight.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/features/conversation/file_names.dart';
import 'package:usir_app/features/conversation/l10n/conversation_localizations.dart';
import 'package:usir_app/features/conversation/message_texts.dart';
import 'package:usir_app/generated/usir_error_codes.g.dart';
import 'package:usir_app/shell/languages.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import 'conversations.dart';

void main() {
  /// Shows [child] at a width of [width], in Chinese.
  Future<void> show(WidgetTester tester, double width, Widget child) =>
      tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: supportedLocales,
          localizationsDelegates: UsirFrame.localizationsDelegates,
          home: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(width: width, child: child),
          ),
        ),
      );

  /// What the only text on the screen says.
  String shown(WidgetTester tester) =>
      tester.widget<RichText>(find.byType(RichText)).text.toPlainText();

  test('are cut in the middle, so that the ending stays', () {
    expect(cutFileName('路线图.pdf', 20), '路线图.pdf');
    expect(
      cutFileName('a very long name of a file.docx', 20),
      'a very lon…file.docx',
    );
    // By what a reader takes for one character.
    final family = '👨‍👩‍👧' * 30;
    expect(cutFileName(family, 20), '${'👨‍👩‍👧' * 10}…${'👨‍👩‍👧' * 9}');
  });

  testWidgets('fit into the lines that there are', (tester) async {
    const name = 'the plan for the weekend with every place to meet at.docx';
    await show(tester, 2000, const FileName(name: name));
    expect(shown(tester), name);
    await show(tester, 300, const FileName(name: name, maxLines: 1));
    expect(shown(tester), startsWith('the plan'));
    expect(shown(tester), endsWith('…t at.docx'));
    final one = shown(tester).length;
    // As much of it as goes in.
    await show(tester, 300, const FileName(name: name));
    expect(shown(tester).length, greaterThan(one));
    expect(tester.getSize(find.byType(FileName)).height, greaterThan(20));
  });

  testWidgets('show on one line, without what only looks like an ending', (
    tester,
  ) async {
    // A character that turns the direction: "fdp.exe" would read "exe.pdf".
    await show(tester, 2000, const FileName(name: '照片\n\u202efdp.exe'));
    expect(shown(tester), '照片 fdp.exe');
    for (final name in [null, '', ' \n ']) {
      await show(tester, 2000, FileName(name: name));
      expect(shown(tester), '没有名字的文件');
    }
  });

  test('tell what a file is by their endings', () {
    expect(fileIcon('a.PDF'), Icons.picture_as_pdf_outlined);
    expect(fileIcon('a.pdf.jpg'), Icons.image_outlined);
    expect(fileIcon('a.tar.gz'), Icons.folder_zip_outlined);
    expect(fileIcon('pdf.'), Icons.insert_drive_file_outlined);
    expect(fileIcon(null), Icons.insert_drive_file_outlined);
  });

  test('tell what may say where it was taken', () {
    for (final name in ['a.jpg', 'a.JPEG', 'a.png', 'a.webp', 'a.gif']) {
      expect(isReadablePicture(name), isTrue, reason: name);
      expect(mayTellWhere(name), isFalse, reason: name);
    }
    for (final name in ['a.HEIC', 'a.dng', 'a.mov', 'a.mp4']) {
      expect(isReadablePicture(name), isFalse, reason: name);
      expect(mayTellWhere(name), isTrue, reason: name);
    }
    for (final name in ['a.pdf', 'jpg.zip', 'a']) {
      expect(isReadablePicture(name) || mayTellWhere(name), isFalse);
    }
  });

  test('tell what installs an app, whatever else is in them', () {
    for (final name in [
      'a.apk', 'a.APK', 'a.apks', 'a.apkm', 'a.xapk', //
      'a.jpg.apk', 'a.apk\n', 'a.a\u200bpk', '\u202egpj.a.apk\u202c',
    ]) {
      expect(isInstaller(name), isTrue, reason: name);
    }
    for (final name in ['a.jpg', 'apk.zip', 'a.apk.pdf', '', null]) {
      expect(isInstaller(name), isFalse, reason: name);
    }
  });

  testWidgets('errors with files say what the user can do', (tester) async {
    late BuildContext context;
    await show(
      tester,
      300,
      Builder(
        builder: (inside) {
          context = inside;
          return const SizedBox.shrink();
        },
      ),
    );
    final texts = ConversationLocalizations.of(context);
    const gigabyte = 1024 * 1024 * 1024;
    String quota(String? scope, int? limit) => fileErrorText(
      context,
      UsirError(
        kind: ErrorKind.forbidden,
        code: UsirErrorCodes.mediaQuotaExceeded,
        message: 'mock error for tests',
        params: ErrorParams(scope: scope, limitBytes: limit),
      ),
    );
    expect(quota('community', 2 * gigabyte), contains('社群的文件空间（2 GB）用完了'));
    expect(quota('member', gigabyte), contains('你在这个社群里的文件空间（1 GB）用完了'));
    expect(quota('account', null), startsWith('你的账号的文件空间用完了'));
    // One that this version does not know.
    expect(quota('server', gigabyte), texts.conversationSpaceUnknown);
    expect(quota(null, null), texts.conversationSpaceUnknown);

    for (final code in [
      UsirErrorCodes.mediaTooLarge,
      'USIR_CHAT_FILE_TOO_LARGE',
    ]) {
      String tooLarge(int? limit) => fileErrorText(
        context,
        UsirError(
          kind: ErrorKind.invalidInput,
          code: code,
          message: 'mock error for tests',
          params: ErrorParams(maxBytes: limit),
        ),
      );
      expect(tooLarge(100 * 1024 * 1024), '文件太大了，最大只能 100 MB。');
      expect(tooLarge(null), '文件太大了。');
      expect(tooLarge(0), texts.conversationRouteNoFiles);
    }
    expect(
      fileErrorText(
        context,
        const UsirError(
          kind: ErrorKind.invalidInput,
          code: SystemErrorCodes.fileUnreadable,
          message: 'mock error for tests',
        ),
      ),
      texts.conversationFileUnreadable,
    );
    for (final (code, text) in [
      ('USIR_FILE_EMPTY', texts.conversationFileEmpty),
      ('USIR_MEDIA_CLAIM_EXPIRED', texts.conversationFileExpired),
    ]) {
      final error = UsirError(
        kind: ErrorKind.conflict,
        code: code,
        message: 'mock error for tests',
      );
      expect(fileErrorText(context, error), text, reason: code);
    }
    // Everything else as everywhere.
    expect(fileErrorText(context, offline), contains('连不上服务器'));
  });
}
