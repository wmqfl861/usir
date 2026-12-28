// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:path_provider/path_provider.dart';

import '../core_api/generated/api/auth.dart';
import '../core_api/generated/api/error.dart';
import '../generated/usir_constants.g.dart';
import '../shell/code_camera.dart';
import '../shell/system_services.dart';
import '../shell/voice.dart';
import 'phone.dart';
import 'phone_camera.dart';
import 'phone_voice.dart';

/// What the phone does for the app's pages. The native halves are
/// SystemChannel.kt and SystemChannel.swift.
class PhoneServices implements SystemServices {
  /// Deletes the files that an earlier run has left in [newFile]'s directory,
  /// which is in the app's [cache] directory.
  PhoneServices({
    Future<Directory> Function() cache = getApplicationCacheDirectory,
  }) : _files = _emptyDirectory(cache) {
    // Whoever wants a file hears of it.
    _files.ignore();
  }

  static const _system = MethodChannel('org.usir.app/system');
  static const _links = EventChannel('org.usir.app/links');

  final Future<Directory> _files;
  int _lastFile = 0;

  static Future<Directory> _emptyDirectory(
    Future<Directory> Function() cache,
  ) async {
    final directory = Directory('${(await cache()).path}/handed');
    if (await directory.exists()) await directory.delete(recursive: true);
    return directory;
  }

  @override
  Future<bool> openInBrowser(String url) => _ask('openInBrowser', url);

  @override
  Future<ServiceAnswer> logInToService(
    LoginService service, {
    required String nonce,
  }) async {
    try {
      final answer = await switch (service) {
        LoginService.google => _system.invokeMethod<Object>('logInToGoogle', {
          // The servers take tokens that are made out to it.
          'clientId': UsirConstants.googleWebClientId,
          'nonce': nonce,
        }),
        LoginService.apple => _system.invokeMethod<Object>(
          'logInToApple',
          nonce,
        ),
      };
      return switch (answer) {
        {'token': final String token} => ServiceToken(token),
        'closed' => const ServiceClosed(),
        _ => const NoServiceComponent(),
      };
    } on PlatformException {
      return const NoServiceComponent();
    } on MissingPluginException {
      // Android has no dialog of Apple's, and iOS none of Google's.
      return const NoServiceComponent();
    }
  }

  @override
  Future<LoginPage> openLoginPage(String url) async => LoginPage.values.byName(
    await _ask('openLoginPage', {
      'url': url,
      // Where the answer comes to.
      'website': UsirConstants.websiteDomain,
    }),
  );

  @override
  late final Stream<String> openedLinks = _links
      .receiveBroadcastStream()
      .cast();

  @override
  Future<void> hideScreen({required bool hide}) =>
      _system.invokeMethod('hideScreen', hide);

  @override
  Future<void> hideInRecentApps({required bool hide}) =>
      _system.invokeMethod('hideInRecentApps', hide);

  @override
  Future<void> keepScreenOn({required bool on}) =>
      const Phone().keepScreenOn(on: on);

  @override
  Future<OwnerCheck> confirmOwner({required String reason}) async =>
      OwnerCheck.values.byName(await _ask('confirmOwner', reason));

  @override
  Future<void> copySecret(String text) =>
      _system.invokeMethod('copySecret', text);

  @override
  Future<String> newFile() async {
    // The system empties the cache when the phone runs out of space.
    final directory = await (await _files).create(recursive: true);
    return '${directory.path}/${++_lastFile}';
  }

  @override
  Future<void> deleteFile(String path) async {
    try {
      await File(path).delete();
    } on FileSystemException {
      // It is not there, or the next start deletes it.
    }
  }

  @override
  Future<String?> pickFile({required String to, int? limit}) =>
      _withFile('pickFile', {'to': to, 'limit': limit});

  @override
  Future<Uint8List?> pickPicture({required int limit}) =>
      _withFile('pickPicture', {'limit': limit});

  @override
  Future<ChosenPictures> pickPictures({required int most}) async {
    final to = [for (var i = 0; i < most; i++) await newFile()];
    final answer = await _withFile<Map<Object?, Object?>>('pickPictures', {
      'to': to,
    });
    if (answer == null) return const ChosenPictures();
    final pictures = answer['pictures']! as List<Object?>;
    return ChosenPictures(
      pictures: [
        for (final picture in pictures.cast<Map<Object?, Object?>>())
          ChosenPicture(
            path: picture['path']! as String,
            bytes: picture['bytes']! as int,
            image: FileImage(File(picture['path']! as String)),
          ),
      ],
      unreadable: answer['unreadable']! as int,
      tooMany: answer['tooMany']! as int,
    );
  }

  @override
  Future<String> writeFile(Uint8List bytes) async {
    String? path;
    try {
      path = await newFile();
      await File(path).writeAsBytes(bytes);
      return path;
    } on FileSystemException catch (e) {
      if (path != null) await deleteFile(path);
      // No space, or all of what the user may have, which is another number
      // on Apple's systems. What the system says has the path.
      final code = e.osError?.errorCode;
      throw _failure(
        const {28, 69, 122}.contains(code)
            ? 'USIR_ARCHIVE_STORAGE_FULL'
            : 'USIR_APP_FILE_NOT_WRITTEN',
        'error $code',
      );
    }
  }

  @override
  Future<bool> keepFile(String path, {required String name}) async =>
      (await _withFile<bool>('keepFile', {
        'path': path,
        'name': _fileName(name),
      }))!;

  @override
  Future<bool> savePicture(String path, {required String name}) async =>
      (await _withFile<bool>('savePicture', {
        'path': path,
        'name': _fileName(name),
      }))!;

  @override
  Future<bool> openFile(String path, {required String name}) async {
    final File named;
    try {
      // Other apps may read what is in here, SharedFiles in PhoneChannel.kt.
      final directory = await Directory(
        '${(await _files).path}/opened/${++_lastFile}',
      ).create(recursive: true);
      named = await File(path).rename('${directory.path}/${_fileName(name)}');
    } on FileSystemException catch (e) {
      throw _failure(
        SystemErrorCodes.fileUnreadable,
        'error ${e.osError?.errorCode}',
      );
    }
    final isOpen = await _ask<bool>('openFile', named.path);
    if (!isOpen) await named.rename(path);
    return isOpen;
  }

  @override
  CodeCamera openCamera() => PhoneCamera();

  late final _voice = PhoneVoice();

  @override
  Future<MicrophoneAccess> askForMicrophone() => _voice.askForMicrophone();

  @override
  Future<VoiceRecorder> recordVoice({required String to}) =>
      _voice.record(to: to);

  @override
  VoicePlayer openVoice(Uint8List sound) => _voice.open(sound);

  @override
  Future<bool> openAppSettings() => _ask('openAppSettings');

  /// [name], which somebody else may have chosen, as the name of one file:
  /// without what leads to another directory, what hides a file and what a
  /// memory card does not take, and no longer than a file system takes it. The
  /// ending stays: it says what the file is.
  static String _fileName(String name) {
    final one = name
        .replaceAll(RegExp(r'[\x00-\x1f\x7f/\\:*?"<>|]'), '_')
        .replaceFirst(RegExp(r'^(\.|$)'), '_');
    int size(String text) => utf8.encode(text).length;
    if (size(one) <= 255) return one;
    final ending = RegExp(r'\.[^.]{1,15}$').stringMatch(one) ?? '';
    var room = 255 - size(ending);
    final beginning = one.characters.takeWhile(
      (character) => (room -= size(character)) >= 0,
    );
    return '$beginning$ending';
  }

  static Future<T> _ask<T extends Object>(
    String method, [
    Object? argument,
  ]) async => (await _system.invokeMethod<T>(method, argument))!;

  static Future<T?> _withFile<T>(
    String method,
    Map<String, Object?> arguments,
  ) async {
    try {
      return await _system.invokeMethod<T>(method, arguments);
    } on PlatformException catch (e) {
      throw _failure(e.code, e.message ?? '');
    }
  }

  static UsirError _failure(String code, String message) => UsirError(
    kind: switch (code) {
      'USIR_CLIENT_UNSUPPORTED' => ErrorKind.unsupported,
      // As the core library has it for its own files.
      'USIR_ARCHIVE_STORAGE_FULL' => ErrorKind.conflict,
      SystemErrorCodes.fileTooLarge ||
      SystemErrorCodes.fileUnreadable => ErrorKind.invalidInput,
      _ => ErrorKind.internal,
    },
    code: code,
    message: message,
  );
}
