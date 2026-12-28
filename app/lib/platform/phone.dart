// SPDX-License-Identifier: AGPL-3.0-only

// What the phone does for the app's pages that neither Flutter nor its
// plugins do. The native halves are PhoneChannel.kt and PhoneChannel.swift.

import 'package:flutter/services.dart';

/// Which phone and system the app runs on, for the results that testers hand
/// over. Nothing in it tells two phones of one model apart.
class PhoneModel {
  const PhoneModel({
    required this.model,
    required this.system,
    required this.kernel,
    this.keyInHardware,
  });

  /// The maker's name for the model, such as `iPhone14,5`.
  final String model;

  /// The system and its version, such as `Android 14`.
  final String system;

  /// The version of the kernel, which Android phones keep for years.
  final String kernel;

  /// Whether the phone's secure hardware keeps the key of the core library's
  /// secrets. Null where the system does not say, as on every iPhone.
  final bool? keyInHardware;
}

/// The phone. Tests have their own.
class Phone {
  const Phone();

  static const _channel = MethodChannel('org.usir.app/phone');

  /// Which one it is.
  Future<PhoneModel> model() async {
    final answer = (await _channel.invokeMapMethod<String, String>('model'))!;
    return PhoneModel(
      model: answer['model']!,
      system: answer['system']!,
      kernel: answer['kernel']!,
      keyInHardware: await _channel.invokeMethod<bool>('keyInHardware'),
    );
  }

  /// How long ago the system started the app. Null when it did so long before
  /// the user opened it, as iOS does at times to be quicker.
  Future<Duration?> sinceStart() async {
    final ms = await _channel.invokeMethod<int>('sinceStart');
    return ms == null ? null : Duration(milliseconds: ms);
  }

  /// Keeps the screen on while the app is in front, or no longer does.
  Future<void> keepScreenOn({required bool on}) =>
      _channel.invokeMethod<void>('keepScreenOn', on);

  /// Lets the user hand the file at [path] to another app. The file has to be
  /// in [sharedDirectory] of the app's cache; only that one is open to other
  /// apps, one file at a time.
  Future<void> share(String path) => _channel.invokeMethod<void>('share', path);

  /// The name of the directory for [share], in the cache directory.
  static const sharedDirectory = 'shared';

  /// Lets the user see what the home screen makes of [number] unread messages:
  /// shows a notice that stands for so many, and puts the number on the app's
  /// icon, as for real ones. With 0 both are gone. Returns whether the user
  /// allows notices. Android only; the native half is in PushChannel.kt.
  Future<bool> tryNumber(int number) async {
    const push = MethodChannel('org.usir.app/push');
    if (await push.invokeMethod<bool>('allow') != true) return false;
    await push.invokeMethod<void>('tryNumber', number);
    return true;
  }
}
