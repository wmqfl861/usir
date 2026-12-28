// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'backup_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class BackupLocalizationsZh extends BackupLocalizations {
  BackupLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get backupPickFile => '选文件';

  @override
  String get backupPickAnother => '点一下，换别的文件';

  @override
  String get backupPassword => '文件的密码';

  @override
  String get backupNewPassword => '密码';

  @override
  String get backupNewPasswordHint => '至少 12 个字符';

  @override
  String get backupNewPasswordFine => '这个密码可以用';

  @override
  String get backupNewPasswordSimple => '太好猜了：不要只用数字，也不要只用一两个字符';

  @override
  String get backupNewPasswordAgain => '再输一遍';

  @override
  String get backupNewPasswordDiffers => '和上面的不一样';

  @override
  String get backupGenerate => '替我生成一个';

  @override
  String get backupGeneratedTitle => '你的密码';

  @override
  String get backupGeneratedHint => '抄下来，或者存进密码管理器。离开这一页就看不到了。';

  @override
  String get backupGenerateAnother => '换一个';

  @override
  String get backupOwnPassword => '自己想一个';

  @override
  String backupTypeBack(int count) {
    return '输入最后 $count 个字符，确认已经记下';
  }

  @override
  String get backupErrorNotABackup => '这不是这个 App 存的文件。请重新选一个。';

  @override
  String get backupErrorWrongPassword => '密码不对。确定没有输错的话，就是文件坏了。';

  @override
  String get backupErrorDamaged => '文件坏了或者不完整，读不出来。';

  @override
  String get backupErrorNewer => '这个文件是更新版本的 App 存的。请更新 App 再打开。';

  @override
  String get backupErrorNoKey => '这个文件里没有密钥身份的密钥。';

  @override
  String get backupErrorWeak => '这个密码太好猜了，请换一个。';

  @override
  String get backupErrorUnreadable => '这个文件读不出来。它要是在网盘里，先下载到手机上再选。';

  @override
  String get backupErrorSecretReused => '这个密码以前用过，或者恢复时试过，不能再用。换一个新的。';

  @override
  String get backupTitle => '聊天记录和换手机';

  @override
  String get backupFiles => '备份文件';

  @override
  String get backupFilesText =>
      '备份文件里是这台手机上的全部聊天记录，用密码锁着。换手机时可以导入到新手机上；账号以后不在了，也能打开来看。';

  @override
  String get backupExport => '导出备份文件';

  @override
  String get backupOpen => '打开备份文件';

  @override
  String get backupOpenRowText => '导入到这个账号，或者只打开来看';

  @override
  String get backupOpenReadText => '不用登录也能看';

  @override
  String get backupLists => '名单';

  @override
  String get backupContacts => '导出联系人和社群';

  @override
  String get backupContactsRowText => '一份谁都打得开的文本，不加密';

  @override
  String get backupExportIntro => '把这台手机上的聊天记录、设置和密钥都写进一个文件，用你设的密码锁着。';

  @override
  String get backupExportReadOnlyIntro => '把这台手机上的聊天记录都写进一个文件，用你设的密码锁着。';

  @override
  String get backupOnlyRead => '这份文件以后只能看，不能导入';

  @override
  String get backupOnlyReadNotHeld =>
      '这台手机上还没有账号的加密密钥。最好先从旧手机、别的备份文件或者服务器把它带过来，再导出。';

  @override
  String get backupOnlyReadNotReady => '还在为这个账号准备加密，连上服务器就好。最好等好了再导出。';

  @override
  String get backupOnlyReadLoggedOut =>
      '账号在这台手机上已经没有登录，它的加密密钥跟着登录一起没有了。能重新登录的话，最好先登录再导出。';

  @override
  String get backupOnlyReadNoKey => '这台手机上没有账号的密钥，或者读不出来，写不进文件里。';

  @override
  String get backupSecret => '文件和密码都不要给别人';

  @override
  String backupSecretText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '两样都拿到的人什么都看得到，还能登录你的账号。',
      'read': '两样都拿到的人什么都看得到。',
      'other': '两样都拿到的人什么都看得到，还有办法冒充你。',
    });
    return '$_temp0忘了密码，文件就打不开了，谁也没有办法。';
  }

  @override
  String backupLeakedText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '要更换密钥',
      'other': '要重新设置加密',
    });
    return '以后要是密码被人知道了，换个密码重新导出没有用，原来的文件照样打得开：$_temp0，再把原来的文件删掉。';
  }

  @override
  String get backupExportGo => '导出';

  @override
  String get backupExporting => '正在导出';

  @override
  String get backupStay => '做完以前，不要离开这一页，也不要锁屏。';

  @override
  String get backupStageCheck => '正在检查文件';

  @override
  String get backupStageKeys => '正在处理密钥';

  @override
  String get backupStageMessages => '正在处理聊天记录';

  @override
  String get backupStageFiles => '正在处理图片和文件';

  @override
  String backupProgress(String done, String total) {
    return '$done，共 $total';
  }

  @override
  String get backupStop => '停下';

  @override
  String get backupKeepHeading => '还差一步：把文件存下来';

  @override
  String get backupKeepText =>
      '文件写好了，但是还在 App 里，离开这一页就没有了。存到没有这台手机也拿得到的地方，例如电脑或者网盘。';

  @override
  String get backupKeep => '选地方存';

  @override
  String backupFileName(String date) {
    return 'U社备份 $date.usir';
  }

  @override
  String get backupNotKept => '文件还没有存下来。';

  @override
  String get backupDropTitle => '不存了？';

  @override
  String get backupDropText => '文件还没有存下来，离开就没有了。';

  @override
  String get backupDrop => '离开';

  @override
  String get backupSaved => '备份文件存好了';

  @override
  String backupSavedCount(int messages, int conversations, int files) {
    String _temp0 = intl.Intl.pluralLogic(
      files,
      locale: localeName,
      other: '，还有 $files 个图片、语音和文件',
      zero: '',
    );
    return '里面有 $messages 条消息，来自 $conversations 个聊天和频道$_temp0。';
  }

  @override
  String get backupNoSpace => '这台手机放不下这份备份文件';

  @override
  String get backupNoSpaceText => '图片、语音和文件也要写进去，很占地方。腾出一些地方再导出，或者这一次不带它们。';

  @override
  String get backupNoSpaceMove => '要换手机的话，把两台手机放在一起直接传，不占这台手机的地方。';

  @override
  String get backupWithoutFiles => '不带图片和文件导出';

  @override
  String get backupSavedWithoutFiles => '图片、语音和文件这次没有写进去。腾出地方以后，再导出一份带上它们的。';

  @override
  String backupSavedLeftOut(int count) {
    return '有 $count 处读不出来，没有写进去。别的都在。';
  }

  @override
  String get backupSavedElsewhere => '别只存在这台手机里';

  @override
  String get backupSavedElsewhereText => '手机丢了，它也就没了。再复制一份到电脑或者网盘。';

  @override
  String get backupSavedAgain => '隔一段时间再导出一份';

  @override
  String get backupSavedAgainText => '以后的消息不会自己加进去。';

  @override
  String get backupOpenIntro => '选出文件，输入它的密码。先看看是谁的，再决定怎么用。';

  @override
  String get backupOpenGo => '打开';

  @override
  String get backupOf => '备份文件打开了';

  @override
  String get backupOfKey => '这是一个密钥文件';

  @override
  String get backupOfKeyText => '里面只有身份，没有聊天记录。';

  @override
  String get backupAccount => '账号';

  @override
  String get backupTime => '导出的时间';

  @override
  String get backupImport => '导入到这个账号';

  @override
  String get backupImportText => '导入时，这台手机上已有的都不变，只补上缺的。';

  @override
  String get backupImportOwn => '只导入自己导出的文件';

  @override
  String get backupImportOwnText => '密码是别人告诉你的，就不要导入，只打开来看：里面写的可能都是假的。';

  @override
  String get backupBefore => '这是更换密钥以前导出的';

  @override
  String get backupBeforeText =>
      '只能导入里面的聊天记录。拿到旧密钥的人也写得出这样的文件，所以导入的消息都会标明：不能证明是谁发的。';

  @override
  String get backupRead => '只打开来看';

  @override
  String get backupUnknown => '这份文件只能打开来看';

  @override
  String get backupUnknownSignedOut => '想导入聊天记录，先登录这个账号。';

  @override
  String get backupUnknownOther => '这台手机上是另一个账号。';

  @override
  String get backupUnknownLoggedOut => '想导入聊天记录，先重新登录。';

  @override
  String get backupUnknownKeys => '里面的密钥不是这个账号现在用的，例如后来重新设置过加密。';

  @override
  String get backupImporting => '正在导入';

  @override
  String get backupDamagedTitle => '文件坏了，或者不完整';

  @override
  String get backupDamagedText => '坏掉的地方往后都读不出来，前面好的部分还能导入。';

  @override
  String get backupDamagedGo => '导入好的部分';

  @override
  String get backupImported => '导入好了';

  @override
  String backupImportedCount(int messages, int conversations, int files) {
    String _temp0 = intl.Intl.pluralLogic(
      files,
      locale: localeName,
      other: '，还有 $files 个图片、语音和文件',
      zero: '',
    );
    return '文件里的 $messages 条消息都在这台手机上了，来自 $conversations 个聊天和频道$_temp0。';
  }

  @override
  String backupImportedLeftOut(int count) {
    return '有 $count 处读不出来，没有导入。别的都在。';
  }

  @override
  String get backupImportedUpdate => '还有这一版 App 读不了的内容';

  @override
  String get backupImportedUpdateText => '更新 App 以后，把这个文件再导入一次。';

  @override
  String backupImportedUnsent(int count) {
    return '有 $count 条消息还没发出去';
  }

  @override
  String get backupImportedUnsentText =>
      '它们在各自的聊天和频道里等着。看一眼再发：可能已经过时，也可能旧手机后来已经发出去了。';

  @override
  String get backupReading => '正在打开';

  @override
  String get backupArchive => '存档';

  @override
  String backupArchiveOf(String date, String account) {
    return '存档：$date 导出，账号 $account';
  }

  @override
  String get backupArchiveText =>
      '这里的内容是从备份文件里读出来的，和你的账号分开，也不联网，只能看。\n\n写文件的人可以随便写，所以它证明不了消息真的是谁发的。';

  @override
  String get backupArchiveEmpty => '里面没有聊天记录';

  @override
  String get backupArchivePart => '文件坏了：坏掉的地方往后的都看不到。';

  @override
  String get backupArchiveFileDamaged => '备份文件在这一处坏了，读不出来。';

  @override
  String backupArchiveLeftOut(int count) {
    return '有 $count 处读不出来，这里没有。';
  }

  @override
  String get backupArchiveUpdate => '更新 App 以后，把这个文件再打开一次。';

  @override
  String get backupAgain => '再导出一份';

  @override
  String get backupAgainIntro => '把这份存档里的聊天记录另写一份，用新的密码锁着。';

  @override
  String get backupAgainKeep => '原来的文件不要删';

  @override
  String get backupAgainKeepText => '新的这一份也只能打开来看。想把聊天记录导入到账号里，只能用原来的。';

  @override
  String get backupContactsIntro =>
      '把联系人和加入的社群写成一份文本，每个都带链接。以后账号或者服务器不在了，还能凭它找回来。';

  @override
  String get backupContactsOpen => '这份文本不加密';

  @override
  String get backupContactsOpenText => '谁打开都看得到你和谁联系、在哪些社群里。存到只有你打得开的地方。';

  @override
  String backupContactsName(String date) {
    return 'U社联系人和社群 $date.txt';
  }

  @override
  String backupContactsSaved(int contacts, int communities) {
    return '存好了：$contacts 个联系人，$communities 个社群';
  }

  @override
  String get backupErrorNoMemory => '手机的内存不够用。关掉别的 App，再试一次。';

  @override
  String get backupErrorNotOwn => '这个文件不能导入，只能打开来看。';

  @override
  String get backupErrorHalfReplaced => '正在更换密钥，换完才能导出。';

  @override
  String get backupLogIn => '用它登录';

  @override
  String get backupKeyFileGood => '它是这个账号的密钥文件，打得开，也是对的。以后换手机或者重新登录时用它。';

  @override
  String get backupStopped => '停下了。已经导入的会留着，再导入一次就接着补上缺的。';

  @override
  String get backupErrorImportFull =>
      '这台手机的存储空间不够了。已经导入的会留着：腾出一些地方，再导入一次，就接着补上缺的。';

  @override
  String get backupFilesLeft => '消息都在这台手机上了';

  @override
  String backupFilesLeftIntro(String why) {
    String _temp0 = intl.Intl.selectLogic(why, {
      'noSpace': '：这台手机放不下',
      'interrupted': '：连接断了',
      'other': '',
    });
    return '图片、语音和文件还缺一些$_temp0。';
  }

  @override
  String get backupFilesLeftMissing => '还缺';

  @override
  String backupFilesLeftSize(String size) {
    return '大约 $size';
  }

  @override
  String backupFilesLeftText(String why, String from) {
    String _temp0 = intl.Intl.selectLogic(why, {
      'noSpace': '腾出一些地方再试一次',
      'other': '再试一次',
    });
    String _temp1 = intl.Intl.selectLogic(from, {
      'file': '这个文件里，先不要删掉它',
      'other': '旧手机上，先不要清空它',
    });
    return '$_temp0，只补还缺的。也可以就这样继续：缺的都还在$_temp1。';
  }

  @override
  String get backupFilesLeftAgain => '再试一次';

  @override
  String get backupFilesLeftGo => '就这样继续';

  @override
  String backupArchiveFileName(String date) {
    return 'U社存档 $date.usir';
  }

  @override
  String get backupArchiveChat => '私聊';

  @override
  String get backupArchiveNameless => '没有名字';

  @override
  String get backupFirst => '先导出一份备份文件';

  @override
  String get backupFirstLogOut => '有些聊天记录只在这台手机上。有了文件，以后换手机也找得回来。';

  @override
  String get backupFirstLogOutKey => '有些聊天记录只在这台手机上。退出以后再导出的文件只能看，不能导入。';

  @override
  String get backupFirstDelete => '账号没有了，这个文件也打得开，聊天记录还能看。';

  @override
  String get backupReadOnly => '导出聊天记录和联系人';

  @override
  String get backupOpenWelcome => '打开备份文件（不用登录）';

  @override
  String get backupImportedPart => '文件坏了：坏掉的地方往后的都没有导入。';

  @override
  String get backupUnknownDeleted => '服务器上没有这个账号了，聊天记录没有地方可以导入。';

  @override
  String get backupBringOver => '用备份文件，或者从服务器恢复';

  @override
  String get backupNotChecked => '还不知道能不能导入';

  @override
  String get backupNotCheckedText => '文件里的密钥是不是这个账号现在用的，要问过服务器才知道。';

  @override
  String backupContactsTitle(String time) {
    return '$time 从 U社 导出的联系人和社群。\n在装了 U社 的手机上点开链接，就能重新找到他们。';
  }

  @override
  String get backupContactsPeople => '联系人';

  @override
  String get backupContactsCommunities => '社群';

  @override
  String get backupContactsNobody => '你还没有联系人，也没有加入社群，没有可以写下来的。';
}
