// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'conversation_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class ConversationLocalizationsEn extends ConversationLocalizations {
  ConversationLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get conversationToday => 'Today';

  @override
  String get conversationNewMessages => 'New messages';

  @override
  String get conversationHandedOver =>
      'The messages above are from before this phone was here. The app cannot check who wrote them.';

  @override
  String get conversationHandedOverFrom =>
      'From here on, the app cannot check who wrote the messages, because this phone was not here then.';

  @override
  String get conversationHandedOverTo =>
      'From here on, the app can check again who wrote the messages.';

  @override
  String get conversationBeginning => 'The conversation begins here';

  @override
  String get conversationEmpty => 'No messages yet';

  @override
  String get conversationHistoryDeleted =>
      'Older messages are past the retention period and gone from the server';

  @override
  String get conversationHistoryOff =>
      'The owner does not show messages from before you joined';

  @override
  String get conversationHistoryWithoutKeys =>
      'You joined without the keys of older messages, so you see only what came after';

  @override
  String get conversationArchiveStart => 'The backup file has nothing older';

  @override
  String get conversationPhoneStart => 'Older messages are not on this phone';

  @override
  String get conversationPhoneEmpty =>
      'None of these messages are on this phone';

  @override
  String get conversationOlderFailed =>
      'Older messages did not load. Tap to try again';

  @override
  String get conversationNewerFailed =>
      'Newer messages did not load. Tap to try again';

  @override
  String get conversationGap => 'Some messages are missing here';

  @override
  String get conversationGapFailed =>
      'Some messages are missing here. Tap to try again';

  @override
  String get conversationPhoneGap =>
      'Some messages that belong here are not on this phone';

  @override
  String get conversationArchiveGap =>
      'Some messages that belong here are not in the backup file';

  @override
  String get conversationChatStarted =>
      'The chat is open. You can write to each other now';

  @override
  String get conversationPeerLeft => 'They left the chat';

  @override
  String get conversationServerBlocked =>
      'Your server no longer deals with their server, so this chat is over';

  @override
  String get conversationPeerConfirmed =>
      'You confirmed their new identity. From here on messages go to it';

  @override
  String conversationMemberInvited(String who) {
    return '$who invited to the community';
  }

  @override
  String conversationMemberJoined(String name) {
    return '$name joined the community';
  }

  @override
  String conversationMemberLeft(String name) {
    return '$name left the community';
  }

  @override
  String conversationMemberRemoved(String who) {
    return '$who removed from the community';
  }

  @override
  String conversationMemberBanned(String who) {
    return '$who banned from the community';
  }

  @override
  String conversationByOperator(String what) {
    return '$what, by the operator of the server';
  }

  @override
  String conversationMembers(String name, int others, int count) {
    String _temp0 = intl.Intl.pluralLogic(
      others,
      locale: localeName,
      other: '$name and $others others were',
      one: '$name and 1 other were',
      zero: '$name was',
    );
    return '$_temp0';
  }

  @override
  String conversationMembersUnnamed(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count members were',
      one: 'A member was',
    );
    return '$_temp0';
  }

  @override
  String get conversationSomebody => 'A member';

  @override
  String conversationChannelRenamed(String name) {
    return 'The channel is now called “$name”';
  }

  @override
  String get conversationEncrypted =>
      'From here on messages are end-to-end encrypted';

  @override
  String get conversationRecalledOwn => 'You recalled a message';

  @override
  String get conversationRecalledPeer => 'They recalled a message';

  @override
  String conversationRecalledBy(String name) {
    return '$name recalled a message';
  }

  @override
  String get conversationDeletedByAdmin => 'An admin deleted a message';

  @override
  String get conversationDeletedOwn => 'An admin deleted a message of yours';

  @override
  String get conversationDeletedByOperator =>
      'The operator of a server deleted a message';

  @override
  String get conversationDeletedOwnByOperator =>
      'The operator of a server deleted a message of yours. Tap here to see why';

  @override
  String get conversationDeletedStillHere =>
      'The operator of a server deleted this message. This phone still has it';

  @override
  String get conversationWhyDeleted => 'See why';

  @override
  String get conversationKeyMissing =>
      'The key of this message has not arrived yet. The message opens by itself when it does';

  @override
  String get conversationNotThereYet =>
      'This message was sent before you joined or just after, or before you logged in on this phone, so it cannot be read here. If it stays like this, you can ask for it to be sent again';

  @override
  String get conversationDamaged =>
      'This message is damaged and cannot be read';

  @override
  String get conversationUnknown =>
      'Update the app to see this kind of message';

  @override
  String get conversationNotEncrypted =>
      'Somebody sent a message without encryption. Nobody can say who wrote it';

  @override
  String get conversationUnknownDevice =>
      'A message came from a device that nobody vouches for. Nobody can say who wrote it';

  @override
  String get conversationShowAnyway => 'Show it';

  @override
  String get conversationMaybeMadeUp =>
      'This could be made up. Do not rely on it';

  @override
  String get conversationOldBackup =>
      'From a backup made before a change of keys. Nobody can check who wrote it';

  @override
  String get conversationNameless => 'Member without a name';

  @override
  String conversationOpenMember(String name) {
    return 'About $name';
  }

  @override
  String get conversationMention => 'Mention this person';

  @override
  String get conversationOwner => 'Owner';

  @override
  String get conversationAdmin => 'Admin';

  @override
  String get conversationWholeText => 'Show all';

  @override
  String get conversationWholeTextTitle => 'Message';

  @override
  String get conversationImage => '[Image]';

  @override
  String get conversationVoice => '[Voice message]';

  @override
  String get conversationVideo => '[Video]';

  @override
  String conversationFile(String name) {
    return '[File] $name';
  }

  @override
  String get conversationUnknownKind => '[Update the app to see this]';

  @override
  String get conversationRecalled => '[Recalled]';

  @override
  String get conversationQuoteMissing => 'The original message is not here';

  @override
  String conversationQuoteRead(String name, String text) {
    return 'Quoted message. $name: $text';
  }

  @override
  String get conversationDirect => 'Direct';

  @override
  String get conversationRelayed => 'Relayed';

  @override
  String get conversationViaServer => 'Via server';

  @override
  String get conversationWaiting => 'Waiting';

  @override
  String get conversationSending => 'Sending';

  @override
  String get conversationSent => 'Sent';

  @override
  String get conversationDelivered => 'Delivered';

  @override
  String get conversationAsks => 'Your call';

  @override
  String get conversationNotReceived => 'Not received';

  @override
  String get conversationFailed => 'Failed';

  @override
  String get conversationMayBeSent => 'Possibly sent';

  @override
  String get conversationNotRecalled => 'Not recalled';

  @override
  String conversationNotRecalledText(String reason) {
    return 'Not recalled: everybody can still see it. $reason';
  }

  @override
  String get conversationRecallAgain => 'Try to recall it again';

  @override
  String get conversationWaitsForNetwork =>
      'The server cannot be reached. The message goes by itself once it can.';

  @override
  String get conversationWaitsByMyChoice =>
      'They cannot be reached now, and this one waits on your phone. It goes by itself once they open the app.';

  @override
  String get conversationWaitsByPeerChoice =>
      'They cannot be reached now and chose “never through the server”. The message waits on your phone and goes by itself once they open the app.';

  @override
  String get conversationWaitsByBothChoices =>
      'They cannot be reached now, and both of you chose “never through the server”. The message waits on your phone and goes by itself once they open the app.';

  @override
  String get conversationWaitsForPeerChoice =>
      'They cannot be reached now, and the app does not know yet whether they chose “never through the server”. The message waits on your phone and goes by itself once they open the app.';

  @override
  String get conversationWaitsForIdentity =>
      'Their identity is not confirmed yet. The message goes by itself once it is.';

  @override
  String get conversationWaitsForLargeFile =>
      'They cannot be reached now, and the file is larger than the server takes. The message waits on your phone and goes by itself once they open the app.';

  @override
  String get conversationWaitsForDownload =>
      'They have the message, but not its file yet. That goes once they tap Download.';

  @override
  String get conversationWaitsFromBackup =>
      'This message came with a backup, still unsent.';

  @override
  String get conversationAsksText =>
      'They cannot be reached now. May this one go through the server? The server keeps it encrypted and cannot read it.';

  @override
  String get conversationAllow => 'Allow this one';

  @override
  String get conversationAllowServer => 'Let this one go via the server';

  @override
  String get conversationKeepWaiting => 'Keep waiting';

  @override
  String get conversationNudge => 'Ask them to come online';

  @override
  String get conversationNudgeAgain => 'Ask again';

  @override
  String get conversationNudgeAsk => 'Ask them to open the app?';

  @override
  String get conversationNudgeText =>
      'This sends a reminder to their phone. It says that it is you who asks, and nothing about your messages. It goes through the servers and the phone’s push service. They may have turned such reminders off, and nobody learns whether the phone rang.';

  @override
  String get conversationNudgeSend => 'Send the reminder';

  @override
  String get conversationNudgeSent => 'The reminder has gone out';

  @override
  String conversationNudgedAt(String time) {
    return 'You asked them at $time';
  }

  @override
  String get conversationSendNow => 'Send';

  @override
  String get conversationSendAgain => 'Send it again';

  @override
  String get conversationNotReceivedText =>
      'They did not fetch it before the server’s retention period ended, and the server deleted it. It goes again by itself once they open the app.';

  @override
  String get conversationImageLabel => 'Image';

  @override
  String get conversationImageFailed =>
      'The image did not load. Tap to try again';

  @override
  String get conversationImageNoPreview => 'No preview. Tap to open the image';

  @override
  String get conversationImageBroken => 'This image cannot be opened';

  @override
  String get conversationImageGone => 'The image is gone';

  @override
  String conversationVoiceLabel(String length) {
    return 'Voice message, $length';
  }

  @override
  String get conversationVoicePlay => 'play';

  @override
  String get conversationVoicePause => 'pause';

  @override
  String get conversationVoiceGone => 'The voice message is gone';

  @override
  String get conversationVoiceBroken => 'This voice message cannot be played';

  @override
  String get conversationFileNameless => 'File without a name';

  @override
  String get conversationDownload => 'Download';

  @override
  String get conversationStopDownload => 'Stop the download';

  @override
  String conversationProgress(String done, String total) {
    return '$done of $total';
  }

  @override
  String get conversationPaused =>
      'Paused. It goes on by itself once they open the app';

  @override
  String get conversationPausedBlocked =>
      'Paused. It goes on by itself once you unblock them';

  @override
  String get conversationPausedIdentity =>
      'Paused. It goes on by itself once their identity is confirmed';

  @override
  String get conversationDownloadFailed => 'The download failed';

  @override
  String get conversationDownloadNoSpace =>
      'The download failed: this phone has no space left';

  @override
  String get conversationDownloadNotAsSent =>
      'The download failed: the server gave a different file';

  @override
  String get conversationFileNotAsSent =>
      'The server gave a different file from the one that was sent, so the app did not keep it. You can ask the sender to send it again.';

  @override
  String get conversationFileGone => 'The file is gone';

  @override
  String get conversationArchiveNoImage =>
      'This image is not in the backup file';

  @override
  String get conversationArchiveNoVoice =>
      'This voice message is not in the backup file';

  @override
  String get conversationArchiveNoFile => 'This file is not in the backup file';

  @override
  String get conversationArchiveOnlySmall =>
      'The backup file has only this small version';

  @override
  String get conversationPhoneNoImage => 'This image is not on this phone';

  @override
  String get conversationPhoneNoVoice =>
      'This voice message is not on this phone';

  @override
  String get conversationPhoneNoFile => 'This file is not on this phone';

  @override
  String get conversationPhoneOnlySmall =>
      'This phone has only this small version';

  @override
  String conversationFileTooLarge(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': 'This file is too large.',
      'other': 'This file is too large. The most is $limit.',
    });
    return '$_temp0';
  }

  @override
  String get conversationFileUnreadable =>
      'This file cannot be read. It may be only in cloud storage: download it to this phone first, then try again.';

  @override
  String get conversationFileEmpty =>
      'This file is empty, so there is nothing to send.';

  @override
  String get conversationFileExpired =>
      'This message could not go out for days, and the server no longer keeps its file. Sending it again uploads the file again.';

  @override
  String get conversationFileNotHere =>
      'Its file is not on this phone, so it cannot be sent.';

  @override
  String conversationSpaceCommunity(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': ' ($limit)',
    });
    return 'This community’s space for files$_temp0 is used up. More can go up once the owner or an admin has deleted some group files.';
  }

  @override
  String conversationSpaceMember(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': ' ($limit)',
    });
    return 'Your space for files in this community$_temp0 is used up. More can go up once you have deleted some of the group files that you uploaded.';
  }

  @override
  String conversationSpaceAccount(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': ' ($limit)',
    });
    return 'Your account’s space for files$_temp0 is used up. More can go up once you have deleted some of the group files that you uploaded.';
  }

  @override
  String get conversationSpaceUnknown =>
      'The server has no space left for this file.';

  @override
  String get conversationField => 'Message';

  @override
  String get conversationSend => 'Send';

  @override
  String get conversationEmoji => 'Emoji';

  @override
  String get conversationKeyboard => 'Keyboard';

  @override
  String get conversationSpeak => 'Voice message';

  @override
  String get conversationVoiceHold => 'Hold to talk';

  @override
  String get conversationVoiceRecord => 'Record a voice message';

  @override
  String get conversationVoiceReleaseSend =>
      'Let go to send, slide up to cancel';

  @override
  String get conversationVoiceReleaseDiscard => 'Let go to cancel';

  @override
  String get conversationVoiceRecording => 'Recording';

  @override
  String conversationVoiceLeft(int seconds) {
    String _temp0 = intl.Intl.pluralLogic(
      seconds,
      locale: localeName,
      other: '$seconds seconds',
      one: 'One second',
    );
    return '$_temp0 left';
  }

  @override
  String conversationVoiceFull(int seconds) {
    return 'That is the full $seconds seconds';
  }

  @override
  String get conversationVoiceBrokenOff =>
      'The recording broke off. What came before is still here';

  @override
  String get conversationMicrophoneNotAllowed =>
      'U社 cannot use the microphone yet';

  @override
  String get conversationMicrophoneNotAllowedText =>
      'Recording needs the microphone. Allow it in the phone’s settings. What you record stays on this phone until you send it.';

  @override
  String get conversationMicrophoneMissing =>
      'This phone has no working microphone';

  @override
  String get conversationMicrophoneBusy =>
      'The microphone did not start. Another app may be using it, for a call for example. Try again when it is done.';

  @override
  String get conversationAttach => 'Pictures and files';

  @override
  String get conversationPictures => 'Pictures';

  @override
  String get conversationFiles => 'File';

  @override
  String get conversationReading => 'Reading';

  @override
  String conversationRouteDirect(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': ', however large they are',
      'other': ', up to $limit',
    });
    return 'Files go straight to their phone now$_temp0.';
  }

  @override
  String conversationRouteRelayed(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': ', up to $limit',
    });
    return 'Files go through a relay now$_temp0.';
  }

  @override
  String conversationRouteServer(String limit) {
    String _temp0 = intl.Intl.selectLogic(limit, {
      'none': '',
      'other': ', up to $limit',
    });
    return 'Files go through the server$_temp0.';
  }

  @override
  String get conversationRouteNoFiles =>
      'Your phones reach each other only through a relay now, and that takes messages but no files.';

  @override
  String get conversationRouteWaits =>
      'Their phone cannot be reached now. Files go once it can.';

  @override
  String conversationFileSend(String name) {
    return 'Send “$name”?';
  }

  @override
  String get conversationFileAsItIs =>
      'Photos and videos often say where and when they were taken. The app cannot take that out of this one, and whoever gets it can see it.';

  @override
  String get conversationFileSendAsItIs => 'Send as it is';

  @override
  String get conversationPicturesTitle => 'Send pictures';

  @override
  String conversationPictureOf(int number, int count, String size) {
    return 'Picture $number of $count, $size';
  }

  @override
  String get conversationPictureTooLarge => 'Too large';

  @override
  String conversationPictureLeaveOut(int number) {
    return 'Leave out picture $number';
  }

  @override
  String conversationPicturesUnreadable(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other:
          '$count pictures could not be read and are not here. They may still be',
      one: 'One picture could not be read and is not here. It may still be',
    );
    return '$_temp0 in cloud storage: choose again once there is a network.';
  }

  @override
  String conversationPicturesTooMany(int max, int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count more are',
      one: 'One more is',
    );
    return 'At most $max pictures go at a time. $_temp0 not here.';
  }

  @override
  String conversationOriginal(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'originals',
      one: 'original',
    );
    return 'Send the $_temp0';
  }

  @override
  String conversationOriginalText(int count, String size) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$size in all. Otherwise smaller versions go',
      one: '$size. Otherwise a smaller version goes',
    );
    return '$_temp0, which is faster and takes less data.';
  }

  @override
  String get conversationOriginalEither =>
      'Either way, where a picture was taken and with what camera is taken out.';

  @override
  String conversationPicturesTooLarge(int count, String limit) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count pictures are',
      one: 'One picture is',
    );
    String _temp1 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'them',
      one: 'it',
    );
    return '$_temp0 larger than $limit, which is too large for the original. Turn the originals off, or leave $_temp1 out.';
  }

  @override
  String conversationPicturesBroken(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'The first picture cannot be read and does not go. Leave it out, then send the others.',
      one: 'This picture cannot be read and does not go.',
    );
    return '$_temp0';
  }

  @override
  String conversationPicturesSend(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Send $count pictures',
      one: 'Send',
    );
    return '$_temp0';
  }

  @override
  String get conversationBackspace => 'Delete';

  @override
  String get conversationEmojiFaces => 'Faces and hands';

  @override
  String get conversationEmojiNature => 'Animals and nature';

  @override
  String get conversationEmojiFood => 'Food and drink';

  @override
  String get conversationEmojiActivity => 'Activities and travel';

  @override
  String get conversationEmojiObjects => 'Objects';

  @override
  String get conversationEmojiSymbols => 'Symbols';

  @override
  String conversationTooLong(int max, int over) {
    return 'At most $max characters. This is $over too many.';
  }

  @override
  String conversationTooMany(int max, int over) {
    return 'At most $max people can be mentioned. This is $over too many.';
  }

  @override
  String get conversationEveryone => 'everyone';

  @override
  String get conversationMentionEveryone => 'Mention everyone';

  @override
  String get conversationMentionMuted =>
      'The community is end-to-end encrypted: people who muted it are not notified.';

  @override
  String conversationReplyTo(String name) {
    return 'Reply to $name';
  }

  @override
  String get conversationReplyToSelf => 'Reply to yourself';

  @override
  String get conversationReplyToUnknown => 'Reply to a message';

  @override
  String get conversationReplyCancel => 'Remove the quote';

  @override
  String get conversationMe => 'You';

  @override
  String get conversationPeer => 'They';

  @override
  String get conversationCopy => 'Copy';

  @override
  String get conversationQuote => 'Quote';

  @override
  String get conversationForward => 'Forward';

  @override
  String get conversationOpen => 'Open in another app';

  @override
  String get conversationSave => 'Save a copy';

  @override
  String get conversationSaved => 'Copy saved';

  @override
  String get conversationOpensNowhere => 'No app for this file';

  @override
  String get conversationOpensNowhereText =>
      'No app on this phone opens this file. You can save a copy now and open it once you have one.';

  @override
  String get conversationToPhotos => 'Save to photos';

  @override
  String get conversationInPhotos => 'Saved to photos';

  @override
  String conversationPhotoName(String time) {
    return 'U社 $time';
  }

  @override
  String get conversationNotInPhotos => 'Not saved to photos';

  @override
  String get conversationPhotosClosed =>
      'The phone does not let U社 add to your photos. Allow it in the phone’s settings, then save the picture again.';

  @override
  String get conversationPhotoUnknown =>
      'The phone does not know the format of this picture.';

  @override
  String get conversationRecall => 'Recall';

  @override
  String get conversationRecallTitle => 'Recall this message?';

  @override
  String get conversationRecallText =>
      'The official app removes it from everybody’s phone. Whoever has seen it may remember it or have kept it.';

  @override
  String get conversationDelete => 'Delete';

  @override
  String get conversationDeleteTitle => 'Delete this message for everyone?';

  @override
  String get conversationMenu => 'Actions for the message';

  @override
  String get conversationToEnd => 'Go to the latest message';

  @override
  String conversationToEndUnread(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count unread messages',
      one: '1 unread message',
    );
    return '$_temp0. Go to the latest';
  }

  @override
  String get conversationToMention => 'Go to where you are mentioned';

  @override
  String get conversationMessageGone => 'The message cannot be found';

  @override
  String get conversationGoneMeanwhile =>
      'The message has been recalled or deleted';

  @override
  String get conversationPhoneNoMessage => 'The message is not on this phone';

  @override
  String get conversationArchiveNoMessage =>
      'The message is not in the backup file';

  @override
  String get conversationAdminsOnly =>
      'Only the owner and the admins write in this channel';

  @override
  String get conversationMutedAll =>
      'Everyone is muted except the owner and the admins';

  @override
  String get conversationCommunityClosing =>
      'This community is being closed. Nobody can write in it any more.';

  @override
  String conversationMuted(String time) {
    return 'You are muted until $time';
  }

  @override
  String get conversationNotInChannel => 'You are not in this channel';

  @override
  String get conversationReadOnly => 'This phone can only read now, not send.';

  @override
  String get conversationSuspended =>
      'The operator of your server has suspended your account, so you cannot send anything now.';

  @override
  String get conversationArchive =>
      'This conversation is from a backup file. You can only read it.';

  @override
  String get conversationClosed => 'You cannot write here now.';

  @override
  String get conversationScrollTest => 'Long list test';

  @override
  String conversationScrollTestText(String count, int minutes) {
    return 'The app scrolls through a conversation of $count messages by itself and measures how long each frame takes. That is about $minutes minutes. The messages are made up.';
  }

  @override
  String get conversationScrollTestBefore =>
      'Before you start, let the screen stay on for more than 5 minutes and turn off power saving. Do not switch to another app while it scrolls.';

  @override
  String get conversationScrollTestDebug =>
      'This is a debug build, which is much slower than the real app. Its numbers do not count.';

  @override
  String get conversationScrollTestStart => 'Start';

  @override
  String get conversationScrollTestStop => 'Stop';

  @override
  String get conversationScrollTestAgain => 'Test again';

  @override
  String get conversationScrollTestCopy => 'Copy the result';

  @override
  String get conversationScrollTestPassed => 'Passed';

  @override
  String conversationScrollTestPassedText(String share, String limit) {
    return '$share of the frames were late, which is within $limit.';
  }

  @override
  String get conversationScrollTestFailed => 'Not passed';

  @override
  String conversationScrollTestFailedText(String share, String limit) {
    return '$share of the frames were late, which is more than $limit.';
  }

  @override
  String get conversationScrollTestUnfinished => 'Not finished';

  @override
  String get conversationScrollTestUnfinishedText =>
      'It stopped on the way, so there is no result.';

  @override
  String get conversationScrollTestFrames => 'Frames';

  @override
  String conversationScrollTestLate(String milliseconds) {
    return 'Frames over $milliseconds ms';
  }

  @override
  String get conversationScrollTestPrepare => 'Preparing a frame';

  @override
  String get conversationScrollTestDraw => 'Drawing a frame';

  @override
  String conversationScrollTestSpread(String median, String p99, String worst) {
    return 'Half within $median ms, 99% within $p99 ms, $worst ms at most';
  }

  @override
  String get conversationScrollTestScreen => 'Refresh rate of the screen';

  @override
  String conversationScrollTestHertz(int rate) {
    return '$rate Hz';
  }

  @override
  String get conversationScrollTestTime => 'Time';

  @override
  String conversationScrollTestSeconds(int seconds) {
    return '$seconds s';
  }

  @override
  String get conversationScrollTestMemory => 'Memory';

  @override
  String conversationScrollTestMemoryText(
    String before,
    String most,
    String after,
  ) {
    return '$before at first, $most at most, $after at the end';
  }
}
