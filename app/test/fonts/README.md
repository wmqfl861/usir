# 截图测试用的字体

`UsirTestSans-Regular.otf` 是 Noto Sans CJK SC 2.004 的子集。Noto Sans CJK 是思源黑体的 Google 发行版，字形相同。它只给截图测试用，不进安装包：Flutter 自带的测试字体把每个字都画成方块，用机器上的字体又会让截图随机器变化，所以测试自带这一份。

| 项目 | 内容 |
| --- | --- |
| 来源 | Ubuntu 24.04 的软件包 `fonts-noto-cjk` 1:20230817+repack1-3（打包的是 [notofonts/noto-cjk](https://github.com/notofonts/noto-cjk) 的 Sans 2.004）里 `NotoSansCJK-Regular.ttc` 的 SC 字体。下载地址和校验值写在 `tools/fonts/golden_font.py`，校验值与 Ubuntu 签名过的软件包索引一致 |
| 许可证 | SIL Open Font License 1.1。[OFL.txt](OFL.txt) 是字体自带的版权声明（name 表第 0 条）加上许可证全文，全文取自同一个软件包的 copyright 文件。这两个文件不适用本仓库的 AGPL-3.0-only |
| 子集 | ASCII、Latin-1、常用标点、全角字符，GB 2312 的符号和 3755 个一级汉字，以及 [extra-characters.txt](extra-characters.txt) 列出的字，共 4270 个字符 |
| 改名 | 字族名改为 Usir Test Sans。子集算修改过的字体，按许可证不能沿用保留的字体名，改名也免得它被当成完整的字体 |

## 怎样更新

文案里出现子集之外的字时，app 流水线的 `the test font has every character` 一步失败，并列出缺的字：

1. 把这些字加进同一目录的 `extra-characters.txt`。这个文件和字体一样归 App，写文案的工作包自己加，不用改脚本。
2. 重新做字体（开发容器里也能下载这个软件包）：

   ```sh
   pip install -r tools/requirements.txt
   python3 tools/fonts/golden_font.py fetch /tmp/font-package
   python3 tools/fonts/golden_font.py build /tmp/font-package app/test/fonts
   ```

3. 在 Linux 上重新生成截图（`cd app && flutter test --update-goldens test/mock_core/goldens_test.dart`），逐张看过，和字体一起提交。

app 流水线的 `test font` 任务在字体或脚本改动时按同样的步骤再做一遍，和提交的文件不一致就失败；它做出的文件在名为 `test-font` 的产物里。
