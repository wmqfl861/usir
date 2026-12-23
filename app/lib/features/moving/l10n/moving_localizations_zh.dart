// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'moving_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MovingLocalizationsZh extends MovingLocalizations {
  MovingLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get movingTitle => '把聊天记录带过来';

  @override
  String get movingTakeover =>
      '账号还在另一台手机上。先把聊天记录带过来，再在这里开始用：那时那台手机会退出登录，就不能再从它那里带了。';

  @override
  String get movingBack => '账号登录好了，以前的聊天记录还不在这台手机上。';

  @override
  String get movingNotHeld => '这台手机上没有账号的加密密钥，读不了也发不了加密的消息。用下面的一种办法把它带过来。';

  @override
  String get movingMore => '把以前的聊天记录带到这台手机上。';

  @override
  String get movingWays => '选一种办法';

  @override
  String get movingTakeoverStay => '带过来以前不要关掉 App：关得太久，这次登录会取消。';

  @override
  String get movingFile => '用备份文件';

  @override
  String get movingFileText => '导出以前的聊天记录都在里面。';

  @override
  String get movingFileTakeoverText => '在旧手机的“我的”里导出，再到这里打开。导出以前的聊天记录都在里面。';

  @override
  String get movingFileHere => '导入刚才的备份文件';

  @override
  String movingFileHereText(String date) {
    return '$date 以前的聊天记录都在里面，不用再输密码。';
  }

  @override
  String get movingServer => '从服务器恢复';

  @override
  String get movingServerText => '只有服务器还留着的。两台手机直接传的私聊不在服务器上。';

  @override
  String get movingNone => '这些办法都没有了';

  @override
  String get movingNoneText => '重新设置加密，从现在开始用';

  @override
  String get movingCame => '带过来了。还缺什么的话，再用另一种办法补上。';

  @override
  String get movingIsHere => '已经带过来';

  @override
  String get movingStart => '开始使用';

  @override
  String get movingWithout => '不带聊天记录，直接开始用';

  @override
  String get movingWithoutTitle => '不带聊天记录？';

  @override
  String get movingWithoutText =>
      '那台手机会马上退出登录。它上面的聊天记录留在那里，还能看、能导出，但是不能再直接带到这台手机上。';

  @override
  String get movingWithoutKeys => '加密密钥也还没有带过来：没有它，这台手机读不了也发不了加密的消息，私聊也不行。';

  @override
  String get movingCancel => '取消登录';

  @override
  String get movingCancelTitle => '取消登录？';

  @override
  String get movingCancelText => '账号留在那台手机上，和原来一样。这台手机以前要是没有它的聊天记录，刚才带过来的会删掉。';

  @override
  String get movingLater => '以后再说';

  @override
  String get movingLaterTitle => '先不带过来？';

  @override
  String movingLaterText(String page) {
    return '以后也能做：在“我的”的“$page”里。';
  }

  @override
  String get movingRestoreIntro => '把服务器还留着的消息取回来：社群里的，和经过服务器的私聊。';

  @override
  String get movingRestoreNot => '这些取不回来';

  @override
  String get movingRestoreDirect => '两台手机直接传的消息';

  @override
  String get movingRestoreDirectText => '它们从来不在服务器上，只有旧手机和备份文件里有。';

  @override
  String get movingRestoreOld => '放得太久的消息';

  @override
  String get movingRestoreOldText => '服务器到期就删，私聊往往只留几天。';

  @override
  String get movingRestoreContacts => '你确认过哪些联系人';

  @override
  String get movingRestoreContactsText => '这台手机不知道。以前的私聊会一个一个再问你，当面核对过的要再核对一次。';

  @override
  String get movingRestoreLocked =>
      '把服务器还留着的消息取回来：社群里的，和经过服务器的私聊。它们是加密的，选一种办法打开。';

  @override
  String get movingRecoveryNone => '这个账号没有设过恢复密钥';

  @override
  String movingRecoveryNoneText(String hasPhone) {
    String _temp0 = intl.Intl.selectLogic(hasPhone, {
      'true': '只能在旧手机上确认，或者用备份文件。',
      'other': '只能用备份文件，或者重新设置加密。',
    });
    return '$_temp0';
  }

  @override
  String movingSecret(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '输入恢复密钥',
      'password': '输入恢复密码',
      'other': '输入恢复密钥或者恢复密码',
    });
    return '$_temp0';
  }

  @override
  String movingSecretText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '是设置它的那次，让你抄下来或者存进密码管理器的一长串字符。',
      'password': '是你为换手机设的那个密码，不是登录保护口令。',
      'other': '是你为换手机留的那一个，不是登录保护口令。',
    });
    return '$_temp0';
  }

  @override
  String movingSecretField(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '恢复密钥',
      'password': '恢复密码',
      'other': '恢复密钥或者恢复密码',
    });
    return '$_temp0';
  }

  @override
  String get movingSecretKeyHint => '分大小写，空格可以不输';

  @override
  String get movingRestoreGo => '开始恢复';

  @override
  String get movingOldPhoneGo => '用旧手机确认';

  @override
  String get movingRestoring => '正在从服务器恢复';

  @override
  String get movingRestored => '恢复好了';

  @override
  String get movingRestoredText => '打开聊天和频道时，以前的消息会自己出来。';

  @override
  String get movingRestoredLocked => '以前加密的消息打不开';

  @override
  String get movingRestoredLockedText => '服务器上没有能打开它们的密钥，旧手机或者备份文件里才有。';

  @override
  String get movingErrorKeyMalformed => '这不是完整的恢复密钥：少了几个字符，或者有的写错了。';

  @override
  String get movingErrorSecretWrong => '不对。后来换过恢复密钥或者恢复密码的，要用新的那个。';

  @override
  String get movingErrorIncomplete => '服务器上没有账号的加密密钥，再试一次也没有用。用旧手机或者备份文件。';

  @override
  String get movingErrorMismatch => '服务器上的加密密钥对不上';

  @override
  String get movingErrorMismatchText =>
      '服务器上存着的，和账号现在用的不是同一套。可能有人进了你的账号，重新设置了加密。';

  @override
  String get movingErrorMismatchGo => '看看怎么办';

  @override
  String get movingWait => '到旧手机上确认';

  @override
  String movingWaitText(String strip, String button) {
    return '在旧手机上打开 U社，最上面有一行“$strip”。点它，再点“$button”。';
  }

  @override
  String get movingWaiting => '在等旧手机';

  @override
  String get movingNoPhone => '没有找到旧手机';

  @override
  String get movingNoPhoneText => '账号没有登录在别的手机上，或者那台手机上也没有加密密钥。';

  @override
  String get movingCompare => '图案和顺序都一样吗？';

  @override
  String get movingCompareText => '把两台手机放在一起看，应该是同样的七个图案。画法可能不同，看下面的名字。';

  @override
  String get movingSame => '一样';

  @override
  String get movingDiffers => '不一样';

  @override
  String get movingOther => '再看另一台手机';

  @override
  String movingOtherText(String button) {
    return '在那台手机上也点“$button”。';
  }

  @override
  String get movingGiven => '新手机确认好了';

  @override
  String get movingGivenText => '它有加密密钥了，接下来在它上面做。做完之前，这台手机先别退出登录。';

  @override
  String get movingEnded => '没有确认成';

  @override
  String get movingEndedText => '有一台手机取消了，或者等得太久。什么都没有变。';

  @override
  String get movingAgain => '再试一次';

  @override
  String get movingDiffered => '图案不一样，已经停下';

  @override
  String get movingDifferedText => '可能有人夹在两台手机中间。加密密钥没有交出去。';

  @override
  String get movingDifferedNew => '先别在这个网络里再试。用恢复密钥或者备份文件，或者换一个网络再来。';

  @override
  String get movingDifferedOld => '要是你没有在登录新手机，就是有人进了你的账号。';

  @override
  String get movingDifferedGo => '看看是谁在登录';

  @override
  String get movingPhones => '换手机';

  @override
  String get movingPhonesText =>
      '要换到另一台手机：在那台手机上登录这个账号，再照它上面说的做。做完之前，这台手机先别退出登录。';

  @override
  String get movingAskedStrip => '有一台手机在等你确认';

  @override
  String get movingAsked => '是你在登录新手机吗？';

  @override
  String get movingAskedText => '有一台手机登录了你的账号，请这台手机把加密密钥交给它。交出去以后，它就能看你的全部消息。';

  @override
  String get movingAskedCalled => '有人叫你这样做？';

  @override
  String movingAskedCalledText(String button) {
    return '不管他说自己是谁、为了什么事，都点“$button”：他想看你的全部消息。';
  }

  @override
  String get movingGive => '把加密密钥交给新手机';

  @override
  String get movingMe => '是我，去核对图案';

  @override
  String get movingNotMe => '不是我';

  @override
  String get movingAskedGone => '那台手机不再等了';

  @override
  String get movingAskedGoneText => '它取消了，或者等得太久。是你自己在登录的话，在那台手机上再来一次。';

  @override
  String movingEmoji(String number) {
    String _temp0 = intl.Intl.selectLogic(number, {
      '0': '狗',
      '1': '猫',
      '2': '狮子',
      '3': '马',
      '4': '独角兽',
      '5': '猪',
      '6': '大象',
      '7': '兔子',
      '8': '熊猫',
      '9': '公鸡',
      '10': '企鹅',
      '11': '乌龟',
      '12': '鱼',
      '13': '章鱼',
      '14': '蝴蝶',
      '15': '花',
      '16': '树',
      '17': '仙人掌',
      '18': '蘑菇',
      '19': '地球',
      '20': '月亮',
      '21': '云',
      '22': '火',
      '23': '香蕉',
      '24': '苹果',
      '25': '草莓',
      '26': '玉米',
      '27': '披萨',
      '28': '蛋糕',
      '29': '爱心',
      '30': '笑脸',
      '31': '机器人',
      '32': '帽子',
      '33': '眼镜',
      '34': '扳手',
      '35': '圣诞老人',
      '36': '点赞',
      '37': '雨伞',
      '38': '沙漏',
      '39': '闹钟',
      '40': '礼物',
      '41': '灯泡',
      '42': '书',
      '43': '铅笔',
      '44': '回形针',
      '45': '剪刀',
      '46': '锁',
      '47': '钥匙',
      '48': '锤子',
      '49': '电话',
      '50': '旗子',
      '51': '火车',
      '52': '自行车',
      '53': '飞机',
      '54': '火箭',
      '55': '奖杯',
      '56': '足球',
      '57': '吉他',
      '58': '小号',
      '59': '铃铛',
      '60': '船锚',
      '61': '耳机',
      '62': '文件夹',
      '63': '图钉',
      'other': '',
    });
    return '$_temp0';
  }

  @override
  String get movingWaitingNew => '在等新手机';

  @override
  String get movingVerify => '核对图案';
}
