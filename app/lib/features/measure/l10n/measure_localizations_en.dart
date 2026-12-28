// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'measure_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MeasureLocalizationsEn extends MeasureLocalizations {
  MeasureLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get measureTitle => 'Measurements';

  @override
  String get measureAbout =>
      'This app only measures; you cannot chat with it. The results stay on this phone until you share them. They hold no messages, accounts or IP addresses.';

  @override
  String get measureTests => 'What to measure';

  @override
  String get measureConnection => 'Connecting to the test server';

  @override
  String get measureConnectionAbout =>
      'Whether it works on your network, and how long it takes. About 5 minutes';

  @override
  String get measureArchive => 'Message history';

  @override
  String get measureArchiveAbout =>
      'How fast this phone opens and scrolls a million messages. About 15 minutes';

  @override
  String get measureScrolling => 'Scrolling a long conversation';

  @override
  String get measureScrollingAbout =>
      'How smooth the picture is while ten thousand messages go by. About 4 minutes. Copy the result on its page when it is done';

  @override
  String get measureNotices => 'Notifications';

  @override
  String get measureNoticesAbout =>
      'Whether notifications of new messages come while the app is closed, and how late. Takes a day, while you use the phone as always';

  @override
  String get measureResults => 'Results';

  @override
  String get measureNoResults => 'No results yet';

  @override
  String measureResultCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count results',
      one: '1 result',
    );
    return '$_temp0';
  }

  @override
  String get measurePhone => 'This phone';

  @override
  String get measureModel => 'Model';

  @override
  String get measureSystem => 'System';

  @override
  String get measureKernel => 'Kernel';

  @override
  String get measureKey => 'Key kept in';

  @override
  String get measureKeyInHardware => 'Secure hardware';

  @override
  String get measureKeyInSoftware => 'Software of the system';

  @override
  String get measureServer => 'Server address';

  @override
  String get measureServerHelper => 'Starts with https://';

  @override
  String get measureNetwork => 'Network';

  @override
  String get measureNetworkHelper =>
      'Carrier, kind of network and city, such as Mobile-5G-Guangzhou. Change it when you change the network';

  @override
  String get measureConnectionHow =>
      'Ten rounds, 30 seconds apart, take about 5 minutes. Stay in this app meanwhile, and turn off any VPN.';

  @override
  String get measureStart => 'Start';

  @override
  String get measureStop => 'Stop';

  @override
  String get measureRunning => 'Measuring';

  @override
  String measureRounds(int done, int total) {
    return '$done of $total rounds';
  }

  @override
  String get measureLeave => 'Stop measuring and leave?';

  @override
  String get measureLeaveConnection => 'The results so far stay.';

  @override
  String get measureLeaveArchive =>
      'The messages written so far are deleted, and the next time starts from the beginning.';

  @override
  String get measureSaved =>
      'The results are saved. Please share them with us.';

  @override
  String get measureShare => 'Share';

  @override
  String get measureDelete => 'Delete';

  @override
  String get measureDeleteAsk => 'Delete these results?';

  @override
  String get measureDeleteText =>
      'You cannot get them back unless you have shared them.';

  @override
  String get measureArchiveHow =>
      'The app writes made-up messages, then opens and scrolls them as you would. In between you close the app and open it again. It neither reads nor changes your own messages.';

  @override
  String get measureArchiveSize => 'How many messages';

  @override
  String get measureArchiveMillion => 'One million';

  @override
  String get measureArchiveMillionAbout =>
      'Needs 1.4 GB of space, and 5 to 10 minutes to write';

  @override
  String get measureArchiveTenth => 'One hundred thousand';

  @override
  String get measureArchiveTenthAbout =>
      'For phones without much space, needs 320 MB';

  @override
  String get measureFilling => 'Writing messages';

  @override
  String measureFilled(String done, String total) {
    return '$done of $total';
  }

  @override
  String get measureRestart =>
      'The messages are written. Please restart your phone, open this app again and come back to this page.';

  @override
  String get measureReady =>
      'Ready for the second half, about 1 minute. Please stay in this app.';

  @override
  String get measureContinue => 'Continue';

  @override
  String get measureDiscard => 'Do not measure, delete the messages';

  @override
  String get measurePlug =>
      'Please plug in the charger, and stay in this app while it measures.';

  @override
  String measureMilliseconds(String ms) {
    return '$ms ms';
  }

  @override
  String measureSeconds(String s) {
    return '$s s';
  }

  @override
  String measureSpread(int count, String time) {
    return '$count times, 9 of 10 within $time';
  }

  @override
  String measureFailed(int count, String reasons) {
    return '$count failed: $reasons';
  }

  @override
  String get measureNever => 'Never worked';

  @override
  String measureLimitMet(String limit) {
    return 'Within the limit of $limit';
  }

  @override
  String measureLimitMissed(String limit) {
    return 'Over the limit of $limit';
  }

  @override
  String measureFamilyStep(String step, String family) {
    return '$step, $family';
  }

  @override
  String measureReasonTimes(String reason, int count) {
    return '$reason ($count)';
  }

  @override
  String get measureReasonComma => ', ';

  @override
  String get measureStepDns => 'Looking up the name';

  @override
  String get measureStepTcp => 'Connecting';

  @override
  String get measureStepTls => 'TLS handshake';

  @override
  String get measureStepVersions => 'Reading the versions';

  @override
  String get measureStepServerInfo => 'Reading the server\'s details';

  @override
  String get measureStepStunUdp => 'Relay over UDP';

  @override
  String get measureStepStunTcp => 'Relay over TCP';

  @override
  String get measureStepStunTcp443 => 'Relay over TCP, port 443';

  @override
  String get measureStepAppStart => 'Starting the app';

  @override
  String get measureStepArchiveFill => 'Writing all messages';

  @override
  String get measureStepArchiveFillSlowest => 'Slowest write of 200 messages';

  @override
  String get measureStepArchiveReceive => 'Taking in a message';

  @override
  String get measureStepArchiveOpen => 'Opening the history';

  @override
  String get measureStepArchiveList => 'Until the list of chats shows';

  @override
  String get measureStepArchiveOtherPreviews =>
      'Latest messages of the other chats';

  @override
  String get measureStepArchiveFirstChat => 'Opening the first chat';

  @override
  String get measureStepArchiveFirstPage => 'Scrolling up the first page';

  @override
  String get measureStepArchiveChat => 'Opening a chat';

  @override
  String get measureStepArchivePage => 'Scrolling up a page';

  @override
  String get measureStepArchiveJump => 'Jumping to an old message';

  @override
  String get measureStepArchiveExport => 'Reading all for a backup';

  @override
  String get measureStepArchiveDeleteChat => 'Deleting the largest chat';

  @override
  String get measureErrorDns => 'name not found';

  @override
  String get measureErrorTimeout => 'timeout';

  @override
  String get measureErrorRefused => 'refused';

  @override
  String get measureErrorReset => 'reset';

  @override
  String get measureErrorClosed => 'closed';

  @override
  String get measureErrorTls => 'TLS failed';

  @override
  String get measureErrorCertificate => 'wrong certificate';

  @override
  String get measureErrorUnreachable => 'unreachable';

  @override
  String get measureErrorAnswer => 'something else answered';

  @override
  String measureErrorHttp(String status) {
    return 'server answered $status';
  }

  @override
  String measureErrorOther(String code) {
    return 'other: $code';
  }

  @override
  String get measureBusy =>
      'Another measurement is still going on. Please wait a moment.';

  @override
  String get measureServerInvalid =>
      'This address does not work. It has to start with https://, followed by the name of the server.';

  @override
  String get measureNoticesHow =>
      'The app makes two accounts on the test server that are used only once, and has the server send messages at random times over a day. Close the app and use the phone as always. Come back the next day to see how many came, and how late.';

  @override
  String get measureServerName => 'Server name';

  @override
  String get measureServerNameHelper =>
      'The name of the test server, such as chat.example.org';

  @override
  String get measureInviteCode => 'Invite code';

  @override
  String get measureInviteCodeHelper =>
      'Leave it empty if we have not given you one';

  @override
  String get measurePrepare => 'Prepare';

  @override
  String get measureNoticesWay => 'How the phone hears of messages';

  @override
  String get measureWayApple => 'Apple push';

  @override
  String get measureWayGoogle => 'Google push';

  @override
  String get measureWayGoogleAbout => 'Needs Google Play services on the phone';

  @override
  String get measureWayUnifiedPush => 'UnifiedPush';

  @override
  String get measureWayUnifiedPushAbout =>
      'Needs an app that supports it, such as ntfy';

  @override
  String get measureWayOwnConnection => 'App stays connected';

  @override
  String get measureWayOwnConnectionAbout =>
      'Needs nothing else, but takes more battery';

  @override
  String get measureNoticesRegistering => 'Registering, a few seconds';

  @override
  String get measureNoticesNotAllowed =>
      'This app may not show notifications, so none can come. Allow them in the settings of the phone, then come back here.';

  @override
  String get measureNoticesNoService =>
      'This way does not work on this phone. Choose another one: “App stays connected” works on every phone.';

  @override
  String get measureNoticesNotSupported =>
      'Your UnifiedPush uses a push service that is not on our list. Have it use another one, or choose “App stays connected”.';

  @override
  String get measureNoticesHeldBack =>
      'Once the phone sleeps it may keep this app offline, and notifications come late. Tap “Allow” to change that, or measure without to see what it is like.';

  @override
  String get measureNoticesAllow => 'Allow';

  @override
  String get measureNoticesTime => 'How long';

  @override
  String get measureNoticesDay => 'One day';

  @override
  String get measureNoticesHour => 'One hour, to try it';

  @override
  String measureNoticesMessages(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages',
      one: '1 message',
    );
    return '$_temp0';
  }

  @override
  String get measurePhoneSettings => 'Phone settings';

  @override
  String get measurePhoneSettingsHelper =>
      'About saving battery and starting apps, such as Autostart off, battery default. Change it when you change them';

  @override
  String get measurePhoneSettingsOpen => 'Change them on the phone';

  @override
  String measureNoticesOn(String time) {
    return 'The first message comes in a minute: wait for it. Then close the app and use the phone as always. The test is over at $time. Come back here after that.';
  }

  @override
  String get measureNoticesOver => 'The test is over. Save the results now.';

  @override
  String get measureNoticesLook => 'Show the results so far';

  @override
  String get measureNoticesEnd => 'End and save';

  @override
  String get measureNoticesEndAsk => 'End it now?';

  @override
  String get measureNoticesEndText =>
      'The messages after this do not count. The results so far are saved.';

  @override
  String get measureNoticesDiscard => 'Give up';

  @override
  String get measureNoticesDiscardAsk => 'Throw the results away?';

  @override
  String get measureNoticesDiscardText =>
      'The results so far are deleted for good.';

  @override
  String get measureIcon => 'Number on the icon';

  @override
  String get measureIconAbout =>
      'Whether the icon on the home screen has a number when notifications come. Have a look, it takes less than a minute';

  @override
  String measureIconHow(int count) {
    return 'Tap the button below: the app shows a notification, and asks the home screen for a $count on its icon. Go to the home screen, look at the icon of the app, then come back and choose what you have seen.';
  }

  @override
  String get measureIconShow => 'Show a notification';

  @override
  String get measureIconSeen => 'What is on the icon';

  @override
  String measureIconNumber(int count) {
    return 'The number $count';
  }

  @override
  String get measureIconOther => 'Another number';

  @override
  String get measureIconDot => 'Only a dot';

  @override
  String get measureIconNothing => 'Nothing';

  @override
  String measureMinutes(String min) {
    return '$min min';
  }

  @override
  String get measureErrorMissing => 'did not come';

  @override
  String get measureAccountInUse =>
      'There is an account in this app that was not made for a test, so it was left alone. Please use another phone for this.';

  @override
  String get measureNothingLater =>
      'This server cannot send messages at a set time, which this needs. Please use the test server that we gave you.';

  @override
  String get measureDirect => 'Connecting two phones';

  @override
  String get measureDirectAbout =>
      'Whether two phones connect directly, and how long it takes. Needs two people, about 2 minutes';

  @override
  String get measureDirectHow =>
      'Two people, each with a phone on their own network: one phone waits, the other one connects to it 20 times, which takes about 2 minutes. The two phones see each other\'s IP addresses. The results do not hold them, only what each of you writes about the network.';

  @override
  String get measureDirectPrepare =>
      'First the app makes an account on the test server that is used only once. Both phones need one.';

  @override
  String get measurePlace => 'Where this phone is';

  @override
  String get measureInMainland => 'Mainland China';

  @override
  String get measureElsewhere => 'Somewhere else';

  @override
  String get measureRole => 'What this phone does';

  @override
  String get measureRoleWait => 'Waits for the other phone';

  @override
  String get measureRoleConnect =>
      'Connects to the other phone and keeps the results';

  @override
  String get measureTestAccount => 'Test account of this phone';

  @override
  String get measureTestAccountAbout =>
      'Send it to the other person, who types it in. Do not send it to anyone else: whoever has it can connect too, and sees the IP address of this phone.';

  @override
  String get measureWait => 'Start waiting';

  @override
  String get measureWaiting =>
      'Waiting for the other phone. Please stay in this app';

  @override
  String measureWaitingCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Connected $count times',
      one: 'Connected once',
      zero: 'No connection yet',
    );
    return '$_temp0';
  }

  @override
  String get measureOtherAccount => 'Test account of the other phone';

  @override
  String get measureOtherAccountHelper =>
      'On this page of the other phone. It starts with @';

  @override
  String get measureOtherAccountWrong =>
      'This is not a test account. Ask the other person to tap the account, which copies it, and to send it to you.';

  @override
  String get measureNobodyThere =>
      'The other phone does not answer. Ask the other person to tap “Start waiting” and to stay on that page, and check the account.';

  @override
  String get measureLeaveWaiting =>
      'The other phone can no longer connect to this one.';

  @override
  String get measureEndAccount => 'Finish and log out of the test account';

  @override
  String get measureSumDirect => 'Connected directly';

  @override
  String get measureSumRelayed => 'Connected through a relay';

  @override
  String get measureSumFailed => 'Did not connect';

  @override
  String measureSumInTime(String limit) {
    return 'Connected within $limit';
  }

  @override
  String measureSumOf(int part, int total) {
    return '$part of $total';
  }

  @override
  String get measureStepP2pAnswer => 'Until the other phone answers';

  @override
  String get measureStepP2pCandidates => 'Finding its own addresses';

  @override
  String get measureStepP2pHandshake => 'From the answer until connected';

  @override
  String get measureStepP2pDirect => 'Connecting directly, in all';

  @override
  String get measureStepP2pRelayed => 'Connecting through a relay, in all';

  @override
  String get measureStepP2pDirectRtt => 'There and back, directly';

  @override
  String get measureStepP2pRelayedRtt => 'There and back, through a relay';

  @override
  String get measureErrorNoPath => 'no way between the phones works';

  @override
  String get measureErrorPeerLeft => 'the other phone gave up';

  @override
  String get measureErrorPeerUnreachable =>
      'the other phone could not be asked';
}
