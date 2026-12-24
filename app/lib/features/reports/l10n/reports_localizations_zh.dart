// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'reports_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class ReportsLocalizationsZh extends ReportsLocalizations {
  ReportsLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get reportsReport => '举报';

  @override
  String reportsMember(String name) {
    return '举报“$name”';
  }

  @override
  String get reportsMessage => '举报这条消息';

  @override
  String get reportsFile => '举报这个文件';

  @override
  String get reportsChoose => '选一个最接近的原因。';

  @override
  String get reportsSpam => '垃圾广告、刷屏';

  @override
  String get reportsScam => '诈骗';

  @override
  String get reportsHarassment => '骚扰、辱骂';

  @override
  String get reportsHate => '仇恨、歧视';

  @override
  String get reportsViolence => '暴力、威胁';

  @override
  String get reportsSexual => '色情内容';

  @override
  String get reportsMinors => '伤害未成年人';

  @override
  String get reportsIllegal => '其他违法内容';

  @override
  String get reportsImpersonation => '冒充别人';

  @override
  String get reportsOther => '其他';

  @override
  String get reportsToAdmins => '交给群主和管理员';

  @override
  String get reportsToAdminsText => '他们看得到是你举报的。被举报的人不会收到。';

  @override
  String get reportsNamesMessage => '举报里只写明是哪条消息，不带消息的内容。他们自己到频道里看。';

  @override
  String get reportsReason => '原因';

  @override
  String get reportsComment => '说明（可以不写）';

  @override
  String get reportsWhat => '说明';

  @override
  String get reportsRecipients => '会交给';

  @override
  String get reportsComma => '、';

  @override
  String get reportsSend => '提交举报';

  @override
  String get reportsNobody => '没有人能收到这份举报';

  @override
  String get reportsNobodyText => '除了你和被举报的人，这个社群没有别的群主和管理员。你可以拉黑对方，或者退出这个社群。';

  @override
  String get reportsNobodyOwner => '你是群主，这个社群没有别的管理员。你可以自己处理：在成员资料里能禁言、移出和拉黑。';

  @override
  String get reportsTooMany => '你一天里在这个社群举报了太多次。过一天再试。';

  @override
  String get reportsNotFound => '找不到被举报的人或消息了，可能刚刚离开或者撤回。';

  @override
  String get reportsMine => '我的举报';

  @override
  String get reportsMineText => '你在这里举报过谁，送到了没有';

  @override
  String get reportsMineNone => '没有举报';

  @override
  String get reportsMineNoneText => '你在这个社群举报的人和消息会列在这里，留 30 天。';

  @override
  String reportsMessageOf(String name) {
    return '“$name”的消息';
  }

  @override
  String get reportsMessageUnknown => '不知道是谁发的消息';

  @override
  String get reportsOut => '已经发出';

  @override
  String get reportsOutText => '还没有人的手机确认收到。这台手机会接着送，最多一个星期。';

  @override
  String get reportsNotOut => '还没有送出去';

  @override
  String get reportsNotOutText => '连上网以后，这台手机会自己送，最多一个星期。';

  @override
  String get reportsNotOutHeld => '现在还不能交给任何人，原因在下面。';

  @override
  String get reportsArrived => '已经送到';

  @override
  String get reportsArrivedText => '至少有一个人的手机收到了。对方看过没有，App 不知道。';

  @override
  String get reportsUnanswered => '一个星期没有人确认收到';

  @override
  String get reportsUnansweredText => '这台手机不再送了。群主和管理员可能很久没有打开 U社。';

  @override
  String get reportsAsks => '有人没有收到，要你看一下';

  @override
  String get reportsGoesTo => '交给谁';

  @override
  String get reportsSent => '已送出，还没有确认收到';

  @override
  String get reportsHasIt => '手机收到了';

  @override
  String get reportsHeldBack => '没有交给对方';

  @override
  String reportsHeldBackFrom(String name) {
    return '没有交给“$name”';
  }

  @override
  String get reportsIdentityChanged =>
      '对方的加密身份变了。可能是换了手机，或者重新设置了加密，也可能有人在冒充。先想办法问清楚，你确认以后才会交给对方。';

  @override
  String get reportsIdentityLost =>
      '你和对方私聊过，可是这台手机不记得对方当时的身份，比如聊天是从服务器恢复的。先想办法问清楚，你确认以后才会交给对方。';

  @override
  String get reportsIdentityNotSetUp => '对方还没有设置好加密，收不了举报。对方设好以后，这台手机会自己送过去。';

  @override
  String get reportsIdentityUpdating => '对方正在更换密钥，一般几秒钟就好。之后这台手机会自己送过去。';

  @override
  String get reportsIdentityUnproven =>
      '对方还拿不出身份证明，可能是对方的 App 还没有联网补上。补上以后，这台手机会自己送过去。当面扫对方手机上的二维码核对也可以。';

  @override
  String get reportsIdentityWarning =>
      '服务器给出的身份证明不对，有人可能在冒充对方。当面扫对方手机上的二维码，核对通过以后才会交给对方。';

  @override
  String get reportsConfirmText => '确认以后，这份举报会交给现在的这个身份。还没有问过，就先不要确认。';

  @override
  String get reportsChangedAgain => '刚才对方的身份又变了，举报还没有交给对方。问清楚以后再确认一次。';

  @override
  String get reportsConfirmLater => '现在还不能确认，过一会儿再试。';

  @override
  String get reportsForget => '删除这份举报';

  @override
  String get reportsForgetSure => '删除这份举报？';

  @override
  String get reportsForgetText => '只从这台手机上删除，已经收到的人那里还有。';

  @override
  String get reportsForgetPending => '这台手机不再送它。已经收到的人那里还有。';

  @override
  String get reportsForgotten => '已删除';

  @override
  String get reportsReceived => '收到的举报';

  @override
  String get reportsReceivedText => '成员举报的人和消息';

  @override
  String reportsToDo(int count) {
    return '$count 份举报没有处理';
  }

  @override
  String get reportsOpen => '没有处理';

  @override
  String get reportsDone => '处理完了';

  @override
  String get reportsReceivedNone => '没有举报';

  @override
  String get reportsReceivedNoneText => '成员举报别人或者消息以后，会列在这里，留 30 天。';

  @override
  String reportsBy(String name) {
    return '“$name”举报的';
  }

  @override
  String reportsReasonWith(String reason, String comment) {
    return '$reason：$comment';
  }

  @override
  String get reportsReported => '被举报的';

  @override
  String get reportsReporter => '举报人';

  @override
  String get reportsDealHere => '点名字打开成员资料，在那里可以禁言、移出或者拉黑。';

  @override
  String get reportsLeft => '已离开';

  @override
  String get reportsWhen => '举报时间';

  @override
  String get reportsSeeMessage => '看这条消息';

  @override
  String get reportsSeeFile => '看这个文件';

  @override
  String reportsInChannel(String name) {
    return '在频道“$name”里';
  }

  @override
  String get reportsChannelGone => '消息所在的频道已经删除了';

  @override
  String get reportsReportedFile => '被举报的文件';

  @override
  String get reportsFileGone => '找不到这个文件了';

  @override
  String get reportsFileGoneText => '可能已经删除，或者还没有传到这台手机上。';

  @override
  String get reportsUnconfirmed => '只有举报人这么说';

  @override
  String get reportsUnconfirmedText =>
      '这台手机和服务器上都找不到这条消息，可能已经撤回。有没有这条消息，是谁发的，都只有举报人这么说。';

  @override
  String get reportsMarkDone => '标为处理完';

  @override
  String get reportsMarkedDone => '已标为处理完';

  @override
  String get reportsMarkOpen => '改回没有处理';

  @override
  String get reportsMarkText => '群主和每个管理员都各自收到一份。这个标记只在这台手机上，别人看不到。';

  @override
  String get reportsGone => '这份举报已经不在这里了';

  @override
  String get reportsGoneText => '举报留 30 天，之后从这台手机上删除。';
}
