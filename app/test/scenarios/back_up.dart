// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios "write a backup file, look at what is in it, and log in with
// it on another phone", "bring everything back with a backup file" and "write
// down the contacts and communities", run against the mock core (test/) and on
// the phones, on the mock core and on the real one with a real server
// (integration_test/).

import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import 'email_sign_up.dart';
import 'log_out.dart';
import 'messages.dart';
import 'see_own_account.dart';

const _password = 'seven boats at midnight';

/// A phone whose dialogs for files need nobody, for the tests with the real
/// core library, which reads and writes real files: the user keeps each file
/// that the app hands out, and chooses the one that they kept last.
class FilesOnPhone extends NoSystemServices {
  /// The files of the app and those of the user are in [_dir].
  FilesOnPhone(this._dir);

  final Directory _dir;
  int _newFiles = 0;
  File? _kept;

  /// The file that the user kept last, as a text.
  String get keptText => _kept!.readAsStringSync();

  /// The file of the picture that the user chooses; without one they close
  /// the picker.
  Uint8List? picture;

  /// The picture that the user has added to their photos last.
  Uint8List? photo;

  /// Has the user keep a file [name] with [text] in it that comes from
  /// elsewhere.
  void keepText(String name, String text) =>
      _kept = File('${_dir.path}/$name')..writeAsStringSync(text);

  @override
  Future<String> newFile() async => '${_dir.path}/new-${++_newFiles}';

  @override
  Future<void> deleteFile(String path) async {
    final file = File(path);
    if (file.existsSync()) file.deleteSync();
  }

  @override
  Future<bool> keepFile(String path, {required String name}) async {
    _kept = File(path).copySync('${_dir.path}/$name');
    return true;
  }

  @override
  Future<String?> pickFile({required String to, int? limit}) async {
    final kept = _kept?.copySync(to);
    return kept == null ? null : _kept!.uri.pathSegments.last;
  }

  @override
  Future<Uint8List?> pickPicture({required int limit}) async => picture;

  @override
  Future<ChosenPictures> pickPictures({required int most}) async =>
      switch (picture) {
        null => const ChosenPictures(),
        final bytes => ChosenPictures(
          pictures: [
            ChosenPicture(
              path: await writeFile(bytes),
              bytes: bytes.length,
              image: MemoryImage(bytes),
            ),
          ],
        ),
      };

  @override
  Future<bool> savePicture(String path, {required String name}) async {
    photo = File(path).readAsBytesSync();
    return true;
  }

  @override
  Future<String> writeFile(Uint8List bytes) async {
    final path = await newFile();
    File(path).writeAsBytesSync(bytes);
    return path;
  }
}

/// Writes a backup file of the account that the shell shows and keeps it on
/// the phone. Then opens it: the app knows that it is the user's own, and what
/// is in it can be read apart from the account, which [read] does, if given.
Future<void> backUp(
  WidgetTester tester, {
  Future<void> Function()? read,
}) async {
  await _export(tester, isWhole: true);
  await _open(tester, says: '只导入自己导出的文件', read: read);
}

/// Logs out of the account that the shell shows, which has no key identity,
/// and keeps its messages. Then does the same as [backUp]: the app says before
/// and after that this file can only be read.
Future<void> backUpAfterLogOut(
  WidgetTester tester, {
  Future<void> Function()? read,
}) async {
  await _tap(tester, 'tab.me');
  await scrollTo(tester, find.byKey(const Key('me.logOut')));
  await _tap(tester, 'me.logOut');
  await _tap(tester, 'messages.keep');
  await _tap(tester, 'logOut.go');
  await pumpUntilFound(tester, find.byKey(const Key('banner.readOnly')));

  await _export(tester, isWhole: false);
  await _open(tester, says: '这份文件只能打开来看', read: read);
}

/// Writes so many [contacts] and [communities] of the account that the shell
/// shows into a text, which the user keeps. Begins and ends on the tabs.
Future<void> writeContacts(
  WidgetTester tester, {
  required int contacts,
  required int communities,
}) async {
  await _tap(tester, 'tab.me');
  await scrollTo(tester, find.byKey(const Key('me.backup')));
  await _tap(tester, 'me.backup');
  await _tap(tester, 'backup.contacts');
  await _tap(tester, 'contacts.go');
  final saved = '存好了：$contacts 个联系人，$communities 个社群';
  await pumpUntilFound(tester, find.text(saved));
  await _tap(tester, 'contacts.done');
  await _back(tester);
}

/// Finds [messages] in the private chat with [name], in the backup file that
/// is open to be read, and goes back to its chats.
Future<void> readChat(
  WidgetTester tester, {
  required String name,
  required List<String> messages,
}) async {
  await tapWhenFound(tester, find.text(name));
  for (final message in messages) {
    await findMessage(tester, message);
  }
  await _back(tester);
}

/// Logs in with the file that the user kept last, which has the key of a key
/// identity in it, on a phone without an account. Brings nothing else along.
Future<void> logInWithBackup(WidgetTester tester) async {
  await _tap(tester, 'welcome.backup');
  await _openFile(tester);
  await _tap(tester, 'backup.logIn');
  await _tap(tester, 'keyFile.logIn');
  await _tap(tester, 'moving.start');
  await _tap(tester, 'dialog.confirm');
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
}

/// Logs out of the account that the shell shows, which logs in with [address],
/// and deletes everything that the phone has of it. Then logs in again, with
/// the [code] from the new message, and brings all that back with the file that
/// the user kept last, one of [backUp]. For the contacts it is the same account
/// as before: the QR code says so.
Future<void> comeBackWithBackup(
  WidgetTester tester, {
  required String address,
  required Future<String> Function() code,
}) async {
  final before = await seeOwnCode(tester);
  await logOutAndDelete(tester);
  await goOnWithEmail(tester, address: address, code: code);
  await _tap(tester, 'moving.file');
  await _openFile(tester);
  await _tap(tester, 'backup.import');
  await _tap(tester, 'backup.done');
  await _tap(tester, 'moving.start');
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  expect(await seeOwnCode(tester), before);
}

/// Writes the file, from the tabs on, and ends up on the page about backups.
/// The app says there before whether the file [isWhole], or has no keys.
Future<void> _export(WidgetTester tester, {required bool isWhole}) async {
  await _tap(tester, 'tab.me');
  await scrollTo(tester, find.byKey(const Key('me.backup')));
  await _tap(tester, 'me.backup');
  await _tap(tester, 'backup.export');
  for (final field in ['newPassword.typed', 'newPassword.again']) {
    await typeWhenFound(tester, find.byKey(Key(field)), _password);
  }
  final notWhole = find.text('这份文件以后只能看，不能导入', skipOffstage: false);
  if (isWhole) {
    expect(notWhole, findsNothing);
  } else {
    await pumpUntilFound(tester, notWhole);
  }
  await _tap(tester, 'export.go');
  await _tap(tester, 'export.keep');
  await _tap(tester, 'export.done');
}

/// Opens the file that the user kept last, of which the app [says] whose it
/// is, and reads it. Then goes back to the tabs.
Future<void> _open(
  WidgetTester tester, {
  required String says,
  Future<void> Function()? read,
}) async {
  await _tap(tester, 'backup.open');
  await _openFile(tester);
  await pumpUntilFound(tester, find.text(says));
  await _tap(tester, 'backup.read');
  await pumpUntilFound(tester, find.byKey(const Key('archive.banner')));
  await read?.call();
  for (var page = 0; page < 4; page++) {
    await _back(tester);
  }
}

Future<void> _openFile(WidgetTester tester) async {
  await _tap(tester, 'file.pick');
  await typeWhenFound(
    tester,
    find.byKey(const Key('file.password')),
    _password,
  );
  await _tap(tester, 'file.open');
}

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));

Future<void> _back(WidgetTester tester) async {
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
