# 两个商店的材料

把 App 提交给 App Store 和 Google Play 时要填的都在这里，照着抄进两个后台。两个商店的规定、最可能被退回的几处，在[报告 15](../verification/15-app-store-review.md)；开发者账号怎样开、什么时候提交，在[上线的步骤](../launch.md)。

| 材料 | 在哪里 | 现在 |
| --- | --- | --- |
| 商店页面上的文字，中英文 | [listing.md](listing.md) | 写好了，等项目方看 |
| 年龄分级、出口合规、前台服务等其余的问题 | [forms.md](forms.md) | 写好了，标着“项目方定”的先照建议写 |
| 隐私的问卷 | [privacy.md](privacy.md) | 写好了，有三点要项目方确认 |
| 给审核的人的说明，审核用的账号 | [review-notes.md](review-notes.md) | 说明写好了；账号等有了官方服务器再做 |
| 截图、图标和谷歌的宣传图 | [怎样截](#截图图标和宣传图) | 截图提交前由流水线截；图标和宣传图在 [google/](google/) |
| 前台服务的视频 | [forms.md](forms.md#前台服务) 写着怎样录 | 等有了测试服务器 |

## 截图、图标和宣传图

- **截图**六张，中英文各一套，顺序是：社群里的频道、私聊、建社群时选谁能加入、公开的社群、私聊和隐私的设置、登录。截的是 App 自己的页面，人物、社群和消息都是编的（苹果的[指南](https://developer.apple.com/app-store/review/guidelines/) 2.3.9 不许用真人的资料），写在 `app/integration_test/stores/content.dart`。
- 提交之前手动触发流水线 [store-pictures](https://github.com/wmqfl861/usir/actions/workflows/store-pictures.yml)：它在安卓模拟器和屏幕最大的 iPhone 的模拟器上，一页一页截整个屏幕（`tests/e2e/wp9/store_pictures.sh`），顶上的时间固定是 9:41，没有别的 App 的图标。截图在那次运行的附件里，`app-store` 和 `google-play` 各一份，里面分 `zh` 和 `en`，文件名开头的数字是在商店里的顺序。截图不放进仓库：界面改了，重新截一遍就是。
- 平时由 `app/test/stores/pictures_test.dart` 看着，这些页面都还打得开。官网的首页也用其中的四页，另外画一套小的（`web/site/tools/pictures.sh`）。
- 苹果只要 6.9 英寸的一套，小的由它自己缩；谷歌要手机的 2 到 8 张。
- **图标**苹果从安装包里取，谷歌另外要一份：[google/icon.png](google/icon.png)，512×512。
- **宣传图**只有谷歌要：[google/banner.png](google/banner.png)，1024×500，上面没有字，各种语言共用一张。它和图标都是画出来的，改了以后跑一遍 `flutter test --update-goldens`，见 `app/test/stores/banner_test.dart` 和 `app/test/design/app_icon_test.dart`。官网的链接发到聊天里时，预览图用的也是这张宣传图：重画以后把它拷到 `web/site/src/preview.png`，忘了拷，官网的测试会失败。

## 要项目方定的

和[上线的步骤](../launch.md#要早点开始的准备)里的几件是同一批，这里只列填表要用的：

1. 官网上的运营者和收信的邮箱（第 8 条）。填上以前，官网的隐私说明、使用规则、儿童安全标准和帮助都注明是草稿，两个商店都不能提交。
2. 在哪些国家和地区上架，第一批先不选哪些（第 11 条）。
3. 审核期间的联系人：姓名、邮箱、电话。儿童安全的联系人（第 9 条）。
4. 商店页面上的文字，尤其是副标题和简短说明。
5. App 的版权写谁：App Store 的“版权”一栏，写年份和运营主体的全名，和官网上写的一样。
