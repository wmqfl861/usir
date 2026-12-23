// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'security_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class SecurityLocalizationsZh extends SecurityLocalizations {
  SecurityLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get securityLockedTitle => 'U社 已锁定';

  @override
  String get securityLockedText => '用这部手机的指纹、面容或者锁屏密码打开。';

  @override
  String get securityUnlock => '解锁';

  @override
  String get securityUnlockReason => '解锁 U社';

  @override
  String get securityLockUseless => '这部手机没有设锁屏密码，App 锁现在不起作用。';

  @override
  String get securityAppLock => 'App 锁';

  @override
  String get securityAppLockText => '每次打开 App，先用指纹、面容或者锁屏密码解锁。';

  @override
  String get securityAppLockOn => '打开 App 锁';

  @override
  String get securityAppLockOff => '关掉 App 锁';

  @override
  String get securityNoScreenLockTitle => '先给手机设一个锁屏密码';

  @override
  String get securityNoScreenLockText =>
      'App 锁用的就是手机自己的锁屏密码、指纹或者面容，这部手机还没有设。请在手机的设置里设好，再来打开 App 锁。';
}
