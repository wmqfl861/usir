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
      '你同意以后，这台手机会把群公告、群文件和还没到期的聊天消息交给对方，对方看得到加入之前的内容。';

  @override
  String get adminApproveGivesLess =>
      '你同意以后，这台手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。';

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
  String get adminReasonSeen => '对方看得到。理由不加密，社群里别的人和经手的服务器也可能看到。';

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
  String get adminPartlyGoesOn => '这台手机过一会儿会接着发，不用你做什么。';

  @override
  String get adminGoOn => '接着发';

  @override
  String get adminIdentityChanged => '对方的加密身份对不上';

  @override
  String get adminIdentityChangedText =>
      '服务器给出的身份，和这台手机记着的不是同一个。可能是对方换了手机，或者重新设置了加密，也可能有人在冒充。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。';

  @override
  String get adminIdentityLostText =>
      '你和对方私聊过，可是这台手机不记得对方当时的身份，比如聊天是从服务器恢复的。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。';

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
  String get adminErrorServerBlocked => '你的服务器不和这个账号的服务器来往，邀请不了。';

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
      '邀请以后，这台手机会把群公告、群文件和还没到期的聊天消息交给对方。对方接受了，就看得到加入之前的内容。';

  @override
  String get adminInviteGivesLess =>
      '邀请以后，这台手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。';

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
      '这些成员已经在社群里，还没有收到有的频道的邀请，所以看不到里面的内容。同意他们加入的那台手机没有发完，你确认以后，可以由这台手机补发。';

  @override
  String get adminWaitingWho => '名单是服务器给的。补发会把以前的内容交给对方，不认识的人先问清楚，不要急着补发。';

  @override
  String get adminWaitingChannels => '还差的频道';

  @override
  String get adminWaitingChanged => '对方的加密身份对不上，所以这台手机停了下来，等你决定。';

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
  String get adminSettings => '社群设置';

  @override
  String get adminSaved => '已保存';

  @override
  String get adminProfile => '头像、名称和简介';

  @override
  String get adminProfileText =>
      '头像、名称和简介都不加密。有社群链接的人看得到头像和名称，上架以后，别人在社群目录里都看得到。';

  @override
  String get adminPictureChanged => '头像换好了';

  @override
  String get adminPictureRemoved => '头像去掉了';

  @override
  String get adminModeOneWay => '改成后两种，就会开始端到端加密，以后不能再改回自由加入。';

  @override
  String get adminModeStays => '社群已经端到端加密，不能再改成自由加入。';

  @override
  String adminModeSure(String mode) {
    return '加入方式改成“$mode”？';
  }

  @override
  String get adminModeEncrypts => '每个频道都会开始端到端加密，以后关不掉。以前的消息没有加密，服务器仍然看得到。';

  @override
  String get adminModeUnlists => '社群同时从社群目录里下架，别人搜不到了。';

  @override
  String adminModeApplications(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    return '还有 $countString 份申请没有审核，改了以后就不能审核了。想让谁进来，先去审核。';
  }

  @override
  String get adminModeChange => '更改';

  @override
  String get adminQuestion => '入群问题';

  @override
  String get adminQuestionNone => '没有设置';

  @override
  String get adminQuestionText =>
      '申请加入的人会看到这个问题，回答随申请一起送来，审核的时候看得到。问题和回答都不加密，社群里别的人也可能看到。申请处理完或者撤回以后，回答就删掉。';

  @override
  String get adminQuestionField => '问题（不写就不问）';

  @override
  String get adminRetention => '聊天消息保留多久';

  @override
  String get adminRetentionText =>
      '到期的聊天消息从服务器上删掉，里面的图片、语音和文件也一样。成员手机上已经收到的还在。群公告和群文件一直留到群主删除。';

  @override
  String adminRetentionSure(int days) {
    final intl.NumberFormat daysNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String daysString = daysNumberFormat.format(days);

    String _temp0 = intl.Intl.pluralLogic(
      days,
      locale: localeName,
      other: '$daysString 天',
    );
    return '聊天消息只保留 $_temp0？';
  }

  @override
  String get adminRetentionSureText => '比这更早的聊天消息很快就从服务器上删掉，以后改长了也找不回来。';

  @override
  String get adminRetentionShorter => '改短';

  @override
  String get adminRetentionUnknown => '还不知道你的服务器允许保留多久。连上服务器以后，这里才有别的选项。';

  @override
  String adminHistoryText(String mode) {
    String _temp0 = intl.Intl.selectLogic(mode, {
      'open': '只限还没有到期的。群公告和群文件始终看得到。关掉以前发出的消息，服务器仍然允许新成员读取，只是 U社 不显示。',
      'other': '只限还没有到期的。群公告和群文件始终看得到。',
    });
    return '$_temp0';
  }

  @override
  String get adminUploads => '成员可以上传群文件';

  @override
  String get adminUploadsText => '关掉以后，只有群主和管理员能上传。';

  @override
  String get adminChannels => '频道';

  @override
  String get adminChannelsRowText => '增加、改名、排序和删除';

  @override
  String get adminChannelsText => '点一个频道可以改名或者删除。按住右边的把手拖动，可以改顺序，所有成员看到的顺序都一样。';

  @override
  String get adminChannelAdd => '增加频道';

  @override
  String get adminChannelAddText => '所有成员会自动加入。频道的名称不加密。';

  @override
  String get adminChannelAddNow => '增加';

  @override
  String get adminChannelAdded => '频道加好了';

  @override
  String adminLimitChannels(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '已经有 $maxString 个频道，到了服务器的上限。';
  }

  @override
  String get adminChannel => '频道设置';

  @override
  String get adminChannelField => '频道名称';

  @override
  String get adminChannelTwice => '已经有叫这个名字的频道了';

  @override
  String adminChannelStays(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'announcement': '群公告频道不能删除，可以改名和移动。',
      'other': '群文件不能删除，可以改名和移动。',
    });
    return '$_temp0';
  }

  @override
  String get adminChannelDelete => '删除频道';

  @override
  String adminChannelDeleteSure(String name) {
    return '删除频道“$name”？';
  }

  @override
  String get adminChannelDeleteText => '里面的消息一起从服务器上删掉，找不回来，所有成员也都看不到了。';

  @override
  String get adminChannelDeleteNow => '删除';

  @override
  String get adminChannelDeleted => '频道已经删除';

  @override
  String get adminChannelGone => '这个频道已经没有了';

  @override
  String get adminListing => '社群目录';

  @override
  String get adminListingOn => '已上架';

  @override
  String get adminListingOff => '没有上架';

  @override
  String get adminListingRefused => '目录不收';

  @override
  String get adminListingText => '上架以后，任何人都能在“社群”页搜到它，看得到名称、简介、兴趣分类和标签。这些都不加密。';

  @override
  String get adminListingSlow => '目录过一会儿才更新。有的内容要先由目录的运营者审核。';

  @override
  String get adminListingCategory => '兴趣分类';

  @override
  String get adminListingCategoryNone => '还没有取到兴趣分类。连上网以后，这里会自己出现。';

  @override
  String get adminListingTags => '标签（1 到 5 个）';

  @override
  String get adminListingTagField => '加一个标签';

  @override
  String get adminListingTagAdd => '加上';

  @override
  String get adminListingTagOff => '去掉这个标签';

  @override
  String get adminListingTagTwice => '这个标签已经有了';

  @override
  String get adminListingLang => '主要用的语言';

  @override
  String get adminAnswerWait => '等目录回答';

  @override
  String get adminAnswerWaitText => '一般几秒钟就有，这里会自己更新。';

  @override
  String get adminAnswerTaken => '目录收下了';

  @override
  String get adminAnswerTakenText => '有的社群要先由目录的运营者审核，审核以后才搜得到。';

  @override
  String get adminAnswerNone => '连不上目录';

  @override
  String get adminAnswerNoneText => '服务器会自己再试，不用重新上架。';

  @override
  String get adminAnswerUnreachable => '目录取不到社群的资料';

  @override
  String get adminAnswerUnreachableText => '服务器会自己再试，不用重新上架。一直这样的话，请告诉服务器的运营者。';

  @override
  String get adminAnswerRefused => '目录不收这个社群';

  @override
  String get adminAnswerRemoved => '目录的运营者把它去掉了，在目录里搜不到它。';

  @override
  String adminAnswerRemovedBy(String directory) {
    return '目录的运营者把它去掉了，在目录里搜不到它。觉得不对，或者已经改好了，可以请 $directory 的运营者再看一次。不知道怎样找到他们，就问服务器的运营者。';
  }

  @override
  String get adminAnswerRemovedAsk => '目录的运营者把它去掉了，在目录里搜不到它。要问原因，请找服务器的运营者。';

  @override
  String get adminAnswerServer => '目录不收这台服务器上的社群，在目录里搜不到它。要问原因，请找服务器的运营者。';

  @override
  String get adminAnswerInvite => '目录只收可以自己加入或者申请加入的社群。';

  @override
  String get adminAnswerOther => '改资料解决不了。要问原因，请找服务器的运营者。';

  @override
  String adminAnswerSince(String time) {
    return '从 $time 起就是这样。';
  }

  @override
  String get adminAnswerStill => '目录里可能还有它';

  @override
  String get adminAnswerStillText => '目录还不知道已经下架，知道以前别人还可能搜到。服务器会自己接着告诉它。';

  @override
  String get adminAnswerNoDirectory => '这台服务器没有连接社群目录';

  @override
  String get adminAnswerNoDirectoryText => '上架了别人也搜不到。想用目录，请告诉服务器的运营者。';

  @override
  String get adminAnswerUnknown => '还没有问到目录收了没有。连上网以后，这里会自己出现。';

  @override
  String adminLanguage(String tag) {
    String _temp0 = intl.Intl.selectLogic(tag, {
      'zhHans': '中文（简体）',
      'zhHant': '中文（繁体）',
      'en': '英语',
      'ja': '日语',
      'ko': '韩语',
      'es': '西班牙语',
      'fr': '法语',
      'de': '德语',
      'pt': '葡萄牙语',
      'ru': '俄语',
      'ar': '阿拉伯语',
      'vi': '越南语',
      'th': '泰语',
      'id': '印尼语',
      'other': '$tag',
    });
    return '$_temp0';
  }

  @override
  String get adminList => '上架';

  @override
  String get adminListed => '已上架';

  @override
  String get adminUnlist => '下架';

  @override
  String get adminUnlistSure => '从社群目录里下架？';

  @override
  String get adminUnlistText => '目录更新以后，别人就搜不到它了。有链接或者二维码的人还能找到它。';

  @override
  String get adminUnlisted => '已下架';

  @override
  String get adminTransfer => '转让社群';

  @override
  String get adminTransferRowText => '让别的成员当群主';

  @override
  String get adminTransferText => '转让以后你是普通成员，不能再管理，也不能自己拿回来，只有新群主能再转让给你。';

  @override
  String adminTransferWho(String server) {
    return '点一名成员来转让。只能转让给账号也在 $server 的成员，因为社群跟着群主的账号走。';
  }

  @override
  String get adminTransferNone => '没有可以转让的成员';

  @override
  String adminTransferNoneText(String server) {
    return '只能转让给账号也在 $server 的成员，因为社群跟着群主的账号走。';
  }

  @override
  String adminTransferSure(String name) {
    return '转让给“$name”？';
  }

  @override
  String get adminTransferNow => '转让';

  @override
  String adminTransferred(String name) {
    return '“$name”现在是群主';
  }

  @override
  String get adminDissolve => '解散社群';

  @override
  String get adminDissolveOver => '解散以后不能恢复';

  @override
  String get adminDissolveText =>
      '所有成员都会退出，频道都会关闭，服务器上的消息和群文件都会删掉。上架了的话，也从社群目录里下架。成员手机上已经收到的还在。';

  @override
  String get adminDissolveAppeal => '想申诉的话，先不要自己解散：解散以后，申诉成功也恢复不了。';

  @override
  String get adminDissolveKnow => '我知道解散以后不能恢复';

  @override
  String get adminClosingTitle => '为什么被关闭';

  @override
  String get adminClosingSince => '开始关闭的时间';

  @override
  String get adminClosingAppeal => '可以申诉';

  @override
  String adminClosingAppealOfficial(String until) {
    return '请在 $until 以前写信来申诉，过了就解散，不能恢复。申诉成立的，社群恢复原样。地址和要写的内容都在官网上。';
  }

  @override
  String adminClosingAppealOwn(String until) {
    return '这台服务器不是我们运营的，请在 $until 以前直接找它的运营者，过了就解散，不能恢复。申诉成立的，社群恢复原样。';
  }

  @override
  String get adminClosingAppealKeep => '在那以前不要自己解散社群：解散以后，申诉成功也恢复不了。';

  @override
  String get adminAppealHow => '看理由和申诉的办法';

  @override
  String get adminClosingOver => '不再关闭了';

  @override
  String get adminClosingOverText => '服务器的运营者撤销了关闭，社群照常能用。';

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
