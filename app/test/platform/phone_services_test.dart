// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:io';

import 'package:flutter/painting.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/platform/network.dart';
import 'package:usir_app/platform/phone_services.dart';
import 'package:usir_app/shell/system_services.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  const system = MethodChannel('org.usir.app/system');

  late Directory cache;
  final calls = <MethodCall>[];

  /// What the native side does next.
  Object? Function(MethodCall call) answer = (_) => null;

  setUp(() async {
    cache = await Directory.systemTemp.createTemp('usir-phone-services');
    addTearDown(() => cache.delete(recursive: true));
    calls.clear();
    messenger.setMockMethodCallHandler(system, (call) async {
      calls.add(call);
      return answer(call);
    });
    addTearDown(() => messenger.setMockMethodCallHandler(system, null));
  });

  PhoneServices services() => PhoneServices(cache: () async => cache);

  group('files', () {
    test('a new file is not there yet, and no other gets its path', () async {
      final phone = services();
      final paths = await Future.wait([phone.newFile(), phone.newFile()]);
      expect(paths.toSet(), hasLength(2));
      for (final path in paths) {
        expect(path, startsWith(cache.path));
        expect(File(path).existsSync(), isFalse);
        File(path).writeAsStringSync('from the core library');
      }
      await phone.deleteFile(paths.first);
      expect(File(paths.first).existsSync(), isFalse);
      expect(File(paths.last).existsSync(), isTrue);
      // It is gone already.
      await phone.deleteFile(paths.first);
    });

    test('the next start deletes what is left, and nothing else', () async {
      final left = await services().newFile();
      File(left).writeAsStringSync('a backup');
      final other = File('${cache.path}/of the core library')
        ..writeAsStringSync('a picture');

      final path = await services().newFile();
      expect(File(left).existsSync(), isFalse);
      expect(File(path).parent.existsSync(), isTrue);
      expect(other.existsSync(), isTrue);
    });

    test(
      'there is a place for a file after the system emptied the cache',
      () async {
        final phone = services();
        final before = File(await phone.newFile());
        before.parent.deleteSync(recursive: true);
        File(await phone.newFile()).writeAsStringSync('a backup');
      },
    );

    test('the user chooses one, or closes the dialog', () async {
      answer = (_) => 'U社 backup.usirbackup';
      expect(
        await services().pickFile(to: '/cache/1', limit: 100),
        'U社 backup.usirbackup',
      );
      expect(calls.single.arguments, {'to': '/cache/1', 'limit': 100});

      answer = (_) => null;
      expect(await services().pickFile(to: '/cache/1'), isNull);

      answer = (_) => false;
      expect(await services().keepFile('/cache/1', name: 'a'), isFalse);
      expect(calls.last.arguments, {'path': '/cache/1', 'name': 'a'});
    });

    test('the name of a file stays one, whoever chose it', () async {
      answer = (_) => true;
      final long = '${'照片' * 100}.jpeg';
      for (final (name, safe) in [
        ('U社 备份 12-23.usirbackup', 'U社 备份 12-23.usirbackup'),
        ('../../Library/a.txt', '_._.._Library_a.txt'),
        (r'C:\a\b.pdf', 'C__a_b.pdf'),
        ('..', '_.'),
        ('.hidden', '_hidden'),
        ('', '_'),
        ('two\nlines\u0000?.doc', 'two_lines__.doc'),
        (long, '${'照片' * 41}照.jpeg'),
        ('a' * 300, 'a' * 255),
        ('👨‍👩‍👧' * 20, '👨‍👩‍👧' * 14),
      ]) {
        await services().keepFile('/cache/1', name: name);
        expect((calls.last.arguments as Map)['name'], safe, reason: name);
        expect(utf8.encode(safe).length, lessThanOrEqualTo(255));
      }
    });

    test('a picture is added to the photos under its name', () async {
      answer = (_) => true;
      expect(
        await services().savePicture('/cache/1', name: '../a.png'),
        isTrue,
      );
      expect(calls.last.arguments, {'path': '/cache/1', 'name': '_._a.png'});

      answer = (_) => false;
      expect(await services().savePicture('/cache/1', name: 'a.png'), isFalse);
    });

    test('another app opens a file under its name', () async {
      final phone = services();
      final path = await phone.newFile();
      File(path).writeAsStringSync('a report');
      answer = (call) {
        final opened = File(call.arguments as String);
        expect(opened.path, startsWith('${cache.path}/handed/opened/'));
        expect(opened.path, endsWith('/_._Report.pdf'));
        expect(opened.readAsStringSync(), 'a report');
        return true;
      };
      expect(await phone.openFile(path, name: '../Report.pdf'), isTrue);
      final opened = File(calls.single.arguments as String);
      // The page may take the same path for another file.
      expect(File(path).existsSync(), isFalse);
      expect(opened.existsSync(), isTrue);

      await services().newFile();
      expect(opened.existsSync(), isFalse);
    });

    test('a file that no app opens stays where it was', () async {
      final phone = services();
      final path = await phone.newFile();
      File(path).writeAsStringSync('a report');
      answer = (_) => false;
      expect(await phone.openFile(path, name: 'a.apk'), isFalse);
      expect(File(path).readAsStringSync(), 'a report');

      await phone.deleteFile(path);
      await expectLater(
        phone.openFile(path, name: 'a.pdf'),
        throwsA(
          isA<UsirError>()
              .having((e) => e.code, 'code', SystemErrorCodes.fileUnreadable)
              .having((e) => e.message, 'message', isNot(contains(path))),
        ),
      );
    });

    test('the user chooses a picture, or closes the picker', () async {
      answer = (_) => Uint8List.fromList([1, 2, 3]);
      expect(await services().pickPicture(limit: 100), [1, 2, 3]);
      expect(calls.single.arguments, {'limit': 100});

      answer = (_) => null;
      expect(await services().pickPicture(limit: 100), isNull);
    });

    test('the user chooses pictures to send, or closes the picker', () async {
      answer = (_) => null;
      final none = await services().pickPictures(most: 3);
      expect(none.pictures, isEmpty);
      expect((none.unreadable, none.tooMany), (0, 0));

      answer = (call) {
        final [first as String, second as String, _] =
            (call.arguments as Map)['to']! as List<Object?>;
        return {
          'pictures': [
            {'path': first, 'bytes': 7},
            {'path': second, 'bytes': 8},
          ],
          'unreadable': 1,
          'tooMany': 4,
        };
      };
      final chosen = await services().pickPictures(most: 3);
      expect(chosen.pictures.map((picture) => picture.bytes), [7, 8]);
      expect((chosen.unreadable, chosen.tooMany), (1, 4));
      for (final picture in chosen.pictures) {
        expect(picture.path, startsWith(cache.path));
        expect(picture.image, FileImage(File(picture.path)));
      }
    });

    test('writes what the core library is to read', () async {
      final phone = services();
      final path = await phone.writeFile(Uint8List.fromList([1, 2, 3]));
      expect(path, startsWith(cache.path));
      expect(File(path).readAsBytesSync(), [1, 2, 3]);
      await phone.deleteFile(path);
      expect(File(path).existsSync(), isFalse);
    });

    test('says why it cannot write a file, without its path', () async {
      for (final (number, code) in [
        (28, 'USIR_ARCHIVE_STORAGE_FULL'),
        (122, 'USIR_ARCHIVE_STORAGE_FULL'),
        (30, 'USIR_APP_FILE_NOT_WRITTEN'),
      ]) {
        await IOOverrides.runZoned(
          () => expectLater(
            services().writeFile(Uint8List(1)),
            throwsA(
              isA<UsirError>()
                  .having((e) => e.code, 'code', code)
                  .having((e) => e.message, 'message', 'error $number'),
            ),
          ),
          createFile: (path) => _Unwritable(path, number),
        );
      }
    });

    test('says why a file cannot be copied', () async {
      for (final (code, kind) in [
        (SystemErrorCodes.fileTooLarge, ErrorKind.invalidInput),
        (SystemErrorCodes.fileUnreadable, ErrorKind.invalidInput),
        ('USIR_ARCHIVE_STORAGE_FULL', ErrorKind.conflict),
        ('USIR_CLIENT_UNSUPPORTED', ErrorKind.unsupported),
        ('USIR_APP_FILE_NOT_WRITTEN', ErrorKind.internal),
      ]) {
        answer = (_) => throw PlatformException(code: code, message: 'why');
        final failure = UsirError(kind: kind, code: code, message: 'why');
        final phone = services();
        for (final copy in <Future<Object?> Function()>[
          () => phone.pickFile(to: '/cache/1'),
          () => phone.pickPicture(limit: 1),
          () => phone.pickPictures(most: 1),
          () => phone.keepFile('/cache/1', name: 'a'),
          () => phone.savePicture('/cache/1', name: 'a'),
        ]) {
          await expectLater(copy(), throwsA(failure));
        }
      }
    });
  });

  test('keeps the screen on through the channel of the phone', () async {
    const phone = MethodChannel('org.usir.app/phone');
    messenger.setMockMethodCallHandler(phone, (call) async {
      calls.add(call);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(phone, null));
    await services().keepScreenOn(on: true);
    await services().keepScreenOn(on: false);
    expect(calls.map((call) => call.arguments), [true, false]);
  });

  test('knows the answers of the native side', () async {
    for (final check in OwnerCheck.values) {
      answer = (_) => check.name;
      expect(await services().confirmOwner(reason: 'why'), check);
    }
    for (final page in LoginPage.values) {
      answer = (_) => page.name;
      expect(await services().openLoginPage('https://a.example'), page);
    }
    expect(calls.last.arguments, {
      'url': 'https://a.example',
      'website': UsirConstants.websiteDomain,
    });
  });

  group('the dialog of a service', () {
    Future<ServiceAnswer> logIn(LoginService service) =>
        services().logInToService(service, nonce: 'n-1');

    test('gives a token that is made out to the servers', () async {
      answer = (_) => {'token': 'e30.e30.AA'};
      for (final service in LoginService.values) {
        expect(
          await logIn(service),
          isA<ServiceToken>().having((it) => it.idToken, 'it', 'e30.e30.AA'),
        );
      }
      final [google, apple] = calls;
      expect(google.method, 'logInToGoogle');
      expect(google.arguments, {
        'clientId': UsirConstants.googleWebClientId,
        'nonce': 'n-1',
      });
      expect(apple.method, 'logInToApple');
      expect(apple.arguments, 'n-1');
    });

    test('was closed by the user', () async {
      answer = (_) => 'closed';
      expect(await logIn(LoginService.google), isA<ServiceClosed>());
    });

    test('does not work here, for whatever reason', () async {
      for (final failing in <Object? Function(MethodCall)>[
        (_) => 'none',
        (_) => null,
        (_) => throw PlatformException(code: 'error'),
        (_) => throw MissingPluginException(),
      ]) {
        answer = failing;
        expect(await logIn(LoginService.apple), isA<NoServiceComponent>());
      }
    });
  });

  test('a link that opened the app waits until somebody listens', () async {
    const links = EventChannel('org.usir.app/links');
    messenger.setMockStreamHandler(
      links,
      MockStreamHandler.inline(
        onListen: (_, events) => events
          ..success('usir://u#1')
          ..success('usir://u#2'),
      ),
    );
    addTearDown(() => messenger.setMockStreamHandler(links, null));
    expect(services().openedLinks, emitsInOrder(['usir://u#1', 'usir://u#2']));
  });

  test('knows the networks of the native side', () async {
    const network = EventChannel('org.usir.app/network');
    messenger.setMockStreamHandler(
      network,
      MockStreamHandler.inline(
        onListen: (_, events) =>
            NetworkKind.values.map((kind) => kind.name).forEach(events.success),
      ),
    );
    addTearDown(() => messenger.setMockStreamHandler(network, null));
    expect(phoneNetwork(), emitsInOrder(NetworkKind.values));
  });
}

/// A file that the system does not let anyone write.
class _Unwritable extends Fake implements File {
  _Unwritable(this.path, this.number);

  @override
  final String path;

  /// The number of the system's error.
  final int number;

  @override
  Future<File> writeAsBytes(
    List<int> bytes, {
    FileMode mode = FileMode.write,
    bool flush = false,
  }) async => throw FileSystemException('no', path, OSError('no', number));

  @override
  Future<FileSystemEntity> delete({bool recursive = false}) async =>
      throw FileSystemException('it is not there', path);
}
