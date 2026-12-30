// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'common_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class CommonLocalizationsZh extends CommonLocalizations {
  CommonLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get commonAppName => 'U社';

  @override
  String get commonLoading => '正在加载';

  @override
  String get commonRetry => '重试';

  @override
  String get commonNext => '下一步';

  @override
  String get commonDone => '完成';

  @override
  String get commonCopied => '已复制';

  @override
  String get commonShowSecret => '显示';

  @override
  String get commonHideSecret => '隐藏';

  @override
  String commonStep(int step, int count) {
    return '第 $step 步，共 $count 步';
  }

  @override
  String get commonYesterday => '昨天';

  @override
  String commonWaitSeconds(int count) {
    return '$count 秒';
  }

  @override
  String commonWaitMinutes(int count) {
    return '$count 分钟';
  }

  @override
  String commonWaitHours(int count) {
    return '$count 小时';
  }

  @override
  String commonWaitDays(int count) {
    return '$count 天';
  }

  @override
  String get commonErrorNetwork => '连不上服务器。请检查网络，再试一次。';

  @override
  String get commonErrorCertificateDate =>
      '连不上服务器。请看看手机的日期和时间对不对。要是没有错，就是服务器的证书过期了，请过一会儿再试。';

  @override
  String get commonErrorUnavailable => '服务器暂时不能处理，请稍后再试。';

  @override
  String commonErrorUnavailableWait(String wait) {
    return '服务器暂时不能处理，请 $wait后再试。';
  }

  @override
  String get commonErrorRateLimited => '操作太频繁了，请稍后再试。';

  @override
  String commonErrorRateLimitedWait(String wait) {
    return '操作太频繁了，请 $wait后再试。';
  }

  @override
  String get commonErrorUnauthorized => '登录已经失效，请重新登录。';

  @override
  String get commonErrorForbidden => '这个账号不能这样做。';

  @override
  String get commonErrorSuspended => '服务器的运营者暂停了你的账号，现在不能这样做。';

  @override
  String get commonErrorNotFound => '没有找到，可能已经被删除。';

  @override
  String get commonErrorConflict => '情况有变化，没有成功。请看过现在的状态再试。';

  @override
  String get commonErrorInvalidInput => '填写的内容不符合要求，请检查后再试。';

  @override
  String get commonErrorUnsupported => '这个版本的 App 还不支持，请更新后再试。';

  @override
  String get commonErrorCancelled => '已取消。';

  @override
  String get commonErrorTimeout => '等了太久没有结果。请再试一次。';

  @override
  String get commonErrorResting =>
      '这台手机暂时不收发消息，所以现在做不了。要是聊天记录已经传到新手机，请去那边做；不然就过一会儿再试。';

  @override
  String commonErrorInternal(String code) {
    return 'App 出错了，请再试一次。错误代码：$code';
  }

  @override
  String get commonErrorStorageFull => '手机的存储空间不够了，这次什么也没有保存。请先清理出一些空间。';

  @override
  String get commonErrorArchiveKeyMissing =>
      '手机上有聊天记录，但是打开它的密钥不在了，常见的原因是记录从另一台手机复制过来。记录没有改动，也没有删除。可以用备份文件或恢复密钥找回。';

  @override
  String get commonErrorArchiveUnreadable =>
      '手机上的聊天记录有一部分读不出来，文件可能损坏了。其余的记录没有改动。';

  @override
  String get commonErrorArchiveTooNew =>
      '手机上的聊天记录是更新版本的 App 写的，这个版本打不开。请更新 App，记录没有改动。';

  @override
  String get commonErrorArchiveBusy => '聊天记录正在被占用，这次没有保存。请再试一次。';

  @override
  String get commonErrorPhoneLocked => '刚才手机锁着，读不到存在手机里的密钥。请再试一次。';

  @override
  String get commonErrorSecretLost =>
      '存在这台手机里的一把密钥坏了，再试也读不出来。聊天记录可以用备份文件或恢复密钥找回。';

  @override
  String get commonErrorOtherServer => '对方的服务器现在没有回应。请过一会儿再试，也看看账号 ID 有没有写错。';

  @override
  String get commonNoBrowser => '手机上没有能打开网页的 App，请用别的设备打开这个地址';

  @override
  String get commonOpenSettings => '打开手机的设置';

  @override
  String get commonNoSettings => '打不开手机的设置，请自己到设置里找到 U社。';

  @override
  String get commonErrorFileNotWritten => '文件没有存成。再试一次，或者换个地方存。';

  @override
  String get commonOperatorWords => '运营者写给你的话';

  @override
  String get commonOperatorNeeds =>
      '运营者用不着你的 12 个词、密钥文件、恢复密钥、恢复密码、登录保护口令和验证码。谁来要，都不要给。';
}
