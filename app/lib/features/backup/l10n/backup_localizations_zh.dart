// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'backup_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class BackupLocalizationsZh extends BackupLocalizations {
  BackupLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get backupPickFile => '选文件';

  @override
  String get backupPickAnother => '点一下，换别的文件';

  @override
  String get backupPassword => '文件的密码';

  @override
  String get backupNewPassword => '密码';

  @override
  String get backupNewPasswordHint => '至少 12 个字符';

  @override
  String get backupNewPasswordFine => '这个密码可以用';

  @override
  String get backupNewPasswordSimple => '太好猜了：不要只用数字，也不要只用一两个字符';

  @override
  String get backupNewPasswordAgain => '再输一遍';

  @override
  String get backupNewPasswordDiffers => '和上面的不一样';

  @override
  String get backupGenerate => '替我生成一个';

  @override
  String get backupGeneratedTitle => '你的密码';

  @override
  String get backupGeneratedHint => '抄下来，或者存进密码管理器。离开这一页就看不到了。';

  @override
  String get backupGenerateAnother => '换一个';

  @override
  String get backupOwnPassword => '自己想一个';

  @override
  String backupTypeBack(int count) {
    return '输入最后 $count 个字符，确认已经记下';
  }

  @override
  String get backupErrorNotABackup => '这不是这个 App 存的文件。请重新选一个。';

  @override
  String get backupErrorWrongPassword => '密码不对。确定没有输错的话，就是文件坏了。';

  @override
  String get backupErrorDamaged => '文件坏了或者不完整，读不出来。';

  @override
  String get backupErrorNewer => '这个文件是更新版本的 App 存的。请更新 App 再打开。';

  @override
  String get backupErrorNoKey => '这个文件里没有密钥身份的密钥。';

  @override
  String get backupErrorWeak => '这个密码太好猜了，请换一个。';

  @override
  String get backupErrorUnreadable => '这个文件读不出来。它要是在网盘里，先下载到手机上再选。';

  @override
  String get backupErrorSecretReused => '这是现在用着的恢复密码，要换一个新的。';
}
