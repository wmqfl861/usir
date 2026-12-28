// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'keys_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class KeysLocalizationsZh extends KeysLocalizations {
  KeysLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get keysHeading => '密钥身份';

  @override
  String get keysIntro => '不用邮箱，也不用手机号。这台手机会生成一把密钥，谁拿着它，谁就是这个账号。';

  @override
  String get keysNew => '新建密钥身份';

  @override
  String get keysLogIn => '登录已有的密钥身份';

  @override
  String get keysNoNew => '这台服务器现在不接受新的密钥身份，只能登录已有的。';

  @override
  String get keysRisksHeading => '先确认三件事';

  @override
  String get keysRisksIntro => '密钥身份没有“忘记密码”。请逐条看清楚，打上勾再继续。';

  @override
  String get keysRiskServer => '服务器不保存任何能找回账号的东西。';

  @override
  String get keysRiskBackup => '手机丢了，或者卸载了 App，又没有备份，账号和聊天记录就都找不回来了。';

  @override
  String get keysRiskMakers => '做这个 App 的人也没有办法替你恢复。';

  @override
  String get keysCreate => '都清楚了，生成密钥';

  @override
  String get keysBackupHeading => '备份密钥';

  @override
  String get keysBackupIntro => '备份好并且核对过，才能开始使用。两种办法选一种。';

  @override
  String get keysBackupRiskTitle => '谁拿到备份，谁就是你';

  @override
  String get keysBackupRisk =>
      '拿到备份的人能接管这个账号；被接管以后，你再更换密钥也收不回来。他还能到别的服务器上注册出同样的身份，没见过你新密钥的联系人分辨不出来。';

  @override
  String get keysBackupWords => '抄下 12 个助记词';

  @override
  String get keysWordsHeading => '按顺序抄下这 12 个词';

  @override
  String get keysWordsIntro => '抄在纸上，收在别人看不到的地方。不要截屏或者拍照，也不要发给任何人。';

  @override
  String get keysWordsWrong => '刚才有词对不上。请拿着抄下的词和这里逐个比一遍，把抄错的改过来。下次核对会问别的位置。';

  @override
  String get keysWordsDone => '抄好了，去核对';

  @override
  String get keysWordsToEnglish => '换成英文词';

  @override
  String get keysWordsToChinese => '换成中文词';

  @override
  String get keysWordsChangeTitle => '换一种语言的词？';

  @override
  String get keysWordsChangeText => '会重新生成一把密钥，已经抄下的词就作废了，要重新抄。';

  @override
  String get keysWordsChange => '重新生成';

  @override
  String get keysQuizHeading => '核对抄下的词';

  @override
  String get keysQuizIntro => '看着你抄的那张纸，填出这几个位置的词。';

  @override
  String keysQuizWord(int number) {
    return '第 $number 个词';
  }

  @override
  String get keysQuizCheck => '核对';

  @override
  String get keysRegisterHeading => '备份没有问题';

  @override
  String keysRegisterIntro(String server) {
    return '最后一步：在 $server 上注册这个账号。';
  }

  @override
  String get keysRegisterKeep => '备份要一直留着。换手机，或者重新安装 App 以后，都要用它登录。';

  @override
  String get keysRegister => '注册';

  @override
  String get keysWaitingTitle => '有一个密钥身份还没有注册完';

  @override
  String keysWaitingText(String server) {
    return '密钥已经生成，在这台手机里，要注册到 $server。';
  }

  @override
  String get keysWaitingGo => '接着做';

  @override
  String get keysWaitingDrop => '丢掉';

  @override
  String get keysDropTitle => '丢掉这把密钥？';

  @override
  String get keysDropText => '账号没有注册成功的话，已经抄下的词也就没有用了。';

  @override
  String keysHereText(String server) {
    return '账号在 $server 上。直接用这把密钥登录，不用输入 12 个词。';
  }

  @override
  String get keysHereDropText =>
      '账号已经注册了，这台手机可能是唯一有这把密钥的。没有 12 个词，也没有密钥文件或者备份文件的话，丢掉以后这个账号就找不回来了。';

  @override
  String get keysUnreadableTitle => '手机里有一把读不出来的密钥';

  @override
  String get keysUnreadableText =>
      '谁也用不了它了。要在这台手机上用密钥身份，先丢掉它；有它的备份的话，之后可以用备份登录。';

  @override
  String get keysUnreadableDropText => '读不出来的密钥留着也没有用。没有备份的话，那个账号就找不回来了。';

  @override
  String get keysNewer => '更新版本的 App 在这台手机上留下了一把密钥，这个版本用不了它。要用密钥身份，请先更新 App。';

  @override
  String get keysLogInHeading => '输入你的 12 个助记词';

  @override
  String get keysLogInIntro => '照抄下的顺序输入。中文词之间可以不加空格。';

  @override
  String get keysWallet =>
      '只输入这个 App 给你的词，不要输入加密货币钱包的助记词。它们看起来一样，但是输进来以后，会留在这台手机和它的备份里。';

  @override
  String get keysWordsLabel => '12 个词';

  @override
  String keysWordsCount(int count) {
    return '已输入 $count 个，共 12 个';
  }

  @override
  String keysWordUnknown(String word) {
    return '词表里没有“$word”，请检查';
  }

  @override
  String keysWordsTooMany(int count) {
    return '一共只有 12 个词，现在有 $count 个';
  }

  @override
  String get keysWordsChecksum => '这 12 个词对不上：有一个抄错了，或者顺序不对';

  @override
  String keysErrorNotRegistered(String server) {
    return '$server 上没有这些词的账号。请核对每个词和它们的顺序，再想一想是不是在别的服务器上注册的。';
  }

  @override
  String get keysErrorSuperseded =>
      '这个账号换过密钥，这份备份已经作废，要用换密钥时做的新备份。要是你没有换过，那就是别人换的：账号已经被人接管，谁也收不回来。';

  @override
  String keysErrorHistoryMissing(String server) {
    return '这 12 个词没有错。它们的账号换过密钥，$server 上却没有更换的记录，这台手机核对不了是哪个账号，所以没有登录。请用换密钥以后存的密钥文件或者备份文件登录。';
  }

  @override
  String get keysErrorClock => '手机的时间差得太多，服务器不接受。请在系统设置里打开自动设置时间，然后再试一次。';

  @override
  String get keysErrorDeleted => '这个账号已经注销，或者被服务器的运营者停用了。它的密钥以后也不能再注册。';

  @override
  String get keysErrorNoNew => '这台服务器现在不接受新的密钥身份。密钥还在这台手机里，可以以后再来注册。';

  @override
  String get keysErrorDisabled => '这台服务器不再接受用密钥身份登录。';

  @override
  String get keysErrorInviteRequired => '在这台服务器上注册新账号要邀请码，请填上。';

  @override
  String get keysErrorInviteInvalid => '这个邀请码用不了：写错了，过期了，或者已经用完。请向运营者再要一个。';

  @override
  String get keysErrorWaiting => '手机上还有一把密钥等着处理。请先回到第一页，接着用它，或者丢掉它，然后再试一次。';

  @override
  String get keysHereTitle => '账号的密钥还在这台手机上';

  @override
  String get keysArchiveText =>
      '直接用它登录，账号还是原来的。登录以后，手机上这份打不开的记录会删掉，再从备份文件或者服务器找回能找回的。';

  @override
  String get keysHereLogIn => '用手机上的密钥登录';

  @override
  String get keysArchiveStartOver =>
      '手机上的密钥也会一起删掉。没有 12 个词，也没有密钥文件或者备份文件的话，这个账号就找不回来了。';

  @override
  String get keysErrorStoredSuperseded =>
      '这个账号换过密钥，手机上的这一把已经作废，要用换密钥时做的新备份登录。要是你没有换过，那就是别人换的：账号已经被人接管，谁也收不回来。';

  @override
  String get keysErrorStoredUnreadable => '手机上的密钥坏了，用不了。请用 12 个词、密钥文件或者备份文件登录。';

  @override
  String get keysBackupFile => '存成密钥文件';

  @override
  String get keysFileHeading => '存一份密钥文件';

  @override
  String get keysFileIntro => '文件里是这个账号的密钥，用你设的密码锁着。以后有文件和密码，就能登录。';

  @override
  String get keysFileApartTitle => '文件和密码分开放';

  @override
  String get keysFileApart =>
      '文件存到没有这台手机也拿得到的地方，例如电脑或者网盘，密码记在别处。两样都拿到的人能登录你的账号，所以都不要给别人。忘了密码，文件就打不开了，谁也没有办法。';

  @override
  String get keysFileSave => '存文件';

  @override
  String get keysFileSaved => '已经存过了，去核对';

  @override
  String get keysFileNotKept => '文件还没有存下来。';

  @override
  String keysFileName(String date) {
    return 'U社密钥文件 $date.usir';
  }

  @override
  String get keysFileCheckHeading => '核对密钥文件';

  @override
  String get keysFileCheckIntro =>
      '从你存的地方选出那个文件，再输一遍密码。打得开，才算备份好了；打不开，就回上一页重新存一份。';

  @override
  String get keysFileOther => '这个文件打得开，但是里面是另一把密钥。请选刚才存的那个。';

  @override
  String get keysFileInstead => '用密钥文件登录';

  @override
  String get keysFileLogInHeading => '用密钥文件登录';

  @override
  String get keysFileLogInIntro => '选出你存的密钥文件，再输入它的密码。密钥身份的备份文件也可以。';

  @override
  String get keysFileAccountHeading => '登录这个账号？';

  @override
  String get keysFileAccount => '账号';

  @override
  String get keysFileTime => '存文件的时间';

  @override
  String get keysFileForeignTitle => '只用自己存的文件登录';

  @override
  String get keysFileForeign => '文件要是别人给你的，登进去就是他的账号，你在里面写的话他都看得到。';

  @override
  String get keysFileNoKeyHeading => '这个文件不能用来登录';

  @override
  String get keysFileNoKey => '它是一份聊天记录的备份，里面没有密钥身份的密钥。请先用原来的方式登录，再导入它。';

  @override
  String get keysFileServer => '服务器';

  @override
  String get keysCheckWordsHeading => '核对 12 个词';

  @override
  String get keysCheckWordsIntro => '看着抄下的词，按顺序输入。';

  @override
  String get keysCheckFileIntro => '从你存的地方选出密钥文件，输入它的密码。';

  @override
  String get keysFileAnother => '再存一份密钥文件';

  @override
  String get keysBackupGood => '它打得开这个账号。继续收在别人看不到的地方。';

  @override
  String get keysBackupNext => '这是新密钥的备份。更换密钥还没有做完，原来的备份也先留着。';

  @override
  String get keysBackupEarlier =>
      '这份备份已经作废：它是更换密钥以前做的，什么也打不开了，请把它销毁。用更换密钥时做的那一份。';

  @override
  String get keysBackupOtherWords => '这 12 个词是另一个密钥身份的，打不开这个账号。请再核对一遍。';

  @override
  String get keysBackupOtherFile => '这个文件里是另一个密钥身份的密钥，打不开这个账号。请换一个文件。';

  @override
  String get keysCheckWallet => '只输入这个 App 给你的词。加密货币钱包的助记词看起来一样，别输到这里来。';

  @override
  String get keysErrorOtherAccount =>
      '这份备份是另一个账号的。手机上还有原来账号的聊天记录，要用原来那个账号的备份登录。';

  @override
  String get keysReplace => '更换密钥';

  @override
  String get keysReplaceIntro =>
      '12 个词或者密钥文件可能被别人看到过，就换一把新的密钥。账号还是原来的，这台手机上的聊天记录也都在。';

  @override
  String get keysReplaceAfter => '换好以后';

  @override
  String get keysReplaceOld => '以前的备份作废';

  @override
  String get keysReplaceOldText =>
      '原来的 12 个词和密钥文件都不能再登录。以前的备份文件只剩里面的聊天记录能用，要重新做一份。';

  @override
  String get keysReplacePhones => '其他手机退出登录';

  @override
  String get keysReplacePhonesText => '要在那里接着用，得拿新的备份登录。';

  @override
  String get keysReplaceContacts => '联系人要重新确认是你';

  @override
  String get keysReplaceContactsText => 'App 会提醒他们。当面核对过的，要再见面核对一次。';

  @override
  String get keysReplaceLimits => '换密钥也做不到的事';

  @override
  String get keysReplaceTaken => '收回已经被接管的账号';

  @override
  String get keysReplaceTakenText => '拿到旧密钥的人要是抢先换了一把，账号就归他了。';

  @override
  String get keysReplaceElsewhere => '让旧密钥在别的服务器上失效';

  @override
  String get keysReplaceElsewhereText =>
      '他还能到那里注册出同样的身份。见过你新密钥的联系人会看到警告，没见过的分辨不出来。';

  @override
  String get keysReplaceAltered => '看出联系人有没有被换过';

  @override
  String get keysReplaceAlteredText => '他可能改过账号里记着的联系人身份。换好以后，重要的联系人请当面核对一次。';

  @override
  String get keysReplaceUpdate => '先更新 App';

  @override
  String get keysReplaceUpdateText =>
      '这个账号用过更新版本的 App。不更新就换密钥，有些以前的消息以后在新手机上找不回来。';

  @override
  String get keysReplaceMake => '生成新的密钥';

  @override
  String get keysReplaceBackupHeading => '备份新的密钥';

  @override
  String get keysReplaceBackupIntro =>
      '备份好并且核对过，才能换上。两种办法选一种。原来的备份先别扔，两份都写上日期，免得弄混。';

  @override
  String get keysReplaceWaiting => '新的密钥还没有换上';

  @override
  String get keysReplaceWaitingText => '它只在这台手机里，账号用的还是原来那一把。给新的做好备份，核对过，就能换上。';

  @override
  String get keysReplaceDrop => '不换了';

  @override
  String get keysReplaceDropTitle => '丢掉新的密钥？';

  @override
  String get keysReplaceDropText =>
      '账号接着用原来的密钥。新的已经做过备份的话，请把那份备份销毁：它什么也打不开，还容易和原来的弄混。';

  @override
  String get keysReplaceDropped => '没有换，还是原来的密钥';

  @override
  String keysReplaceLost(String drop) {
    return '这台手机上，新的那把密钥坏了，用不了。点“$drop”，再重新生成一把。';
  }

  @override
  String get keysReplaceReady => '换上新的密钥';

  @override
  String get keysReplaceReadyText => '备份没有问题。从这一步起不能撤回。';

  @override
  String get keysReplaceKeepOld => '原来的备份再留一会儿';

  @override
  String get keysReplaceKeepOldText => '换完以前，说不准哪一份能登录。等手机说换好了，再把原来的销毁。';

  @override
  String get keysReplaceGo => '现在换上';

  @override
  String get keysReplacing => '正在换密钥';

  @override
  String get keysReplacingText =>
      '可能要几分钟，请连着网。可以离开这一页，手机会自己接着换，换好了告诉你。换完以前，加密的消息先等着，新的和原来的备份都要留着。';

  @override
  String get keysReplacingSubmit => '正在告诉服务器';

  @override
  String get keysReplacingIdentity => '正在重新设置加密';

  @override
  String get keysReplacingMessages => '正在把以前的消息转到新的密钥下';

  @override
  String get keysReplacingLost =>
      '这台手机上，新的那把密钥坏了，没法接着换。请退出登录，再用新的备份登录。登录不了的话，用原来的那一份。';

  @override
  String get keysReplaceGoOn => '看看换到哪里了';

  @override
  String get keysReplaced => '新的密钥换好了';

  @override
  String get keysReplacedText => '现在只有新的备份能登录这个账号。';

  @override
  String get keysReplacedNext => '接下来';

  @override
  String get keysReplacedOld => '销毁原来的备份';

  @override
  String get keysReplacedOldText => '原来的 12 个词和密钥文件什么也打不开了。';

  @override
  String get keysReplacedFile => '重新做一份备份文件';

  @override
  String get keysReplacedFileText => '以前做过备份文件的话，等新的做好，再把旧的删掉。';

  @override
  String get keysReplacedContacts => '当面核对重要的联系人';

  @override
  String get keysReplacedContactsText => '见面时互相扫一扫对方的二维码，就知道中间没有人冒充。';

  @override
  String get keysReplaceConflict => '有人抢先换了密钥';

  @override
  String get keysReplaceConflictText =>
      '这个账号归他了，谁也收不回来。这台手机上的聊天记录还能看，要紧的先留下来。再用别的办法告诉联系人，这个账号已经不是你了。';

  @override
  String get keysReplaceConflictYou => '是你自己换的？';

  @override
  String get keysReplaceConflictYouText => '那就在这台手机上退出登录，再用那一次做的备份登录。';

  @override
  String get keysErrorChainFull => '这个账号已经换过 64 次密钥，不能再换了。还是不放心，就只能新建一个账号。';

  @override
  String get keysReplaceRowText => '备份可能被别人看到过，就换一把';

  @override
  String get keysReplaceRowWaiting => '还没换上';

  @override
  String get keysReplaceRowHalf => '正在换';

  @override
  String get keysBackupSaveAnother => '对的那一份找不到了，就在这台手机上再存一份密钥文件。';
}
