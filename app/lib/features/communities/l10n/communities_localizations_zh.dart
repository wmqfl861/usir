// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'communities_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class CommunitiesLocalizationsZh extends CommunitiesLocalizations {
  CommunitiesLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get communitiesTab => '社群';

  @override
  String get communitiesTitle => '社群';

  @override
  String get communitiesEmpty => '还没有加入社群';

  @override
  String get communitiesEmptyHint => '可以在上面找公开的社群，也可以打开别人发来的社群链接，或者扫社群的二维码。';

  @override
  String get communitiesReadOnly => '这台手机现在只能查看，不能加入社群，也不能发送。';

  @override
  String get communitiesInvitations => '邀请';

  @override
  String get communitiesJoined => '我的社群';

  @override
  String get communitiesPending => '还没有加入';

  @override
  String get communitiesEnded => '不再是成员';

  @override
  String get communitiesPast => '以前的社群';

  @override
  String communitiesPastCount(int count) {
    return '$count 个';
  }

  @override
  String get communitiesNoPast => '没有以前的社群';

  @override
  String get communitiesNameless => '没有名字的社群';

  @override
  String communitiesUnread(int count) {
    return '$count 条未读';
  }

  @override
  String get communitiesCreate => '建立社群';

  @override
  String get communitiesNewName => '给社群起个名字';

  @override
  String get communitiesNewNameText => '名称和简介不加密。有社群链接的人都看得到名称。';

  @override
  String get communitiesName => '名称';

  @override
  String get communitiesDescriptionField => '简介（可以不写）';

  @override
  String communitiesTooLong(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '最多 $maxString 个字';
  }

  @override
  String get communitiesNewJoinMode => '别人怎样加入？';

  @override
  String get communitiesNewOpenText => '任何人可加入，内容不加密：加入的人和服务器都看得到。';

  @override
  String get communitiesNewApprovalText => '端到端加密。有人申请时，由你或管理员决定。';

  @override
  String get communitiesNewInviteText => '端到端加密。只有你或管理员邀请的人能加入，别人搜不到。';

  @override
  String get communitiesNewJoinModeNote =>
      '前两种以后可以放进公开的社群目录，让别人搜到。\n端到端加密开了就关不掉：选了后两种，以后不能改成自由加入。';

  @override
  String get communitiesNewRetention => '聊天消息保留多久？';

  @override
  String get communitiesNewRetentionDefault => '先按服务器的默认值来，以后可以改。';

  @override
  String get communitiesCreated => '社群建好了';

  @override
  String get communitiesCreateUnsure => '社群也可能已经建好了。什么都不改，再试一次，不会多建一个。';

  @override
  String get communitiesMuted => '免打扰';

  @override
  String get communitiesOwnerLine => '群主';

  @override
  String get communitiesAdminLine => '管理员';

  @override
  String get communitiesMemberLine => '成员';

  @override
  String get communitiesOpenMark => '任何人可加入，内容不加密';

  @override
  String get communitiesEncrypted => '端到端加密';

  @override
  String communitiesToReview(int count) {
    return '$count 个申请等你审核';
  }

  @override
  String get communitiesHandover => '正在等管理员交接频道';

  @override
  String get communitiesServerDown => '社群的服务器连不上';

  @override
  String get communitiesInvited => '有人邀请你加入';

  @override
  String get communitiesApplied => '已申请，等管理员审核';

  @override
  String get communitiesRejected => '申请没有通过';

  @override
  String get communitiesUndone => '加入以后又被撤销';

  @override
  String get communitiesLeft => '已经退出';

  @override
  String get communitiesNotJoined => '没有加入';

  @override
  String get communitiesRemoved => '你被移出了社群';

  @override
  String get communitiesBlocked => '被服务器屏蔽了';

  @override
  String get communitiesBanned => '你被社群拉黑了';

  @override
  String get communitiesDissolved => '社群已经解散';

  @override
  String get communitiesJoinMode => '加入方式';

  @override
  String get communitiesModeOpen => '自由加入';

  @override
  String get communitiesModeOpenText => '加入的人都看得到里面的内容，服务器也看得到。内容只在传输的时候加密。';

  @override
  String get communitiesModeApproval => '申请后审核';

  @override
  String get communitiesModeApprovalText => '群主或管理员同意以后才能加入。服务器看不到里面的内容。';

  @override
  String get communitiesModeInvite => '仅限邀请';

  @override
  String get communitiesModeInviteText => '只有群主或管理员邀请的人才能加入。服务器看不到里面的内容。';

  @override
  String get communitiesCommunity => '社群';

  @override
  String get communitiesServer => '所在服务器';

  @override
  String get communitiesId => '社群编号';

  @override
  String get communitiesMembers => '成员';

  @override
  String communitiesMemberCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    return '$countString 人';
  }

  @override
  String get communitiesDescription => '简介';

  @override
  String get communitiesWhen => '时间';

  @override
  String communitiesReason(String reason) {
    return '理由：$reason';
  }

  @override
  String get communitiesByOperator => '由服务器运营者执行';

  @override
  String get communitiesBlockedHere => '你的服务器屏蔽了这个社群。';

  @override
  String communitiesBlockedServerHere(String server) {
    return '这个社群在 $server 上，你的服务器不再和那台服务器来往。';
  }

  @override
  String communitiesBlockedServerThere(String server) {
    return '这个社群在 $server 上，那台服务器不再和你的服务器来往。';
  }

  @override
  String communitiesBlockedText(String again) {
    return '社群里没有人移出你。屏蔽取消以后就能再加入，可以点“$again”试试。';
  }

  @override
  String communitiesBlockedBefore(String server) {
    return '你不在里面了，是因为 $server 不再和你的服务器来往。现在怎么样，要加入时才知道。';
  }

  @override
  String get communitiesBannedBefore => '你被这个社群拉黑过。现在有没有解除，要加入时才知道。';

  @override
  String get communitiesKept => '以前收到的内容还在这台手机上。';

  @override
  String get communitiesGone => '这个社群不在你的列表里了';

  @override
  String get communitiesAsk => '这个社群在别的服务器上';

  @override
  String communitiesAskText(String server) {
    return '要看它的资料，得去问 $server。那台服务器会知道有人打开了这个链接，还有这个人用的是哪台服务器。链接要是专门发给你的，它就知道是你。';
  }

  @override
  String get communitiesGoOn => '继续';

  @override
  String get communitiesQuestion => '入群问题';

  @override
  String get communitiesAnswer => '你的回答';

  @override
  String get communitiesAnswerSeen =>
      '回答不加密，除了审核的人，社群里别的人和经手的服务器也可能看到。申请处理完或者撤回以后就删掉。';

  @override
  String get communitiesJoinSeen => '加入以后，社群里的人会看到你的名字和头像，也查得到你的账号 ID。';

  @override
  String get communitiesApplySeen => '审核的人会看到你的名字和账号 ID，社群里别的人也查得到。';

  @override
  String communitiesOwnNameless(String name) {
    return '社群里的人看到的是“$name”。可以先起一个名字，也可以进了社群以后，设一个只用在那里的昵称。';
  }

  @override
  String get communitiesJoin => '加入';

  @override
  String get communitiesApply => '申请加入';

  @override
  String get communitiesJoinedNow => '已加入';

  @override
  String get communitiesAppliedNow => '申请已发出';

  @override
  String get communitiesInviteOnly => '要先收到邀请';

  @override
  String get communitiesInviteOnlyText => '把你自己的二维码或链接发给这个社群的群主或管理员，请他们邀请你。';

  @override
  String get communitiesOwnCode => '打开我的二维码';

  @override
  String get communitiesFull => '已经满员';

  @override
  String communitiesFullText(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '这个社群最多 $maxString 人，要等有人退出才能加入。';
  }

  @override
  String communitiesFullApplyText(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '这个社群最多 $maxString 人。你可以现在申请，要等有人退出才能通过。';
  }

  @override
  String get communitiesIsMember => '你已经在这个社群里了。';

  @override
  String get communitiesIsInvited => '你已经收到这个社群的邀请。';

  @override
  String get communitiesIsApplied => '你已经申请了，正在等审核。';

  @override
  String get communitiesOpen => '打开社群';

  @override
  String get communitiesOpenInvitation => '查看邀请';

  @override
  String get communitiesOpenApplication => '查看申请';

  @override
  String get communitiesInvitedText => '接受以后，社群里的人会看到你的名字和头像，也查得到你的账号 ID。';

  @override
  String get communitiesUnchecked => '没有核实过';

  @override
  String get communitiesUncheckedText =>
      '这里的名称、简介、服务器、加入方式和邀请人的名字都是对方写的。接受之前，App 不会去取那边的任何内容。';

  @override
  String get communitiesTheirDescription => '对方写的简介';

  @override
  String get communitiesAccept => '接受邀请';

  @override
  String get communitiesDecline => '拒绝';

  @override
  String get communitiesDeclineTitle => '拒绝这个邀请？';

  @override
  String get communitiesDeclineText => '对方以后还可以再邀请你。';

  @override
  String get communitiesDeclined => '已拒绝';

  @override
  String get communitiesInviter => '邀请人';

  @override
  String get communitiesBlockInviter => '拉黑邀请人';

  @override
  String get communitiesBlockInviterText => '对方也不能再邀请你。这个邀请会一起拒绝。要举报的话，先举报再拉黑。';

  @override
  String get communitiesAppliedText =>
      '没有通过的话，消息不一定送得到你这里。等了很久没有结果，可以撤回，再申请一次。';

  @override
  String get communitiesWithdraw => '撤回申请';

  @override
  String get communitiesWithdrawTitle => '撤回申请？';

  @override
  String get communitiesWithdrawText => '撤回以后可以再申请。';

  @override
  String get communitiesWithdrawn => '已撤回';

  @override
  String get communitiesRejectedText => '可以重新申请。';

  @override
  String get communitiesNotJoinedText => '你撤回了申请，或者邀请已经失效。';

  @override
  String get communitiesDissolvedText => '频道都已经关闭，不能再加入。';

  @override
  String get communitiesApplyAgain => '重新申请';

  @override
  String get communitiesJoinAgain => '再次加入';

  @override
  String get communitiesTryAgain => '再试一次';

  @override
  String get communitiesUndoneUnknown => '服务器没有说明原因，过一会儿可以再试。';

  @override
  String get communitiesBannedText => '解除拉黑以后才能再加入。现在有没有解除，要试一次才知道。';

  @override
  String get communitiesProfile => '社群资料';

  @override
  String get communitiesCode => '社群的二维码';

  @override
  String get communitiesCodeRow => '二维码和链接';

  @override
  String get communitiesCodeRowText => '转给想加入的人';

  @override
  String get communitiesCodeOpen => '扫码或者打开链接的人可以直接加入。';

  @override
  String get communitiesCodeApproval => '扫码或者打开链接的人可以申请加入，群主或管理员同意以后才能进来。';

  @override
  String get communitiesCodeInvite =>
      '扫码或者打开链接，只能看到社群的资料。想加入的人要把自己的二维码或链接交给群主或管理员，由他们邀请。';

  @override
  String get communitiesCodeLink => '拿到链接的人都看得到社群的名称、头像和成员数。';

  @override
  String get communitiesRole => '我的身份';

  @override
  String get communitiesRetention => '聊天消息保留';

  @override
  String communitiesRetentionDays(int days) {
    return '$days 天';
  }

  @override
  String get communitiesRetentionText =>
      '到期以后，服务器上的聊天消息就删掉了，别的服务器可能删得更早。群公告和群文件一直留到群主删除。';

  @override
  String get communitiesHistory => '新成员能看到加入前的聊天';

  @override
  String get communitiesYes => '能';

  @override
  String get communitiesNo => '不能';

  @override
  String get communitiesServiceDevice => '服务器的服务账号有异常';

  @override
  String get communitiesServiceDeviceText =>
      '建立这个社群的服务账号不该有自己的设备，现在却多了一台：可能有人用它登录了，也可能是服务器编出来的。App 不给它密钥，加密的消息它读不到。';

  @override
  String get communitiesOutsiders => '频道里有不在社群里的账号';

  @override
  String communitiesOutsidersText(String listed) {
    String _temp0 = intl.Intl.selectLogic(listed, {
      'yes': '请问问服务器的运营者',
      'other': '请告诉群主或管理员，他们看得到是哪些账号',
    });
    return '成员列表里没有它们。App 不给它们密钥，加密的消息它们读不到。可能是服务器还没有把退出的人移出频道，也可能是服务器把它们放进来的。一直这样的话，$_temp0。';
  }

  @override
  String communitiesOutsidersMore(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '还有 $count 个账号',
    );
    return '$_temp0';
  }

  @override
  String get communitiesClosing => '社群正在关闭';

  @override
  String communitiesClosingBanner(String time) {
    return '服务器的运营者正在关闭这个社群，$time 解散，在那之前可能撤销';
  }

  @override
  String communitiesClosingText(String time) {
    return '服务器的运营者正在关闭它，$time 解散，在那之前可能撤销。';
  }

  @override
  String get communitiesClosingInside => '现在谁也不能发言和改设置，以前的内容还能看。';

  @override
  String get communitiesClosingWhy => '看原因和怎样申诉';

  @override
  String get communitiesClosingOutside => '现在不能加入，也不能申请。';

  @override
  String get communitiesDeletionTitle => '为什么被删除';

  @override
  String get communitiesDeletionBy => '服务器的运营者删除了你发的内容';

  @override
  String communitiesDeletionGone(String time, String server) {
    return '你 $time 在这个社群里发的那一条，被 $server 的运营者删除了，恢复不了。';
  }

  @override
  String communitiesDeletionKept(String time, String server) {
    return '你 $time 发的这一条，被 $server 的运营者从服务器上删除了，恢复不了。已经收到它的手机上还留着。';
  }

  @override
  String get communitiesDeletionAt => '删除的时间';

  @override
  String communitiesDeletionUnknown(String server) {
    return '问不到理由。可以去问 $server 的运营者。';
  }

  @override
  String get communitiesDeletionAppeal => '可以申诉';

  @override
  String get communitiesDeletionAppealOfficial =>
      '觉得删错了，可以写信来申诉。删掉的恢复不了；申诉成立的，你可以再发一次。地址和要写的内容都在官网上。';

  @override
  String communitiesDeletionAppealOwn(String server) {
    return '觉得删错了，可以去找 $server 的运营者，那台服务器不是我们运营的。删掉的恢复不了；运营者同意的，你可以再发一次。';
  }

  @override
  String get communitiesDeletionAppealHow => '看理由和申诉的办法';

  @override
  String get communitiesServerDownText => '别的服务器上的成员之间还能聊天。加入、邀请和改设置，要等它恢复。';

  @override
  String get communitiesMute => '免打扰';

  @override
  String get communitiesMuteText => '这个社群有新消息时不提醒，未读数照常显示。';

  @override
  String get communitiesMentions => '有人 @ 我时仍然提醒';

  @override
  String get communitiesLeave => '退出社群';

  @override
  String communitiesLeaveTitle(String name) {
    return '退出“$name”？';
  }

  @override
  String get communitiesLeaveOpenText => '以前收到的内容留在这台手机上，以后的消息不再收到。你随时可以再加入。';

  @override
  String get communitiesLeaveText =>
      '以前收到的内容留在这台手机上，以后的消息不再收到。想回来，要重新申请或者等人邀请。';

  @override
  String get communitiesLeaveNow => '退出';

  @override
  String get communitiesLeftNow => '已退出';

  @override
  String get communitiesOwnerStays => '群主不能退出，要先把社群转让给别人，或者解散它。';

  @override
  String get communitiesOwnerStaysClosing => '群主不能退出，不过现在就可以解散它。';

  @override
  String get communitiesNoChannels => '频道还没有准备好';

  @override
  String get communitiesChannelComing => '这个频道还没有准备好';

  @override
  String get communitiesComingText => '服务器还在建立，好了以后会自动出现在这里。';

  @override
  String get communitiesChannelNameless => '没有名字的频道';

  @override
  String communitiesChannelGone(String name) {
    return '频道“$name”已经没有了';
  }

  @override
  String get communitiesNotIn => '还没有进入';

  @override
  String get communitiesEntering => '正在进入这个频道';

  @override
  String get communitiesEnteringText => '一般几秒就好。一直没有进去的话，看看手机有没有连上网。';

  @override
  String get communitiesWaitingChat => '还没有进入这个频道';

  @override
  String communitiesWaitingChatText(String time) {
    return '要等一位管理员打开 U社，把你加入之前的消息交给你。等到 $time 还没有的话，你会自动进入，只是看不到那些消息。';
  }

  @override
  String get communitiesWaitingNews => '还看不到群公告';

  @override
  String get communitiesWaitingNewsText =>
      '要等一位管理员打开 U社，把以前的群公告交给你。没有交接之前会一直等，你不用做什么。';

  @override
  String get communitiesWaitingFiles => '还看不到群文件';

  @override
  String get communitiesWaitingFilesText =>
      '要等一位管理员打开 U社，把以前的群文件交给你。没有交接之前会一直等，你不用做什么。';

  @override
  String get communitiesWriteNews => '发群公告';

  @override
  String get communitiesKeptOpen => '看留在手机上的内容';

  @override
  String get communitiesDelete => '从手机上删除';

  @override
  String communitiesDeleteTitle(String name) {
    return '从手机上删除“$name”？';
  }

  @override
  String get communitiesDeleteText => '聊天记录会从这台手机上删掉，找不回来。别的成员不受影响。';

  @override
  String get communitiesDeleteRowText => '它会从你的社群列表里去掉。这台手机上没有它的聊天记录。';

  @override
  String get communitiesDeleteNow => '删除';

  @override
  String get communitiesDeleted => '已删除';

  @override
  String get communitiesKeptPanel => '你不在这个社群里，这里只有留在手机上的内容。';

  @override
  String get communitiesFilesNone => '还没有群文件';

  @override
  String get communitiesFilesNoneText => '上传到这里的文件一直保留，直到上传的人、群主或管理员删除。';

  @override
  String get communitiesFilesUpload => '上传文件';

  @override
  String communitiesFilesUploadLimit(String limit) {
    return '每个文件最大 $limit';
  }

  @override
  String get communitiesFilesOlder => '正在取更早的文件';

  @override
  String get communitiesFilesOlderFailed => '没有取到更早的文件，点这里再试';

  @override
  String get communitiesPhoneNoFiles => '这台手机上没有群文件';

  @override
  String get communitiesPhoneOlderFiles => '更早的文件不在这台手机上';

  @override
  String get communitiesFilesHandedOver => '下面的文件在这台手机来到这里之前就有了，App 核实不了是谁上传的。';

  @override
  String get communitiesFilesHandedOverTo => '从这里往下的文件，App 又能核实是谁上传的了。';

  @override
  String get communitiesFilesOldBackup => '来自更换密钥之前的备份，核实不了是谁上传的';

  @override
  String get communitiesFilesDeletedByOperator => '服务器的运营者已经把它从服务器上删除了';

  @override
  String get communitiesFilesDeletedOwn => '服务器的运营者删除了你的一个文件';

  @override
  String get communitiesFilesWhy => '看为什么';

  @override
  String get communitiesFilesKeyMissing => '这个文件的密钥还没有到，到了会自动显示';

  @override
  String get communitiesFilesNotThereYet =>
      '发这个文件时，你还没有进来或者刚进来，或者还没有在这台手机上登录，所以打不开。一直这样的话，可以请对方再发一次';

  @override
  String get communitiesFilesDamaged => '这里有一个文件，它的信息损坏了，读不出来';

  @override
  String get communitiesFilesNotEncrypted => '有一个文件没有加密，不能确定是谁上传的，所以 App 不打开它';

  @override
  String get communitiesFilesUnknownDevice =>
      '有一个文件来自没有经过核实的设备，不能确定是谁上传的，所以 App 不打开它';

  @override
  String communitiesFilesAsItIs(String name) {
    return '原样上传“$name”？';
  }

  @override
  String get communitiesFilesAsItIsText =>
      '照片和视频里常常写着拍摄的位置和时间。这个文件里的，App 去不掉。上传以后，社群里的人都拿得到。';

  @override
  String get communitiesFilesAsItIsConfirm => '原样上传';

  @override
  String communitiesFilesUploaded(String name, String time) {
    return '$name 上传于 $time';
  }

  @override
  String get communitiesFilesStopUpload => '停止上传';

  @override
  String get communitiesFilesForget => '不传了';

  @override
  String get communitiesFilesLook => '看图片';

  @override
  String communitiesFilesDeleteTitle(String name) {
    return '删除“$name”？';
  }

  @override
  String get communitiesFilesDeleteText =>
      '官方 App 会把它从大家的群文件里去掉，服务器上的文件也会删除。已经另存的人仍然有。';

  @override
  String get communitiesFilesDeleted => '已经删除';

  @override
  String communitiesFilesNotDeleted(String reason) {
    return '没有删掉，大家还看得到。$reason';
  }

  @override
  String get communitiesFilesDeleteAgain => '再删除一次';

  @override
  String get communitiesFilesGoneMeanwhile => '这个文件已经被删除了';

  @override
  String communitiesFilesSpace(String used, String limit) {
    return '已用 $used，共 $limit';
  }

  @override
  String get communitiesFilesSpaceTitle => '文件空间';

  @override
  String communitiesFilesSpaceText(String server, String limit) {
    return '账号在 $server 的成员，在这个社群里上传的文件一共可以占 $limit。群公告里的文件，还有聊天频道里没有到期的图片、语音和文件，也算在内。账号在别的服务器的成员，用的是他们自己服务器上的空间。';
  }

  @override
  String get communitiesFilesFull => '文件空间用完了，现在不能上传。群主或管理员删掉一些群文件以后，就可以再上传。';

  @override
  String get communitiesFilesFullAdmin => '文件空间用完了，现在谁也不能上传。删掉一些群文件以后，就可以再上传。';

  @override
  String get communitiesFilesUsage => '查看每名成员占用的空间';

  @override
  String get communitiesFilesAdminsOnly => '只有群主和管理员可以上传群文件';

  @override
  String get communitiesFilesMutedAll => '已经全员禁言，只有群主和管理员可以上传';

  @override
  String get communitiesFilesClosing => '社群正在关闭，不能再上传群文件';

  @override
  String communitiesFilesMuted(String time) {
    return '你被禁言了，$time 之后可以上传';
  }

  @override
  String get communitiesPinned => '置顶公告';

  @override
  String communitiesPinnedCount(int count) {
    return '置顶公告（$count 条）';
  }

  @override
  String get communitiesPinnedNone => '没有置顶的公告';

  @override
  String get communitiesPin => '置顶';

  @override
  String get communitiesUnpin => '取消置顶';

  @override
  String get communitiesPinnedShow => '在群公告里查看';

  @override
  String communitiesErrorTooManyPinned(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '最多置顶 $maxString 条公告。先取消一条，再置顶这一条。';
  }

  @override
  String get communitiesFindMember => '按昵称找';

  @override
  String get communitiesFindMemberOrId => '按昵称或账号 ID 找';

  @override
  String get communitiesFindClear => '清空';

  @override
  String communitiesTeamCount(int count) {
    return '群主和管理员（$count）';
  }

  @override
  String communitiesOthersCount(int count) {
    return '成员（$count）';
  }

  @override
  String communitiesInvitedCount(int count) {
    return '已经邀请，还没有加入（$count）';
  }

  @override
  String get communitiesInvitedKeys => '从邀请的时候起，频道里的新消息也加密给了他们，他们加入以后看得到。';

  @override
  String get communitiesNobodyFound => '没有找到';

  @override
  String get communitiesMention => '选择提醒的人';

  @override
  String get communitiesMentionEveryone => '所有人';

  @override
  String get communitiesMentionNobody => '社群里还没有别的成员';

  @override
  String get communitiesMe => '我';

  @override
  String communitiesMutedUntil(String time) {
    return '禁言到 $time';
  }

  @override
  String get communitiesMember => '成员资料';

  @override
  String get communitiesMemberGone => '已经不在这个社群里';

  @override
  String get communitiesMemberInvited => '还没有接受邀请';

  @override
  String get communitiesMemberInvitedText => '加入社群以后，才能从这里发起私聊。';

  @override
  String get communitiesAccountId => '账号 ID';

  @override
  String get communitiesAccountIdText => '只有群主和管理员的 App 里显示。';

  @override
  String get communitiesStartChat => '发起私聊';

  @override
  String get communitiesNickname => '我在本群的昵称';

  @override
  String get communitiesNicknameNone => '没有设置';

  @override
  String get communitiesNicknameHeading => '在这个社群里怎样称呼你？';

  @override
  String communitiesNicknameText(String name) {
    return '只用在“$name”里。不填时，大家看到的是你账号的名字。';
  }

  @override
  String get communitiesNicknameField => '昵称';

  @override
  String get communitiesNicknameNote => '换了昵称，账号还是同一个';

  @override
  String get communitiesNicknameNoteText =>
      '群主和管理员看得到你的账号 ID，别的成员用技术手段也查得到，还能用它查到你账号的名字和头像。要彻底分开，得另外注册一个账号。';

  @override
  String get communitiesSave => '保存';

  @override
  String get communitiesNicknameSaved => '昵称改好了，各个频道过几秒跟着变';

  @override
  String get communitiesPictureSet => '设置头像';

  @override
  String get communitiesPictureChange => '换头像';

  @override
  String get communitiesPictureNew => '换一张';

  @override
  String get communitiesPictureRemove => '去掉头像';

  @override
  String get communitiesPictureUnsupported => '这张图片用不了，换一张试试。';

  @override
  String get communitiesOwnPicture => '我在本群的头像';

  @override
  String get communitiesOwnPictureThere => '已经设置';

  @override
  String communitiesOwnPictureText(String name) {
    return '只用在“$name”里，别处还是你账号的头像。头像不加密，服务器也看得到。';
  }

  @override
  String communitiesOwnPictureNoneText(String name) {
    return '大家看到的是你账号的头像。可以另选一张，只用在“$name”里。头像不加密，服务器也看得到。';
  }

  @override
  String get communitiesOwnPictureNote => '换了头像，账号还是同一个';

  @override
  String get communitiesOwnPictureChanged => '头像换好了，各个频道过几秒跟着变';

  @override
  String get communitiesOwnPictureRemoved => '头像去掉了，各个频道过几秒跟着变';

  @override
  String get communitiesErrorNotFound => '找不到这个社群。链接可能不完整，也可能它已经不在了。';

  @override
  String get communitiesErrorDissolved => '这个社群已经解散了。';

  @override
  String get communitiesErrorUnreachable => '社群所在的服务器连不上，过一会儿再试。';

  @override
  String get communitiesErrorServerBlocked => '你的服务器不和社群所在的服务器来往，所以看不到，也加入不了。';

  @override
  String get communitiesErrorBlocked => '你的服务器屏蔽了这个社群，所以看不到，也加入不了。';

  @override
  String get communitiesErrorForbidden => '现在不能这样做。社群的加入方式可能改了，也可能你被拉黑了。';

  @override
  String get communitiesErrorStillBanned => '还是不能加入。多半还没有解除拉黑，也可能社群的加入方式改了。';

  @override
  String get communitiesErrorNotAllowed => '现在不能这样做。你可能已经不在这个社群里，也可能权限变了。';

  @override
  String get communitiesErrorMayBeSent =>
      '上次发送没有收到服务器的答复，消息可能已经在频道里了。再发一次，别人可能会看到两条。';

  @override
  String get communitiesLimitMembers => '社群满员了，要等有人退出才能加入。';

  @override
  String communitiesLimitMembersMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '社群满员了，最多 $maxString 人，要等有人退出才能加入。';
  }

  @override
  String get communitiesLimitJoined => '你的账号加入的社群已经到了服务器的上限。先退出一个再试。';

  @override
  String communitiesLimitJoinedMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '你的账号最多同时加入 $maxString 个社群，已经到了上限。先退出一个再试。';
  }

  @override
  String get communitiesLimitOwned => '你的账号建立的社群已经到了服务器的上限。';

  @override
  String communitiesLimitOwnedMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '你的账号最多建立 $maxString 个社群，已经到了上限。';
  }

  @override
  String get communitiesLimitUnknown => '到了服务器的上限，现在不行。';
}
