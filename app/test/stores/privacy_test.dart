// SPDX-License-Identifier: AGPL-3.0-only

/// What the app says to Apple in its package (PrivacyInfo.xcprivacy) is what
/// docs/stores/privacy.md has for the form of the App Store: the same kinds of
/// data, each linked to the account, none for tracking, and only for what the
/// app does.
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// What the document calls the kinds of data, and what the package does.
const _kinds = {
  '联系信息：电子邮件地址': 'EmailAddress',
  '联系信息：电话号码': 'PhoneNumber',
  '标识符：用户 ID': 'UserID',
  '标识符：设备 ID': 'DeviceID',
  '通讯录': 'Contacts',
  '用户内容：电子邮件或短信': 'EmailsOrTextMessages',
  '用户内容：照片或视频': 'PhotosorVideos',
  '用户内容：音频数据': 'AudioData',
  '用户内容：其他用户内容': 'OtherUserContent',
  '使用数据：其他使用数据': 'OtherUsageData',
};

void main() {
  final manifest = File('ios/Runner/PrivacyInfo.xcprivacy').readAsStringSync();
  final collected = RegExp(
    '<key>NSPrivacyCollectedDataTypes</key>\\s*<array>(.*?)\n\t</array>',
    dotAll: true,
  ).firstMatch(manifest)![1]!;
  final entries = [
    for (final match in RegExp(
      '<dict>(.*?)</dict>',
      dotAll: true,
    ).allMatches(collected))
      match[1]!.replaceAll(RegExp(r'\s+'), ''),
  ];

  test('the package names the kinds of data that the form has', () {
    final document = File('../docs/stores/privacy.md').readAsStringSync();
    final rows = document
        .split('## 收集的\n')[1]
        .split('\n## ')[0]
        .split('\n')
        .where((line) => line.startsWith('| '))
        .map((line) => line.split(' | '))
        .toList();
    expect(rows.first[2], '苹果的类型');
    final form = <String>{};
    for (final row in rows.skip(2)) {
      final kinds = _kinds.keys.where(row[2].startsWith);
      expect(kinds, hasLength(1), reason: row[2]);
      form.add(_kinds[kinds.single]!);
    }

    const kind =
        '<key>NSPrivacyCollectedDataType</key>'
        '<string>NSPrivacyCollectedDataType';
    final package = [
      for (final entry in entries) entry.split(kind)[1].split('</string>')[0],
    ];
    expect(package.toSet(), form);
    expect(
      package,
      hasLength(form.length),
      reason: 'a kind stands there twice',
    );
  });

  test('each is linked to the account, and for nothing but the app itself', () {
    for (final entry in entries) {
      expect(entry, contains('Linked</key><true/>'));
      expect(entry, contains('Tracking</key><false/>'));
      expect(
        entry,
        endsWith(
          'Purposes</key><array>'
          '<string>NSPrivacyCollectedDataTypePurposeAppFunctionality</string>'
          '</array>',
        ),
      );
    }
    expect(manifest, contains('<key>NSPrivacyTracking</key>\n\t<false/>'));
  });
}
