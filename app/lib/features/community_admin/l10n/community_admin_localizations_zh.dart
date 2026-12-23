// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'community_admin_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class CommunityAdminLocalizationsZh extends CommunityAdminLocalizations {
  CommunityAdminLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get adminManage => '管理社群';

  @override
  String adminToDo(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString 件事等你处理',
    );
    return '$_temp0';
  }

  @override
  String get adminApplications => '入群申请';

  @override
  String get adminApplicationsNone => '没有等着审核的申请';

  @override
  String get adminApplicationsNoneText => '有人申请加入的时候，“消息”页会提醒你。';

  @override
  String get adminApplicationsOff => '现在不能审核申请';

  @override
  String get adminApplicationsOffText => '只有加入方式是“申请后审核”的社群才有申请，由群主和管理员审核。';

  @override
  String get adminApproveGives =>
      '你同意以后，这部手机会把群公告、群文件和还没到期的聊天消息交给对方，对方看得到加入之前的内容。';

  @override
  String get adminApproveGivesLess =>
      '你同意以后，这部手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。';

  @override
  String get adminTakesTime => '邀请要一个频道一个频道地发，有时要几分钟。你不用等在这一页，它会接着发。';

  @override
  String get adminAnswer => '回答';

  @override
  String get adminNoAnswer => '没有回答';

  @override
  String get adminApprove => '同意';

  @override
  String get adminReject => '拒绝';

  @override
  String get adminApproved => '已同意，邀请都发出去了。';

  @override
  String get adminRejected => '已拒绝。';

  @override
  String get adminApplicationGone => '这份申请已经不在了。对方撤回了，或者别的管理员处理过了。';

  @override
  String adminRejectHeading(String name) {
    return '拒绝“$name”的申请';
  }

  @override
  String get adminRejectText => '对方会知道没有通过。没有拉黑的话，以后还可以再申请。';

  @override
  String get adminReason => '理由（可以不写）';

  @override
  String get adminReasonSeen => '对方看得到。理由不加密，经手的服务器也看得到。';

  @override
  String get adminPreparing => '正在准备邀请';

  @override
  String get adminInLine => '在排队，前面还有别人的邀请没发完';

  @override
  String get adminSendingSpace => '正在邀请进社群';

  @override
  String get adminSendingChannels => '正在发各个频道的邀请';

  @override
  String get adminSendingWait => '服务器要求等一会儿，到时候会接着发';

  @override
  String adminSendingCount(int done, int total) {
    final intl.NumberFormat doneNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String doneString = doneNumberFormat.format(done);
    final intl.NumberFormat totalNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String totalString = totalNumberFormat.format(total);

    return '$doneString / $totalString';
  }

  @override
  String get adminStop => '停止';

  @override
  String get adminStopped => '停下来了。社群的邀请已经发出去，有的频道还没有。';

  @override
  String get adminPartly => '社群的邀请发出去了，有的频道还没有';

  @override
  String get adminPartlyGoesOn => '这部手机过一会儿会接着发，不用你做什么。';

  @override
  String get adminGoOn => '接着发';

  @override
  String get adminIdentityChangedText =>
      '可能是对方换了手机，或者重新设置了加密，也可能有人在冒充。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。';

  @override
  String get adminIdentityLostText =>
      '你和对方私聊过，可是这部手机不记得对方当时的身份，比如聊天是从服务器恢复的。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。';

  @override
  String get adminIdentityNotSetUpText => '对方登录 U社 以后，App 会自己设好。到时候再试一次。';

  @override
  String get adminIdentityUpdatingText => '一般几秒钟就好。过一分钟再试一次。';

  @override
  String get adminIdentityRefusedText =>
      '服务器给出的身份证明不对，有人可能在冒充对方。请当面扫对方手机上的二维码核对。核对之前，社群的内容不会交给对方。';

  @override
  String get adminConfirmText => '确认以后，社群的内容会交给现在的这个身份。还没有当面或者打电话问过，就先不要确认。';

  @override
  String get adminErrorBanned => '对方被这个社群拉黑了，要先解除拉黑。';

  @override
  String get adminErrorBudget => '今天能交出去的历史消息到了服务器的上限。';

  @override
  String get adminErrorLeft => '对方已经不在这个社群里了。';

  @override
  String get adminErrorNobody => '找不到这个账号。';

  @override
  String get adminInvite => '邀请成员';

  @override
  String get adminInviteRowText => '扫对方的二维码，或者粘贴对方的链接';

  @override
  String get adminInviteHint => '请对方打开“我的”里的“我的二维码”给你扫，也可以让对方把链接发给你。';

  @override
  String adminInviteOther(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': '这不是账号的二维码',
      'other': '这不是账号的链接',
    });
    return '$_temp0';
  }

  @override
  String get adminInviteOtherText => '邀请谁，就用谁自己的二维码或链接，在对方手机的“我的”里。';

  @override
  String get adminInviteOff => '现在不能邀请成员';

  @override
  String get adminInviteOffText => '只有群主和管理员能邀请。';

  @override
  String get adminIsMember => '对方已经在这个社群里了。';

  @override
  String get adminIsInvited => '已经邀请过，对方还没有接受。上次要是没有发完，可以再发一次，只补还没有发的。';

  @override
  String get adminInviteGives =>
      '邀请以后，这部手机会把群公告、群文件和还没到期的聊天消息交给对方。对方接受了，就看得到加入之前的内容。';

  @override
  String get adminInviteGivesLess =>
      '邀请以后，这部手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。';

  @override
  String get adminInviteOpen => '谁都能加入这个社群。对方会收到邀请，接受了就进来。';

  @override
  String get adminInviteSend => '邀请进社群';

  @override
  String get adminInviteAgain => '再发一次邀请';

  @override
  String get adminInviteSent => '邀请发出去了，等对方接受。';

  @override
  String get adminInviteNext => '再邀请一位';

  @override
  String get adminWaiting => '没有发完的邀请';

  @override
  String adminWaitingCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString 名成员',
    );
    return '$_temp0';
  }

  @override
  String get adminWaitingNone => '没有要补发的邀请';

  @override
  String get adminWaitingText =>
      '这些成员已经在社群里，还没有收到有的频道的邀请，所以看不到里面的内容。同意他们加入的那部手机没有发完，你确认以后，可以由这部手机补发。';

  @override
  String get adminWaitingWho => '名单是服务器给的。补发会把以前的内容交给对方，不认识的人先问清楚，不要急着补发。';

  @override
  String get adminWaitingChannels => '还差的频道';

  @override
  String get adminWaitingChanged => '对方的加密身份变了，所以这部手机停了下来，等你决定。';

  @override
  String get adminWaitingSend => '补发';

  @override
  String adminWaitingSure(String name) {
    return '给“$name”补发邀请？';
  }

  @override
  String get adminWaitingSureText => '这些频道以前的内容会一起交给对方。先确定对方是你们社群的人。';

  @override
  String get adminWaitingSent => '都发出去了。';

  @override
  String get adminWaitingGone => '不用补发了。别的手机发完了，或者对方已经退出。';

  @override
  String adminWaitingMore(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '还有 $countString 名成员也在等，处理完上面的才显示。',
    );
    return '$_temp0';
  }

  @override
  String get adminFileUsage => '文件空间';

  @override
  String get adminFileUsageRowText => '每名成员占用多少，删除群文件';

  @override
  String adminFileUsageText(String server) {
    return '只统计账号在 $server 的成员，占用最多的在最前面。除了群文件，群公告里的文件，还有聊天频道里没有到期的图片、语音和文件，也算在内。点一名成员，可以看这名成员上传的群文件。';
  }

  @override
  String get adminFileUsageNone => '还没有成员占用文件空间';

  @override
  String get adminFileUsageOff => '现在不能查看文件空间';

  @override
  String get adminFileUsageOffText => '只有群主和管理员能查看。';

  @override
  String adminFilesOf(String name) {
    return '$name 的群文件';
  }

  @override
  String get adminFilesOfNone => '没有这名成员上传的群文件';

  @override
  String get adminFilesOfNoneText =>
      '占用的空间来自群公告里的文件，或者聊天频道里的图片、语音和文件。聊天频道里的到期以后自动清除。';

  @override
  String adminMembersRowText(String role) {
    String _temp0 = intl.Intl.selectLogic(role, {
      'owner': '任免管理员，禁言，移出和拉黑',
      'other': '禁言，移出和拉黑',
    });
    return '$_temp0';
  }

  @override
  String get adminMemberManage => '管理';

  @override
  String get adminMakeAdmin => '设为管理员';

  @override
  String adminMakeAdminSure(String name) {
    return '让“$name”当管理员？';
  }

  @override
  String get adminMakeAdminText =>
      '管理员能审核申请、邀请成员，能禁言、移出和拉黑成员，能发群公告，也能删除消息和群文件。社群的设置只有你能改。';

  @override
  String adminMadeAdmin(String name) {
    return '“$name”现在是管理员';
  }

  @override
  String get adminRevoke => '撤销管理员';

  @override
  String adminRevokeSure(String name) {
    return '撤销“$name”的管理员身份？';
  }

  @override
  String get adminRevokeText => '对方还是社群的成员，只是不能再管理。';

  @override
  String adminRevoked(String name) {
    return '“$name”现在是普通成员';
  }

  @override
  String get adminRemove => '移出社群';

  @override
  String get adminRemoveRowText => '可以同时拉黑，不让对方再进来';

  @override
  String adminRemoveHeading(String name) {
    return '把“$name”移出社群';
  }

  @override
  String get adminRemoveText =>
      '对方不再收到以后的消息和文件，已经收到的还在对方手机上。没有拉黑的话，对方还可以按社群的加入方式再加入。';

  @override
  String get adminRemoveNow => '移出';

  @override
  String adminRemoved(String name) {
    return '“$name”已经移出社群';
  }

  @override
  String get adminAlsoBan => '同时拉黑';

  @override
  String get adminAlsoBanText => '解除拉黑之前，对方不能再加入、申请或者被邀请。';

  @override
  String get adminRemoveAndBan => '移出并拉黑';

  @override
  String get adminRejectAndBan => '拒绝并拉黑';

  @override
  String adminBanned(String name) {
    return '“$name”已经移出并拉黑';
  }

  @override
  String get adminRejectedAndBanned => '已拒绝，并且拉黑了。';

  @override
  String get adminTakeBack => '收回邀请';

  @override
  String adminTakeBackSure(String name) {
    return '收回给“$name”的邀请？';
  }

  @override
  String get adminTakeBackText => '对方不能再用这次邀请加入。以后可以重新邀请。';

  @override
  String get adminTakenBack => '邀请已经收回';

  @override
  String get adminMute => '禁言';

  @override
  String get adminMuteRowText => '全员禁言，看谁被禁言了';

  @override
  String adminMuteHowLong(String name) {
    return '禁言“$name”多久？到时间以前，对方不能在任何频道发言，也不能上传群文件。';
  }

  @override
  String get adminMuteAgain => '改禁言的时间';

  @override
  String get adminUnmute => '解除禁言';

  @override
  String get adminUnmuted => '已经解除禁言';

  @override
  String get adminMuteAll => '全员禁言';

  @override
  String get adminMuteAllText => '只有群主和管理员能发言和上传群文件。';

  @override
  String get adminMuteAllOn => '全员禁言中';

  @override
  String adminMutedCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    return '被禁言的成员（$countString）';
  }

  @override
  String get adminMutedNone => '没有单独被禁言的成员。要禁言一个人，在成员列表里点开对方。';

  @override
  String get adminBans => '拉黑名单';

  @override
  String get adminBansRowText => '不能再加入这个社群的账号';

  @override
  String get adminBansNone => '没有拉黑任何账号';

  @override
  String get adminBansText => '解除拉黑以后，对方不会自动回来，要按社群的加入方式再加入。';

  @override
  String get adminBanReason => '理由';

  @override
  String get adminBannedBy => '谁拉黑的';

  @override
  String get adminUnban => '解除拉黑';

  @override
  String get adminUnbanned => '已经解除拉黑。';

  @override
  String get adminUnbannedElsewhere => '已经不在名单里了，可能是别的管理员解除的。';

  @override
  String get adminUnconfirmed =>
      '改动已经发给社群所在的服务器，它还没有确认，所以现在还没有生效。确认以后这里会自己更新，不用等在这一页。';

  @override
  String adminNotChanged(String part) {
    String _temp0 = intl.Intl.selectLogic(part, {
      'settings': '社群的设置没有改成',
      'admins': '管理员的任免没有生效',
      'channels': '频道的改动没有生效',
      'mute': '有一项禁言的改动没有生效',
      'muteAll': '全员禁言的改动没有生效',
      'listing': '目录里的资料没有改成',
      'joinQuestion': '入群问题没有改成',
      'other': '社群没有解散',
    });
    return '$_temp0';
  }

  @override
  String adminNotChangedWhy(String reason) {
    String _temp0 = intl.Intl.selectLogic(reason, {
      'insufficientPower': '服务器处理的时候，你已经没有这个权限了。',
      'invalidMuteTarget': '对方是群主或管理员，不能禁言。',
      'limitExceeded': '超过了服务器的上限。',
      'unsupportedChange': '服务器不允许这样改。',
      'invalidFormat': '服务器认不出这项改动，可能要更新 App。',
      'other': '服务器没有说明原因。',
    });
    return '$_temp0';
  }

  @override
  String get adminErrorUnsupported => '服务器不允许这样改。';

  @override
  String get adminErrorMuteTarget => '对方现在是群主或管理员，不能禁言。';

  @override
  String get adminErrorRefused => '服务器没有接受这项改动。';

  @override
  String adminLimitMuted(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '同时被禁言的人已经有 $maxString 个，到了上限。先解除几个，或者用全员禁言。';
  }

  @override
  String get adminOff => '你现在不能管理这个社群';

  @override
  String get adminOffText => '只有群主和管理员能管理。你的身份可能刚刚变了。';
}
