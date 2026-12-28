// SPDX-License-Identifier: AGPL-3.0-only

// BackupApi against the core library built for this machine (`cargo build
// -p usir-ffi` in core/ first), without an account and without a server: a
// file is opened, read and written once more. What only an account can do
// has its tests in core/usir-ffi/ and core/usir-core/. A key file is opened
// in security_test.dart.
@Tags(['host-core'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 30);
const _password = 'correct horse battery';

/// The files that every implementation of the format has to read.
final _vectors = File('../contracts/testvectors/backup/file.json');

/// The account that they are of, and when they were written.
const _user = '@krimxj7okfvp6ybt7wjz2nqrmze2p2eia:hs1.usir.test';
const _created = 1797465600000;

/// The QR code of a new phone, one of those in the test vectors of links.
const _migrationCode =
    'usir://m#1/@uavoakkg7ukj2yunv:hs2.usir.test/ZYXWVUTSRQPONMLK/'
    'mGWPHkXub8zI7gx_sj3vc-QG9H2niutEZL-MpXRoS0Q/'
    'P-1urrCSQcTvsxcx5C_hRmMg4eA-r5uLFfv_OOwuZZc/BAoAAAfHOA';

Matcher _fails(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

/// What the messages of a conversation of [archive] say.
Future<List<MessageContent>> _contents(
  ReadOnlyArchive archive,
  String conversationId,
) async {
  final conversation = await archive.openConversation(
    conversationId: conversationId,
  );
  final window = await conversation.openWindow(
    start: const WindowStart.latest(),
  );
  final first = await window.items().first.timeout(_wait);
  return [
    for (final item in (first.single as TimelineDiff_Reset).items)
      if (item case TimelineItem_Message(:final message)) message.content,
  ];
}

/// How many bytes the files of messages in a conversation of [archive] have, as
/// the user saves them to [dir]; null for those that are not there.
Future<List<int?>> _saved(
  ReadOnlyArchive archive,
  String conversationId,
  Directory dir,
) async {
  final conversation = await archive.openConversation(
    conversationId: conversationId,
  );
  final sizes = <int?>[];
  for (final id in ['m1', 'm2']) {
    final file = File('${dir.path}/saved');
    try {
      await conversation.exportAttachment(messageId: id, path: file.path);
      sizes.add(await file.length());
      await file.delete();
    } on UsirError catch (error) {
      expect(error.kind, ErrorKind.notFound);
      sizes.add(null);
    }
  }
  return sizes;
}

void main() {
  setUpAll(loadHostCore);

  late BackupApi backup;
  late Directory dir;
  setUp(() async {
    dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);
    backup = core.backup();
  });

  test('a file is read and written once more without an account', () async {
    final vectors = jsonDecode(await _vectors.readAsString());
    final samples = (vectors['samples'] as List).cast<Map<String, dynamic>>();
    final sample = samples.singleWhere((sample) => sample['id'] == 'complete');
    final path = '${dir.path}/U.usir';
    final password = sample['password'] as String;
    await File(path).writeAsBytes(base64Decode(sample['file_base64']));

    await expectLater(
      backup.openBackup(path: path, password: _password),
      _fails('USIR_BACKUP_WRONG_PASSWORD', ErrorKind.invalidInput),
    );
    final file = await backup.openBackup(path: path, password: password);
    const info = BackupInfo(
      userId: _user,
      createdAtMs: _created,
      keyFile: false,
      origin: BackupOrigin.unknown,
      canLogIn: true,
    );
    expect(file.info(), info);
    // It takes an account to import it, and to tell whose it is.
    await expectLater(
      file.importIntoAccount(acceptDamaged: false),
      _fails('USIR_BACKUP_NOT_OWN', ErrorKind.forbidden),
    );
    await expectLater(
      file.checkOrigin(),
      _fails('USIR_CLIENT_NO_SESSION', ErrorKind.unauthorized),
    );

    final archive = await (await file.openReadOnly()).wait().timeout(_wait);
    expect(archive.info(), info);
    expect(
      archive.missing(),
      const MissingParts(damaged: false, leftOut: 0, needsUpdate: false),
    );
    final chat = (await archive.conversations()).single;
    expect(chat.kind, ArchivedKind.chat);
    expect(chat.lastActivityAtMs, _created + 2);
    const contents = [
      MessageContent.text(text: '你好 👋', mentions: []),
      MessageContent.text(text: 'hello', mentions: []),
    ];
    expect(await _contents(archive, chat.conversationId), contents);

    // The app deletes its copy of what the user chose.
    await File(path).delete();
    expect(await _saved(archive, chat.conversationId, dir), [7, 5]);

    final copy = '${dir.path}/copy.usir';
    Future<TransferTask> export(String password, {bool withFiles = true}) =>
        archive.exportAgain(
          path: copy,
          password: password,
          withFiles: withFiles,
        );
    await expectLater(
      export('123456789012'),
      _fails('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    for (final (withFiles, sizes) in [
      (true, [7, 5]),
      (false, [null, null]),
    ]) {
      final writing = await export(_password, withFiles: withFiles);
      final report = await writing.wait().timeout(_wait);
      expect((report.conversations, report.messages), (1, 2));
      expect(report.files, withFiles ? 2 : 0);

      final written = await backup.openBackup(path: copy, password: _password);
      expect(written.info().userId, _user);
      // It can only be read.
      expect(written.info().canLogIn, isFalse);
      final again = await (await written.openReadOnly()).wait().timeout(_wait);
      expect(await _contents(again, chat.conversationId), contents);
      expect(await _saved(again, chat.conversationId, dir), sizes);
      await File(copy).delete();
    }
  });

  test('the other functions fail as the caller can catch', () async {
    final path = '${dir.path}/backup';
    await expectLater(
      backup.openBackup(path: path, password: _password),
      _fails('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    // One after the other: an error that nobody waits for yet ends the test.
    for (final needsAccount in <Future<Object?> Function()>[
      () =>
          backup.exportBackup(path: path, password: _password, withFiles: true),
      backup.backupHasKeys,
      () => backup.exportContacts(
        path: path,
        words: const ContactsWords(title: '', contacts: '', communities: ''),
      ),
      () => backup.restoreFromServer(secret: _password),
      () => backup.sendToNewPhone(link: _migrationCode),
    ]) {
      await expectLater(
        needsAccount(),
        _fails('USIR_CLIENT_NO_SESSION', ErrorKind.unauthorized),
      );
    }
    // This phone is taking no account over.
    await expectLater(
      backup.receiveFromOldPhone(),
      _fails('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await expectLater(
      backup.sendToNewPhone(link: 'usir://m#'),
      _fails('USIR_LINK_MALFORMED', ErrorKind.invalidInput),
    );
    expect(File(path).existsSync(), isFalse);
  });
}
