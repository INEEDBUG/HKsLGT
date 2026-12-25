<p align="center">
  <img src="packaging/windows/league-standalone/native-renderer/artwork/toolbox.svg" width="76" height="76" alt="HKsLGT 交叉双剑图标">
</p>

<h1 align="center">HKsLGT</h1>

<p align="center">英雄联盟海克斯大乱斗工具箱</p>

<p align="center">
  <a href="https://github.com/INEEDBUG/HKsLGT/releases"><strong>下载 Windows 版</strong></a>
  · <a href="#安装与升级">安装与升级</a>
  · <a href="#智能应用控制">智能应用控制</a>
  · <a href="https://github.com/INEEDBUG/HKsLGT/issues">报告问题</a>
</p>

<p align="center"><code>Windows x64</code> · <code>Rust + WebView2</code> · <a href="LICENSE">MITNC-1.0</a></p>

## 大乱斗里用得到的功能

| 时机 | 工具箱能做什么 |
| --- | --- |
| 开游戏前 | 从总览打开检测到的 TCLS 客户端或 WeGame。登录后可按 Riot ID 查询玩家。 |
| 大乱斗选人 | 在「自动选择 / 禁用」设置候选与优先顺序，分别控制 OP.GG 和 RESG 的开关。 |
| 海克斯大乱斗 | 当前英雄有可用数据时，RESG 可显示强化符文与出装。小型辅助面板可单独打开。 |

在「自动操作 → 自动游戏流程」可设置匹配超时、重新连接、房主转交、房间邀请和阵营提示。在「自动操作 → 其他」可预约邀请好友、设置私聊回复。升级会沿用旧设置，之前开启的自动回复和邀请可能会实际发出消息或邀请。

英雄联盟客户端未连接时，战绩、玩家查询和对局数据会等待客户端。OP.GG 和 RESG 的显示取决于游戏阶段与数据可用性。目前仍可看到领取工具和好友工具，这两项功能的 Rust 迁移尚未完成。

## 安装与升级

1. 从 [GitHub Releases](https://github.com/INEEDBUG/HKsLGT/releases) 下载标注为 Latest 的正式版 `MaxGameStudioLeague_*_x64-setup.exe`。可用 `.sha256` 文件核对下载。
2. 关闭旧工具箱，打开安装包。「仅为我安装」可自行选择程序目录。「为所有用户安装」会请求管理员权限，程序放在 Program Files。从原账号正常打开安装器，两种范围都可以设置独立的数据目录。
3. 从旧版升级时，保留安装器识别出的程序和数据目录，直接覆盖即可。自定义目录时，请给程序和数据分别选位置。全新安装的程序目录应为空。
4. 从总览或平时的入口启动英雄联盟并登录，再打开工具箱需要使用的页面。

### 选择更新通道

- **正式版**只检查正式更新。即使测试版的版本号更高，也不会收到测试版提示。
- **Beta** 可以升级到正式版。使用 1.0.0-beta.33 或更早的独立版时，在总览检查更新，先安装 beta.34，再检查一次即可升级到 1.0.0。也可以直接下载正式版覆盖安装。
- **从 MaxGameStudio League 迁移**时，先通过原工具箱的「检查工具箱更新」获取迁移版。HKsLGT 的更新独立于 MaxGameStudio。
- 切换到「为所有用户安装」会更改程序安装范围，每个 Windows 账号仍然使用自己的数据目录。请从原 Windows 账号双击安装包，再按提示授权。若直接以管理员身份启动安装器，全局版会保留旧个人版和快捷方式，跳过个人数据目录变更。此时请从 Program Files 打开新版，并在「关于」核对版本。

应用内下载会核对产品、版本、来源、文件名、SHA-256 和 Tauri 更新签名。这个签名用于验证更新包，Windows 会单独判断发布者是否可信。

### 智能应用控制

**先看 Windows 版本。** 按 `Win + R` 输入 `winver`。智能应用控制从 **Windows 11 22H2（内部版本 22621）** 开始提供，是否启用可在 Windows 安全中心查看。版本号相同的设备也可能有不同的开关状态。[微软版本说明](https://learn.microsoft.com/zh-cn/windows/security/application-security/application-control/app-control-for-business/appcontrol)

当前 Windows 安装包没有 Windows 可信发布者签名。如果安装或启动时明确出现「智能应用控制已阻止可能不安全的应用」，请先确认下载来自本仓库的 Releases，并核对 SHA-256。确认要继续试用后，可以在允许重新开启该功能的 Windows 11 版本上操作：

1. 进入 **Windows 安全中心 → 应用和浏览器控制 → 智能应用控制设置**。
2. 选择 **关闭**，再打开安装包。此设置作用于整台电脑。
3. 测试结束后，可在同一页面重新开启。旧版 Windows 关闭后可能需要重置或重装才能恢复，遇到这类提示时请先保留开启状态并更新 Windows。[微软常见问题](https://support.microsoft.com/zh-cn/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)

如果看到「Windows 已保护你的电脑」，这是 SmartScreen 的提示。智能应用控制关闭后，SmartScreen 仍可能检查从网络下载的文件。[微软 SmartScreen 说明](https://learn.microsoft.com/zh-cn/windows/apps/package-and-deploy/smartscreen-reputation)

在安装包所在文件夹打开 PowerShell，运行下方命令可查看 SHA-256。结果应与同名 `.sha256` 文件的第一列一致。

```powershell
Get-FileHash -Algorithm SHA256 -Path '.\MaxGameStudioLeague_*_x64-setup.exe'
```

## 反馈与开发

[提交 Issue](https://github.com/INEEDBUG/HKsLGT/issues/new) 时，请附工具箱版本、`winver` 显示的版本和复现步骤。安装问题请说明安装范围和目录类型，截图前请遮盖帐号与个人目录。

构建使用锁定版本的 [LeagueAkari](https://github.com/LeagueAkari/LeagueAkari) 界面源码和 Rust MSVC 工具链。仓库的 Windows 构建工作流会生成安装包，并在可丢弃的 Windows 环境实测从旧版覆盖升级。

## 许可

HKsLGT 的自有代码、文档及构建和安装脚本采用 [MIT + NO CLAUDE（MITNC-1.0）](LICENSE)。源码公开，许可排除了 Anthropic 及条款列明的关联方。独立开发者为自身项目选择开发工具的规定见第 2(c) 条。此前已按 MIT 提供的版本沿用随附许可。

LeagueAkari、安装组件、图标、字体等第三方材料保留各自的版权和许可。安装目录中的 `LeagueAkari-MIT.txt` 汇总了本项目许可和第三方声明。本项目由社区独立维护，英雄联盟和相关商标归各自权利人所有。

总览的 [千珏](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Kindred_3.jpg)、[阿狸](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Ahri_27.jpg) 和 [阿萝拉](https://ddragon.leagueoflegends.com/cdn/img/champion/splash/Aurora_0.jpg) 背景来自 Riot Games Data Dragon。游戏美术归 Riot Games 所有，不适用本项目自有代码许可。

HKsLGT isn’t endorsed by Riot Games and doesn’t reflect the views or opinions of Riot Games or anyone officially involved in producing or managing League of Legends. League of Legends and Riot Games are trademarks or registered trademarks of Riot Games, Inc. League of Legends © Riot Games, Inc.
