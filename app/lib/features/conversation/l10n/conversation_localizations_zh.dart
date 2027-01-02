// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'conversation_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class ConversationLocalizationsZh extends ConversationLocalizations {
  ConversationLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get conversationToday => '今天';

  @override
  String get conversationNewMessages => '以下是新消息';

  @override
  String get conversationHandedOver => '以上是这台手机来到这里之前的消息，App 核实不了是谁写的。';

  @override
  String get conversationHandedOverFrom => '从这里开始，App 核实不了消息是谁写的，因为那时这台手机不在这里。';

  @override
  String get conversationHandedOverTo => '从这里开始，App 又能核实消息是谁写的了。';

  @override
  String get conversationBeginning => '会话从这里开始';

  @override
  String get conversationEmpty => '还没有消息';

  @override
  String get conversationHistoryDeleted => '更早的消息过了保留期，服务器上已经没有了';

  @override
  String get conversationHistoryOff => '群主没有开放加入之前的消息';

  @override
  String get conversationHistoryWithoutKeys => '你加入时没有拿到更早消息的密钥，只能看到加入之后的';

  @override
  String get conversationArchiveStart => '备份文件里没有更早的消息了';

  @override
  String get conversationPhoneStart => '更早的消息不在这台手机上';

  @override
  String get conversationPhoneEmpty => '这台手机上没有这里的消息';

  @override
  String get conversationOlderFailed => '没有取到更早的消息，点这里再试';

  @override
  String get conversationNewerFailed => '没有取到后面的消息，点这里再试';

  @override
  String get conversationGap => '这里还有一段消息没有取来';

  @override
  String get conversationGapFailed => '这里有一段消息没有取到，点这里再试';

  @override
  String get conversationPhoneGap => '这里有一段消息不在这台手机上';

  @override
  String get conversationArchiveGap => '这里有一段消息，备份文件里没有';

  @override
  String get conversationChatStarted => '私聊已经建立，可以互相发消息了';

  @override
  String get conversationPeerLeft => '对方退出了这段私聊';

  @override
  String get conversationServerBlocked => '你的服务器不再和对方的服务器来往，这段私聊结束了';

  @override
  String get conversationPeerConfirmed => '你确认了对方的新身份，之后的消息都发给新的身份';

  @override
  String conversationMemberInvited(String who) {
    return '$who被邀请进社群';
  }

  @override
  String conversationMemberJoined(String name) {
    return '$name 加入了社群';
  }

  @override
  String conversationMemberLeft(String name) {
    return '$name 退出了社群';
  }

  @override
  String conversationMemberRemoved(String who) {
    return '$who被移出社群';
  }

  @override
  String conversationMemberBanned(String who) {
    return '$who被移出社群并拉黑';
  }

  @override
  String conversationByOperator(String what) {
    return '$what，由服务器运营者执行';
  }

  @override
  String conversationMembers(String name, int others, int count) {
    String _temp0 = intl.Intl.pluralLogic(
      others,
      locale: localeName,
      other: '$name 等 $count 人',
      zero: '$name ',
    );
    return '$_temp0';
  }

  @override
  String conversationMembersUnnamed(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count 名成员',
      one: '一名成员',
    );
    return '$_temp0';
  }

  @override
  String get conversationSomebody => '一名成员';

  @override
  String conversationChannelRenamed(String name) {
    return '频道改名为“$name”';
  }

  @override
  String get conversationEncrypted => '从这里开始，消息端到端加密';

  @override
  String get conversationRecalledOwn => '你撤回了一条消息';

  @override
  String get conversationRecalledPeer => '对方撤回了一条消息';

  @override
  String conversationRecalledBy(String name) {
    return '$name 撤回了一条消息';
  }

  @override
  String get conversationDeletedByAdmin => '管理员删除了一条消息';

  @override
  String get conversationDeletedOwn => '管理员删除了你的一条消息';

  @override
  String get conversationDeletedByOperator => '服务器运营者删除了一条消息';

  @override
  String get conversationDeletedOwnByOperator => '服务器运营者删除了你的一条消息，点这里看为什么';

  @override
  String get conversationDeletedStillHere => '服务器运营者删除了这条消息，这台手机上还留着';

  @override
  String get conversationWhyDeleted => '看为什么';

  @override
  String get conversationKeyMissing => '这条消息的密钥还没有到，到了会自动显示';

  @override
  String get conversationNotThereYet =>
      '发这条消息时，你还没有进来或者刚进来，或者还没有在这台手机上登录，所以读不出来。一直这样的话，可以请对方再发一次';

  @override
  String get conversationDamaged => '这条消息损坏了，读不出来';

  @override
  String get conversationUnknown => '这种消息要更新 App 之后才能看';

  @override
  String get conversationNotEncrypted => '有一条没有加密的消息，不能确定是谁写的';

  @override
  String get conversationUnknownDevice => '有一条消息来自没有经过核实的设备，不能确定是谁写的';

  @override
  String get conversationShowAnyway => '显示内容';

  @override
  String get conversationMaybeMadeUp => '内容可能是伪造的，不要当真';

  @override
  String get conversationOldBackup => '来自更换密钥之前的备份，核实不了是谁写的';

  @override
  String get conversationNameless => '没有名字的成员';

  @override
  String conversationOpenMember(String name) {
    return '$name 的资料';
  }

  @override
  String get conversationMention => '提醒这个人';

  @override
  String get conversationOwner => '群主';

  @override
  String get conversationAdmin => '管理员';

  @override
  String get conversationWholeText => '查看全文';

  @override
  String get conversationWholeTextTitle => '消息全文';

  @override
  String get conversationImage => '[图片]';

  @override
  String get conversationVoice => '[语音]';

  @override
  String get conversationVideo => '[视频]';

  @override
  String conversationFile(String name) {
    return '[文件] $name';
  }

  @override
  String get conversationUnknownKind => '[更新 App 之后才能看]';

  @override
  String get conversationRecalled => '[已撤回]';

  @override
  String get conversationQuoteMissing => '看不到原来的消息';

  @override
  String conversationQuoteRead(String name, String text) {
    return '引用$name的话：$text';
  }

  @override
  String get conversationDirect => '直连';

  @override
  String get conversationRelayed => '经中继';

  @override
  String get conversationViaServer => '经服务器';

  @override
  String get conversationWaiting => '待发送';

  @override
  String get conversationSending => '发送中';

  @override
  String get conversationSent => '已发出';

  @override
  String get conversationDelivered => '已送达';

  @override
  String get conversationAsks => '等你确认';

  @override
  String get conversationNotReceived => '对方未收到';

  @override
  String get conversationFailed => '发送失败';

  @override
  String get conversationMayBeSent => '可能已发出';

  @override
  String get conversationNotRecalled => '没有撤回';

  @override
  String conversationNotRecalledText(String reason) {
    return '没有撤回，大家还看得到。$reason';
  }

  @override
  String get conversationRecallAgain => '再撤回一次';

  @override
  String get conversationWaitsForNetwork => '连不上服务器，连上以后自动发出。';

  @override
  String get conversationWaitsByMyChoice =>
      '对方现在连不上，这一条留在手机上等。对方打开 App 以后自动发出。';

  @override
  String get conversationWaitsByPeerChoice =>
      '对方现在连不上，而且选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。';

  @override
  String get conversationWaitsByBothChoices =>
      '对方现在连不上，你们都选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。';

  @override
  String get conversationWaitsForPeerChoice =>
      '对方现在连不上，还不知道对方是不是选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。';

  @override
  String get conversationWaitsForIdentity => '对方的身份还没有确认。确认以后自动发出。';

  @override
  String get conversationWaitsForLargeFile =>
      '对方现在连不上，文件又超过了服务器能收的大小。这一条留在手机上等，对方打开 App 以后自动发出。';

  @override
  String get conversationWaitsForDownload => '对方收到了这一条，还没有下载文件。对方点下载以后，文件才发过去。';

  @override
  String get conversationWaitsFromBackup => '这条消息是从备份里来的，当时还没有发出。';

  @override
  String get conversationAsksText => '对方现在连不上。允许这一条经服务器转交吗？服务器只存密文，看不到内容。';

  @override
  String get conversationAllow => '允许这一条';

  @override
  String get conversationAllowServer => '允许这一条经服务器';

  @override
  String get conversationKeepWaiting => '继续等';

  @override
  String get conversationNudge => '叫对方上线';

  @override
  String get conversationNudgeAgain => '再叫一次';

  @override
  String get conversationNudgeAsk => '叫对方打开 App？';

  @override
  String get conversationNudgeText =>
      '这会给对方的手机发一条提醒，写明是你在叫，不带消息内容。提醒要经过服务器和手机系统的推送。对方可能关掉了这种提醒，响没响，App 也不知道。';

  @override
  String get conversationNudgeSend => '发提醒';

  @override
  String get conversationNudgeSent => '提醒发出去了';

  @override
  String conversationNudgedAt(String time) {
    return '$time 叫过对方';
  }

  @override
  String get conversationSendNow => '发送';

  @override
  String get conversationSendAgain => '再发一次';

  @override
  String get conversationNotReceivedText =>
      '服务器的保留期过了，对方还没有来取，服务器已经把它删掉。对方打开 App 以后会自动再发一次。';

  @override
  String get conversationImageLabel => '图片';

  @override
  String get conversationImageFailed => '没有取到图片，点这里再试';

  @override
  String get conversationImageNoPreview => '没有预览，点这里打开图片';

  @override
  String get conversationImageBroken => '这张图片打不开';

  @override
  String get conversationImageGone => '图片已经不在了';

  @override
  String conversationVoiceLabel(String length) {
    return '语音，$length';
  }

  @override
  String get conversationVoicePlay => '播放';

  @override
  String get conversationVoicePause => '暂停';

  @override
  String get conversationVoiceGone => '语音已经不在了';

  @override
  String get conversationVoiceBroken => '这条语音放不出来';

  @override
  String get conversationFileNameless => '没有名字的文件';

  @override
  String get conversationDownload => '下载';

  @override
  String get conversationStopDownload => '停止下载';

  @override
  String conversationProgress(String done, String total) {
    return '$done，共 $total';
  }

  @override
  String get conversationPaused => '已暂停，对方打开 App 以后自动继续';

  @override
  String get conversationPausedBlocked => '已暂停，取消拉黑以后自动继续';

  @override
  String get conversationPausedIdentity => '已暂停，确认对方的身份以后自动继续';

  @override
  String get conversationDownloadFailed => '没有下载成功';

  @override
  String get conversationDownloadNoSpace => '没有下载成功，手机的空间不够了';

  @override
  String get conversationDownloadNotAsSent => '没有下载成功，服务器给的和发送者发的不一样';

  @override
  String get conversationFileNotAsSent => '服务器给的文件和发送者发的不一样，没有收下。可以请对方再发一次。';

  @override
  String get conversationFileGone => '文件已经不在了';

  @override
  String get conversationArchiveNoImage => '备份文件里没有这张图片';

  @override
  String get conversationArchiveNoVoice => '备份文件里没有这条语音';

  @override
  String get conversationArchiveNoFile => '备份文件里没有这个文件';

  @override
  String get conversationArchiveOnlySmall => '备份文件里只有这张小图';

  @override
  String get conversationPhoneNoImage => '这台手机上没有这张图片';

  @override
  String get conversationPhoneNoVoice => '这台手机上没有这条语音';

  @override
  String get conversationPhoneNoFile => '这台手机上没有这个文件';

  @override
  String get conversationPhoneOnlySmall => '这台手机上只有这张小图';

  @override
  String conversationFileTooLarge(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '文件太大了。',
      'other': '文件太大了，最大只能 $limit。',
    });
    return '$_temp0';
  }

  @override
  String get conversationFileUnreadable => '读不了这个文件。它可能只存在网盘里，先下载到手机上再试。';

  @override
  String get conversationFileEmpty => '这个文件是空的，没有内容可以发。';

  @override
  String get conversationFileExpired => '这条消息几天都没有发出去，服务器不再留着它的文件。再发一次会重新上传。';

  @override
  String get conversationFileNotHere => '它的文件不在这台手机上，所以发不出去。';

  @override
  String conversationSpaceCommunity(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': '（$limit）',
    });
    return '社群的文件空间$_temp0用完了。群主或管理员删掉一些群文件以后，可以再上传。';
  }

  @override
  String conversationSpaceMember(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': '（$limit）',
    });
    return '你在这个社群里的文件空间$_temp0用完了。删掉一些自己上传的群文件以后，可以再上传。';
  }

  @override
  String conversationSpaceAccount(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': '（$limit）',
    });
    return '你的账号的文件空间$_temp0用完了。删掉一些自己上传的群文件以后，可以再上传。';
  }

  @override
  String get conversationSpaceUnknown => '服务器上的文件空间用完了。';

  @override
  String get conversationField => '发消息';

  @override
  String get conversationSend => '发送';

  @override
  String get conversationEmoji => '表情';

  @override
  String get conversationKeyboard => '键盘';

  @override
  String get conversationSpeak => '发语音';

  @override
  String get conversationVoiceHold => '按住说话';

  @override
  String get conversationVoiceRecord => '录语音';

  @override
  String get conversationVoiceReleaseSend => '松开发送，上滑取消';

  @override
  String get conversationVoiceReleaseDiscard => '松开取消';

  @override
  String get conversationVoiceRecording => '正在录音';

  @override
  String conversationVoiceLeft(int seconds) {
    return '还能说 $seconds 秒';
  }

  @override
  String conversationVoiceFull(int seconds) {
    return '录满 $seconds 秒了';
  }

  @override
  String get conversationVoiceBrokenOff => '录音断了，前面录的还在';

  @override
  String get conversationMicrophoneNotAllowed => 'U社 还不能使用麦克风';

  @override
  String get conversationMicrophoneNotAllowedText =>
      '录语音要用麦克风，请在手机的设置里允许。录下来的，发送之前只在这台手机里。';

  @override
  String get conversationMicrophoneMissing => '这台手机没有能用的麦克风';

  @override
  String get conversationMicrophoneBusy =>
      '麦克风打不开。可能有别的 App 正在用它，比如正在通话。等它用完再试一次。';

  @override
  String get conversationAttach => '图片和文件';

  @override
  String get conversationPictures => '图片';

  @override
  String get conversationFiles => '文件';

  @override
  String get conversationReading => '正在读取';

  @override
  String conversationRouteDirect(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '，大小不限',
      'other': '，最大 $limit',
    });
    return '文件现在直接发到对方的手机$_temp0。';
  }

  @override
  String conversationRouteRelayed(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': '，最大 $limit',
    });
    return '文件现在经中继发送$_temp0。';
  }

  @override
  String conversationRouteServer(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': '，最大 $limit',
    });
    return '文件经服务器发送$_temp0。';
  }

  @override
  String get conversationRouteNoFiles => '现在只能经中继连上对方，而中继只转发消息，不转发文件。';

  @override
  String get conversationRouteWaits => '现在连不上对方的手机，文件等连上以后再发。';

  @override
  String conversationFileSend(String name) {
    return '发送“$name”？';
  }

  @override
  String get conversationFileAsItIs =>
      '照片和视频里常常写着拍摄的地点和时间。这个文件里的，App 去不掉，收到的人看得到。';

  @override
  String get conversationFileSendAsItIs => '原样发送';

  @override
  String get conversationPicturesTitle => '发送图片';

  @override
  String conversationPictureOf(int number, int count, String size) {
    return '第 $number 张，共 $count 张，$size';
  }

  @override
  String get conversationPictureTooLarge => '太大';

  @override
  String conversationPictureLeaveOut(int number) {
    return '去掉第 $number 张';
  }

  @override
  String conversationPicturesUnreadable(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '它们',
      one: '它',
    );
    return '有 $count 张读不出来，没有放进来。$_temp0可能还在网盘里，连上网以后再选一次。';
  }

  @override
  String conversationPicturesTooMany(int max, int count) {
    return '一次最多发 $max 张，多选的 $count 张没有放进来。';
  }

  @override
  String conversationOriginal(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '发送原图',
    );
    return '$_temp0';
  }

  @override
  String conversationOriginalText(int count, String size) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '原图一共 $size',
      one: '原图 $size',
    );
    return '$_temp0。不开的话，发的是压缩过的，更快，也更省流量。';
  }

  @override
  String get conversationOriginalEither => '不管发哪一种，拍摄的地点和相机的信息都会去掉。';

  @override
  String conversationPicturesTooLarge(int count, String limit) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '它们',
      one: '它',
    );
    return '有 $count 张超过 $limit，发不了原图。关掉“发送原图”，或者去掉$_temp0。';
  }

  @override
  String conversationPicturesBroken(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '第 1 张图片读不出来，发不了。去掉它，再发别的。',
      one: '这张图片读不出来，发不了。',
    );
    return '$_temp0';
  }

  @override
  String conversationPicturesSend(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '发送 $count 张',
      one: '发送',
    );
    return '$_temp0';
  }

  @override
  String get conversationBackspace => '退格';

  @override
  String get conversationEmojiFaces => '表情和手势';

  @override
  String get conversationEmojiNature => '动物和自然';

  @override
  String get conversationEmojiFood => '食物和饮料';

  @override
  String get conversationEmojiActivity => '活动和出行';

  @override
  String get conversationEmojiObjects => '物品';

  @override
  String get conversationEmojiSymbols => '符号';

  @override
  String conversationTooLong(int max, int over) {
    return '最多 $max 个字，现在多了 $over 个。';
  }

  @override
  String conversationTooMany(int max, int over) {
    return '最多提醒 $max 个人，现在多了 $over 个。';
  }

  @override
  String get conversationEveryone => '所有人';

  @override
  String get conversationMentionEveryone => '提醒全体成员';

  @override
  String get conversationMentionMuted => '社群端到端加密，设了免打扰的人不会收到提醒。';

  @override
  String conversationReplyTo(String name) {
    return '回复 $name';
  }

  @override
  String get conversationReplyToSelf => '回复自己';

  @override
  String get conversationReplyToUnknown => '回复一条消息';

  @override
  String get conversationReplyCancel => '不引用';

  @override
  String get conversationMe => '我';

  @override
  String get conversationPeer => '对方';

  @override
  String get conversationCopy => '复制';

  @override
  String get conversationQuote => '引用';

  @override
  String get conversationForward => '转发';

  @override
  String get conversationOpen => '用别的 App 打开';

  @override
  String get conversationSave => '另存到手机';

  @override
  String get conversationSaved => '已经另存到手机';

  @override
  String get conversationOpensNowhere => '没有能打开它的 App';

  @override
  String get conversationOpensNowhereText =>
      '手机上没有能打开这个文件的 App。可以先另存到手机，装好以后再打开。';

  @override
  String get conversationToPhotos => '存进相册';

  @override
  String get conversationInPhotos => '已经存进相册';

  @override
  String conversationPhotoName(String time) {
    return 'U社 $time';
  }

  @override
  String get conversationNotInPhotos => '没有存进相册';

  @override
  String get conversationPhotosClosed => '手机不让 U社往相册里加图片。在手机的设置里允许以后，再存一次。';

  @override
  String get conversationPhotoUnknown => '手机认不出这张图片的格式。';

  @override
  String get conversationRecall => '撤回';

  @override
  String get conversationRecallTitle => '撤回这条消息？';

  @override
  String get conversationRecallText => '官方 App 会把它从大家的手机上去掉。看过的人可能已经记住或者保存了。';

  @override
  String get conversationDelete => '删除';

  @override
  String get conversationDeleteTitle => '为所有人删除这条消息？';

  @override
  String get conversationMenu => '消息的操作';

  @override
  String get conversationToEnd => '回到最新消息';

  @override
  String conversationToEndUnread(int count) {
    return '$count 条未读，回到最新消息';
  }

  @override
  String get conversationToMention => '去看提到你的消息';

  @override
  String get conversationMessageGone => '找不到这条消息了';

  @override
  String get conversationGoneMeanwhile => '这条消息已经被撤回或者删除了';

  @override
  String get conversationPhoneNoMessage => '这条消息不在这台手机上';

  @override
  String get conversationArchiveNoMessage => '备份文件里没有这条消息';

  @override
  String get conversationAdminsOnly => '只有群主和管理员能在这个频道发言';

  @override
  String get conversationMutedAll => '已经全员禁言，只有群主和管理员能发言';

  @override
  String get conversationCommunityClosing => '社群正在关闭，不能再发言';

  @override
  String conversationMuted(String time) {
    return '你被禁言了，$time 之后可以发言';
  }

  @override
  String get conversationNotInChannel => '你不在这个频道里，不能发言';

  @override
  String get conversationReadOnly => '这台手机现在只能查看，不能发送。';

  @override
  String get conversationSuspended => '服务器的运营者暂停了你的账号，现在不能发送。';

  @override
  String get conversationArchive => '这是备份文件里的会话，只能查看。';

  @override
  String get conversationClosed => '现在不能在这里发消息。';

  @override
  String get conversationScrollTest => '长列表测试';

  @override
  String conversationScrollTestText(String count, int minutes) {
    return 'App 会自己滚动一段有 $count 条消息的会话，量出每一帧要多久。大约 $minutes 分钟。消息都是编造的。';
  }

  @override
  String get conversationScrollTestBefore =>
      '开始之前，请把手机自动锁屏的时间调到 5 分钟以上，并且关掉省电模式。滚动的时候不要切到别的 App。';

  @override
  String get conversationScrollTestDebug => '这是调试用的版本，比正式的版本慢很多，量出来的数不能算。';

  @override
  String get conversationScrollTestStart => '开始';

  @override
  String get conversationScrollTestStop => '停止';

  @override
  String get conversationScrollTestAgain => '再测一次';

  @override
  String get conversationScrollTestCopy => '复制结果';

  @override
  String get conversationScrollTestPassed => '通过';

  @override
  String conversationScrollTestPassedText(String share, String limit) {
    return '超时的帧占 $share，没有超过 $limit。';
  }

  @override
  String get conversationScrollTestFailed => '没有通过';

  @override
  String conversationScrollTestFailedText(String share, String limit) {
    return '超时的帧占 $share，超过了 $limit。';
  }

  @override
  String get conversationScrollTestUnfinished => '没有测完';

  @override
  String get conversationScrollTestUnfinishedText => '中途停下了，所以没有结果。';

  @override
  String get conversationScrollTestFrames => '帧数';

  @override
  String conversationScrollTestLate(String milliseconds) {
    return '超过 $milliseconds 毫秒的帧';
  }

  @override
  String get conversationScrollTestPrepare => '准备一帧';

  @override
  String get conversationScrollTestDraw => '画出一帧';

  @override
  String conversationScrollTestSpread(String median, String p99, String worst) {
    return '一半在 $median 毫秒以内，99% 在 $p99 毫秒以内，最长 $worst 毫秒';
  }

  @override
  String get conversationScrollTestScreen => '屏幕刷新率';

  @override
  String conversationScrollTestHertz(int rate) {
    return '$rate Hz';
  }

  @override
  String get conversationScrollTestTime => '用时';

  @override
  String conversationScrollTestSeconds(int seconds) {
    return '$seconds 秒';
  }

  @override
  String get conversationScrollTestMemory => '占用的内存';

  @override
  String conversationScrollTestMemoryText(
    String before,
    String most,
    String after,
  ) {
    return '开始 $before，最高 $most，结束 $after';
  }
}
