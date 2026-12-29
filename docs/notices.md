# 在右上角发布公告

工具箱按安装版本读取 [正式版](https://github.com/INEEDBUG/HKsLGT/blob/announcements/stable.json) 或 [Beta](https://github.com/INEEDBUG/HKsLGT/blob/announcements/beta.json)。两个文件各自维护完整列表。两个通道都要发布时，分别编辑、预览和发布两次。文件及其历史公开可见，请只写可公开的纯文本。GitHub 网页上直接保存改动会破坏签名。

本流程需要已配置该仓库写权限的 Git、PowerShell 7.1+、Node.js 24 和当前 Windows 用户的公告签名密钥。在 HKsLGT 源码根目录运行。客户端接入后，后续发公告无需重新打包。

## 1. 从最新列表准备草稿

把第一行改成目标通道。示例会为这一次操作建立新的本地工作目录，保留原有公告，并追加一条草稿。发布前把示例内容替换成审核过的文案。

```powershell
$channel = 'beta'  # 正式版填 'stable'
$ErrorActionPreference = 'Stop'
$tools = 'packaging/windows/league-standalone'
git fetch --no-tags origin refs/heads/announcements
if ($LASTEXITCODE) { throw '公告分支读取失败' }
$current = git show "FETCH_HEAD:$channel.json"
if ($LASTEXITCODE) { throw '通道文件读取失败' }
$draft = ($current | ConvertFrom-Json).payload
if ($draft.channel -cne $channel) { throw '通道不一致' }
$draft.revision++
$draft.notices = @($draft.notices) + @([ordered]@{
  id = 'example-news'
  revision = 1
  publishedAt = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
  expiresAt = 0
  title = '替换为公告标题'
  body = '替换为正文'
  titleEn = ''
  bodyEn = ''
})
$work = (New-Item -ItemType Directory -Path "rust/league-desktop/target/notice-$channel-$([guid]::NewGuid())").FullName
$draft | ConvertTo-Json -Depth 8 | Set-Content "$work/draft.json" -Encoding utf8NoBOM
Write-Output "$work/draft.json"
```

- 每次改动都将外层 `revision` 加一。保留旧消息时维持其原始内容和版本。修订旧消息时保留 `id` 并增加该条的 `revision`，用户会重新看到红点。撤回时从列表移除该条。清空通道请使用空数组 `[]`。别复用撤回过的 ID。
- ID 限 1 到 64 个英文字母、数字、下划线和短横线，文件内不能重名。中文标题最多 80 字符，正文最多 3000 字符，可用 `\n` 换行。英文标题与正文一起填写或一起留空，留空时英文客户端显示中文。每个通道最多 20 条，签名文件最大 64 KiB。
- 时间为 Unix 毫秒。可以用 `[DateTimeOffset]::Parse('2027-01-10T20:00:00+08:00').ToUnixTimeMilliseconds()` 计算定时时间。到 `publishedAt` 才展示，到 `expiresAt` 隐藏，填 0 表示长期展示。定时内容会提前出现在公开的 GitHub 文件中。

## 2. 本地签名和预览

编辑好草稿后，在同一个 PowerShell 窗口运行。每次重新签名都生成新文件。请核对通道、增删项目、时间、所有公开正文及隐私信息。

```powershell
$signed = "$work/$channel-$([guid]::NewGuid()).json"
& "$tools/sign-notices.ps1" -Channel $channel -InputPath "$work/draft.json" -OutputPath $signed
node "$tools/publish-notices.mjs" $channel $signed
```

## 3. 确认内容后发布

```powershell
node "$tools/publish-notices.mjs" $channel $signed --publish
```

预览与发布均会核对 GitHub 仓库、通道、签名与版本。发布命令只推送 `announcements` 分支上的目标 JSON，并读回提交号。不会切换源码分支、暂存工作区文件或创建 Release。若期间有人更新了公告，重新取最新版并合并内容。误发请用新版本撤回或修正，旧提交仍属公开历史。

## 到达用户的时间和密钥

工具箱启动时先读验签缓存，再向 GitHub 检查更新。窗口可见时每 15 分钟检查一次，回到前台或点开铃铛也会检查，一分钟内合并重复检查。手动刷新可以立即重试。GitHub 缓存和网络状况会影响到达时间。断网的用户可能继续看到未过期的缓存，直到成功刷新。已读记录只保存在本机，按通道、ID 和单条版本区分。

签名使用本机当前 Windows 账户下独立且不可导出的 CNG 密钥 `HKsLGT.Notices.v1`，对应源码中的 `rust/league-desktop/notice.pub`。请保留这台机器和账户。若丢失密钥，旧版本无法信任一把新密钥，需要随客户端更新替换公钥。无需将私钥或 GitHub 凭据放入公告、脚本或仓库。
