<h1 align="center">
  <img src="docs/images/howling-abyss.svg" width="100%" alt="HKsLGT">
</h1>

<p align="center">
  <strong>英雄联盟 · 海克斯大乱斗工具箱</strong><br>
  小窗里选英雄，总览里查出装、看战绩。
</p>

<p align="center">
  <a href="https://github.com/INEEDBUG/HKsLGT/releases/latest"><img src="docs/images/download.svg" width="230" alt="下载 Windows x64 正式版"></a>
  <br>
  <a href="#安装与升级">安装与升级</a>　·　<a href="CHANGELOG.md">更新日志</a>　·　<a href="https://github.com/INEEDBUG/HKsLGT/issues">问题反馈</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.webp">
    <img src="docs/images/overview-light.webp" width="100%" alt="HKsLGT 总览，展示海克斯大乱斗的己方阵容、常用开关与最近四场战绩">
  </picture>
  <br>
  <sub>示例数据　·　<a href="docs/images/overview-light.webp">浅色 · 阿狸</a>　/　<a href="docs/images/overview-dark.webp">深色 · 千珏</a></sub>
</p>

## 在小窗里选英雄

<a href="docs/images/mini.webp"><img align="right" width="30%" src="docs/images/mini.webp" alt="选人小窗，五名队员的英雄和召唤师技能排在上方，备战席在下方"></a>

在 **总览 → 常用功能** 打开「小型辅助面板」，进房和选人时小窗就会自动弹出。也可以随时点「选人小窗」手动打开。

**看队友选了谁**<br>
「我方阵容」里，金框标出你的位置。看英雄头像下方的两个召唤师技能，就知道谁带了雪球。

**选英雄和换人**<br>
选人时点击可用的候选卡。选定后，想换英雄就点备战席上亮起的头像。能否选择或交换，以客户端当前允许的操作为准。

**优先拿常玩的英雄**<br>
在「自动选择 / 禁用」里开启自动选择，排好意向英雄的顺序。这局想自己选，就在小窗底部打开「临时取消自动选择/禁用」。

**查英雄资料**<br>
选人时点「英雄资料」，按英雄名、英文别名或角色筛选当前候选和备战席里的英雄。标记「本机常用」方便下次查找，不会改变自动选择的优先级。

<br clear="right">

## 从排队到下一局

- **进房前**　从总览启动检测到的 TCLS 客户端或 WeGame。登录后可用 Riot ID 搜索玩家，或从最近 20 场中筛选海克斯大乱斗和极地大乱斗战绩，每页显示四场。
- **匹配时**　打开「自动接受对局」，找到对局后工具箱会代你确认。只想看排队时间的话，单独开启小型辅助面板即可。
- **选人时**　在「辅助窗口」分别设置 OP.GG 和 RESG。海克斯大乱斗有可用数据时，从「出装推荐」查看当前英雄的强化符文和装备。
- **对局中**　从 1.0.1-beta.5 开始，打开「对局」查看双方英雄和六种职业的人数。点击职业即可高亮对应英雄，再点一次取消。多职业英雄分别计入各项。数据来自本机客户端，阵容不完整时只统计已识别的职业，无法确认本人所在队伍时显示「队伍 1 / 队伍 2」。
- **对局分析**　从 1.0.1-beta.6 开始，点击英雄头像或「加载本队战绩」，在每张卡片内滚动查看最多 50 场近期大乱斗。悬停标签查看评分、组队、胜率队与交手依据。历史中至少 5 场同队的组合可能标为「疑似」，并不代表已确认组队。
- **战绩加载失败**　从 1.0.1-beta.8 开始，可点「重试未读战绩」只重试该队未成功读取的玩家。遇到超时或服务繁忙时，工具箱会尝试缩小到最近 20 场，刷新失败会保留已有战绩。
- **玩家与单局详情**　点「分析」查看分项和有效场次，点常用英雄筛选战绩。点一场战绩可看出装、技能、强化和双方阵容。列表缺少队伍数据时，可按需深入分析最近 20 场，关闭面板即可停止。其他玩家只展示能唯一匹配的公开资料。客户端缺失的指标不补零，评分和标签仅供参考。
- **英雄熟练度和备注**　从 1.0.1-beta.7 开始，加载玩家卡片后，悬停熟练度可看当前英雄的等级和进度，点击可查看全部英雄点数。在对局卡片和「玩家查询」里可以给公开玩家添加备注，按 Shift+Enter 保存。备注只保存在本机，按登录账号和区服隔离。
- **结算后**　「自动点赞」和「返回房间」可以分别开启。从 1.0.1-beta.7 开始，在总览点击一场战绩即可展开双方完整详情，查看装备、强化、统计和时间线。点「查看全部」进入战绩页。

### 查看公告

从 1.0.1-beta.4 开始，右上角铃铛显示当前通道的公告。红点表示有未读消息，展开一条即可标为已读，也可以点「全部已读」。工具箱会在启动、回到前台和窗口可见期间定时检查，支持手动刷新。联网失败时仍可查看已验证的缓存。已读状态只保存在本机。

<details>
<summary><strong>更多设置</strong></summary>

- **界面**　在总览右上角切换深浅色。点背景上的皮肤名，可切换千珏、阿狸或阿萝拉，也可以开启「降低透明度」。
- **房间与匹配**　在「自动操作 → 自动游戏流程」设置匹配超时、重新连接、房主转交、房间邀请和阵营提示。
- **邀请与回复**　在「自动操作 → 其他」预约邀请好友或设置私聊回复。**升级会沿用原设置。满足条件时，工具箱会按设置发出邀请或回复。**

</details>

## 安装与升级

从 1.0.1-beta.5 开始，Beta 版的桌面快捷方式名为 **HKsLGT**。开始菜单仍可搜索「英雄联盟工具箱」。如果桌面上已有其他程序的同名入口，安装器会保留它。

1. 在 [最新正式版](https://github.com/INEEDBUG/HKsLGT/releases/latest) 的 **Assets** 中，下载唯一的 `.exe` 安装包。文件名沿用旧版，安装的是独立的 HKsLGT 工具箱。遇到 Windows 拦截请先看[智能应用控制](#智能应用控制)。
2. 退出旧工具箱，用原来的 Windows 账号双击安装包。**覆盖升级无需先卸载**，保留安装器识别出的程序目录和数据目录即可。首次安装请选空的程序目录，数据另放。
3. 打开工具箱并登录英雄联盟。总览显示「英雄联盟客户端已连接」后，就可以查战绩和玩家资料了。

<details>
<summary><strong>仅为我安装，还是为所有用户安装？</strong></summary>

「仅为我安装」可自选程序目录。「为所有用户安装」会请求管理员权限，将程序装入 Program Files。两种方式都可以单独选择数据目录。即使共用程序，各 Windows 账号的数据仍然分开。

从个人版改为全局版时，请正常双击安装包，等安装器提示再授权。若一开始就用「以管理员身份运行」，安装器会保留旧个人版和快捷方式，并跳过个人数据目录变更。此时请从 Program Files 打开新版，在「关于工具箱」核对版本。

</details>

### 选择更新通道

**正式版只接收正式更新，Beta 用户可以升级到正式版。** HKsLGT 独立更新，不需要安装 MaxGameStudio。

- **从 1.0.1-beta.3 开始**，在「总览 → 常用功能」打开「自动更新」，工具箱会立即检查，此后每次启动和持续运行期间每 4 小时检查一次。发现新版本后会下载并验证安装包，自动退出工具箱、安装并重启工具箱。游戏会继续运行，Windows 可能会要求确认。
- 需要自动清理时，先点「自动更新」旁的「选项」，勾选「更新成功后删除安装包」。自动更新和清理默认都关闭。
- 也可以在总览底部点「检查工具箱更新」，选择「一键更新」或「仅下载」。手动运行安装包时，完成页可以选择删除本次安装包。取消或安装失败时会保留文件。
- 从 1.0.1-beta.4 开始，排队、选人、对局和结算期间会暂缓自动更新。Beta3 升级到 Beta4 时仍由 Beta3 控制，建议在空闲时更新。
- 仍在使用 Beta2 或更早版本的用户，手动安装前请在系统托盘选择「退出工具箱」。

<details>
<summary><strong>从 Beta 或 MaxGameStudio League 迁移</strong></summary>

- **1.0.0-beta.33 及更早的独立版**可以直接下载正式版覆盖。使用应用内更新时，先装 beta.34，再检查一次更新即可升级到 1.0.0。
- **MaxGameStudio League** 用户请先从原工具箱点「检查工具箱更新」获取迁移版。
- 升级后建议先检查自动回复和邀请开关。

</details>

### 智能应用控制

工具箱会自动校验应用内下载的安装包和更新签名。当前安装包没有 Windows 可信发布者签名，Windows 仍可能拦截安装。

<details>
<summary><strong>安装时遇到 Windows 拦截怎么办？</strong></summary>

请先确认安装包来自[本仓库的 Releases](https://github.com/INEEDBUG/HKsLGT/releases)。如果来源不明，请勿运行。

按 <kbd>Win</kbd> + <kbd>R</kbd>，输入 `winver` 查看版本。[Windows 11 22H2 起提供智能应用控制](https://learn.microsoft.com/zh-cn/windows/security/application-security/application-control/app-control-for-business/appcontrol)，启用状态因设备而异。

- **「智能应用控制已阻止可能不安全的应用」**　打开「Windows 安全中心 → 应用和浏览器控制 → 智能应用控制设置」查看状态。关闭会降低整台电脑的防护，部分旧系统需要重置或重装才能重新开启。建议保留防护。若已了解风险并确认系统支持重新开启，可在该页选择「关闭」，测试结束后在同一页恢复。详见[微软常见问题](https://support.microsoft.com/zh-cn/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)。
- **「Windows 已保护你的电脑」**　这是 [Microsoft Defender SmartScreen](https://learn.microsoft.com/zh-cn/windows/apps/package-and-deploy/smartscreen-reputation) 的提示。它会独立检查从网络下载的文件。

</details>

## 反馈与开发

**当前限制**　战绩和玩家查询需要连接英雄联盟客户端。领取工具和好友工具尚未完成 Rust 迁移，部分功能暂不可用。

[提交问题](https://github.com/INEEDBUG/HKsLGT/issues/new) 时，请带上工具箱版本、Windows 版本和复现步骤。选人问题请注明发生在首局、下一局还是有人退出后的重新匹配。安装问题请注明安装范围和目录类型。截图前请遮住玩家账号和个人路径。

桌面端使用 Rust 和 WebView2，界面基于锁定版本的 [LeagueAkari](https://github.com/LeagueAkari/LeagueAkari)。[Windows 构建流程](.github/workflows/verify-windows.yml) 使用 Rust MSVC 工具链生成安装包，并在隔离环境中验证旧版覆盖升级。

## 许可

HKsLGT 的自有代码、文档及构建和安装脚本采用 [MIT + NO CLAUDE（MITNC-1.0）](LICENSE)。源码公开，许可排除了 Anthropic 及条款列明的关联方。独立开发者为自身项目选择开发工具的规定见第 2(c) 条。此前已按 MIT 提供的版本沿用随附许可。

LeagueAkari、安装组件、图标、字体等第三方材料保留各自的版权和许可。安装目录中的 `LeagueAkari-MIT.txt` 汇总了本项目许可和第三方声明。本项目由社区独立维护，英雄联盟和相关商标归各自权利人所有。

总览的 [千珏](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Kindred_3.jpg)、[阿狸](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Ahri_27.jpg) 和 [阿萝拉](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Aurora_0.jpg) 背景来自 Riot Games Data Dragon。截图中的英雄、技能图标及其他游戏美术归 Riot Games 所有，不适用本项目自有代码许可。

HKsLGT isn’t endorsed by Riot Games and doesn’t reflect the views or opinions of Riot Games or anyone officially involved in producing or managing League of Legends. League of Legends and Riot Games are trademarks or registered trademarks of Riot Games, Inc. League of Legends © Riot Games, Inc.
