# 报告安全漏洞

[English below](#reporting-a-vulnerability)

在 U社 里发现了安全漏洞，请先告诉我们，修好以前不要公开。**不要写进 issue 和 PR**：这两处谁都看得到。

## 怎样告诉我们

在这个仓库的“Security and quality”页点“Report a vulnerability”（[GitHub 的说明](https://docs.github.com/code-security/security-advisories/guidance-on-reporting-and-writing/privately-reporting-a-security-vulnerability)），只有项目的维护者看得到。没有 GitHub 账号，或者看不到这个按钮的，写信到官网“帮助和联系”页上的邮箱，标题写上“安全漏洞”。用中文或者英文都行。

两样都没有的时候，开一个 issue，只写有一个安全问题要私下说，别的都不写，我们来联系你。

写上这几样：

- 在哪个部分：App、服务器的模块、社群目录、网页后台、官网，还是安装脚本；哪一版；
- 怎样重现，一步一步写；
- 别人能用它做到什么。

## 我们怎样做

- 一般 7 天以内答复。
- 确认以后先修好、发出新版本，再写明修了什么、不升级会怎样。服务器的写在[版本记录](server/deploy/RELEASES.md)里，标着“安全更新”。
- 你愿意的话，公开的时候写上你的名字。没有奖金。

最新的 App 和最新的一版服务器会修，旧的版本请升级。

## 试的时候

- 只用你自己的账号、手机和服务器。照[部署说明](server/deploy/README.md)自己搭得起一台。
- 不要去碰别人的账号、消息和资料，不要让别人的服务器停下来。碰巧看到了别人的东西，就停下，告诉我们，不要留着。

## 不归我们的

- 某一台自建服务器设置错了，或者没有升级的，告诉它的运营者。那台服务器我们管不到。
- 漏洞在 Synapse、matrix-rust-sdk 这些别人写的软件里的，先告诉它们的作者。U社 也受影响的，请告诉我们一声。

# Reporting a vulnerability

If you find a security hole in U社, please tell us first, and keep it to yourself until it is fixed. **Do not write about it in an issue or a pull request**: everybody can read both.

## How to tell us

Open the “Security and quality” page of this repository and choose “Report a vulnerability” ([how that works](https://docs.github.com/code-security/security-advisories/guidance-on-reporting-and-writing/privately-reporting-a-security-vulnerability)). Only the maintainers can see it. If you have no GitHub account, or do not see that button, write to the address on the page “Help and contact” of our website, with “Security” in the subject. Chinese and English are both fine.

If you have neither, open an issue that says only that you want to report a security problem in private, and nothing about what it is. We will get in touch with you.

Please write:

- which part it is in: the app, the server modules, the community directory, the web console, the website or the installation script, and which version;
- how to make it happen, step by step;
- what somebody can do with it.

## What we do

- We usually answer within 7 days.
- Once we have confirmed it, we fix it and publish a new version first. Then we write down what was fixed and what happens to those who do not upgrade. For the server that is in the [release notes](server/deploy/RELEASES.md) (in Chinese), marked “安全更新”.
- We name you there if you like. We pay no bounties.

We fix the latest app and the latest version of the server. If you run an older one, please upgrade.

## While you test

- Use only accounts, phones and servers of your own. You can set up a server with the [installation guide](server/deploy/README.md) (in Chinese).
- Leave the accounts, messages and data of other people alone, and do not bring down servers of others. If you come across something that belongs to somebody else, stop, tell us, and do not keep it.

## What is not ours

- When a self-hosted server is set up wrongly or has not been upgraded, tell whoever runs it. We have no access to it.
- When the hole is in software that others write, such as Synapse or matrix-rust-sdk, tell its authors first. Please let us know as well if U社 is affected.
