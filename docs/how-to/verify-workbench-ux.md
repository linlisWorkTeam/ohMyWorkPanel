# 验收工作台前端体验

本流程只需要仓库、Node、pnpm、Chromium 和中文字体。无需连接工作台服务。请从仓库根目录执行，合成会话不会发起真实任务。行为和视觉约束见[体验规范](../reference/workbench-ux.md)。

## 执行

```sh
pnpm install --frozen-lockfile
pnpm exec playwright-core install chromium --only-shell
pnpm run check:colors
pnpm run ux:selftest
pnpm run ux:check
```

Linux 缺少浏览器依赖时，安装命令使用 `pnpm exec playwright-core install --with-deps chromium --only-shell`，并在系统安装中文字体。CI 使用 `fonts-noto-cjk`。检查在 `output/ux-build` 重新打出桌面和 Web 两个前端，独立加载 UI 目录。不要在同一个工作树并发执行或在检查期间改动前端文件。

从终端打印的路径打开 `index.html`。报告和原图位于 `output/workbench-ux/runs/<运行编号>/`。操作失败时先看业务链路、失败截图和规则建议。像素异常看基准、实际及红色差异图。跨环境时需要复看完整截图。若要核对旧版入口，另执行下列命令。

```sh
pnpm run build
node scripts/ci/desktop-startup.mjs
node scripts/ci/transcript-smoke.mjs
```

## 复测问题

1. 在 `scripts/ci/ux/journeys.mjs` 找到回执中的任务编号。业务动作使用可访问名称，断言真实界面和收到的请求。只向合成服务增加确定性应答。不得读取群库、登录态或私人对话。
2. 先复现失败，再修产品。新场景应在任务清单列出每个必要画面，并在对应动作后调用 `capture`。在已有场景删除检查点前，需要复核业务覆盖。
3. 再运行检查，核对同一问题编号。若属于独立评审问题，还需同一画面的新评审明确确认。工具异常、漏测、证据不匹配都不能抵作修复。
4. 每轮 `report.json` 保存构建和证据摘要，`issues.json` 保存当时的问题历史。根目录的 `issues.json` 用于下次合并。跨机器复测需保留原始报告并带上这份历史。临时 CI 工作区只记录当次运行，下载制品留存，不会自动写入 GitHub Issue。

## 独立评审

将本轮的 `review-request.json` 和其中列明的截图交给未参与实现的评审者。不要提供实现者的判分或项目私有记录。先独立看图，再讨论操作验证。若未生成请求，先补齐缺失的场景。评审者按文件内的格式逐图返回 JSON。将它以 `review-submission.json` 的文件名存入本轮目录。下列命令从最近的回执定位本轮目录。

Windows PowerShell

```powershell
$latest = Get-Content -LiteralPath output/workbench-ux/latest.json -Raw | ConvertFrom-Json
pnpm run ux:review "output/workbench-ux/runs/$($latest.id)/review-submission.json"
```

Bash

```sh
run_id="$(node -p "require('./output/workbench-ux/latest.json').id")"
pnpm run ux:review "output/workbench-ux/runs/$run_id/review-submission.json"
```

命令只接受最近一轮完全匹配的证据。脚本核对字段、覆盖和摘要。独立性需由工作安排保证。导入完成只表示意见已记录，请核对报告中的评审结论。没有提交评审时明确显示未执行。每次检查无需模型配额，独立评审由维护者在需要时安排，不能用固定回复代替。

## 更新基准

只有确认画面符合规范且确需变化时才执行，正常修复不改基准。清单和 PNG 位于 `scripts/ci/ux/baselines/`。在目标渲染环境逐张核对，完成本轮独立评审。将最近一次 `report.json` 的完整 `evidence` 值作为参数。

先从报告确认目标构建和完整摘要，再按提示粘贴已核对的值。请勿把此步骤加入自动化流程。

Windows PowerShell

```powershell
$digest = Read-Host "粘贴已核对的本轮证据摘要"
pnpm run ux:baseline $digest
if ($LASTEXITCODE -eq 0) { pnpm run ux:check }
```

Bash

```sh
read -r -p "粘贴已核对的本轮证据摘要 " digest
pnpm run ux:baseline "$digest" && pnpm run ux:check
```

该命令只在本机可用。必须逐张确认基准画面、解决评审问题并通过行为检查。首轮和新增画面缺少基准时，检查会报告证据不匹配。只有清单和图片都尚未收录的画面可以初次登记。已存在的损坏基准应从已审查的版本恢复。更新后复跑，再检查基准清单与 PNG 的实际差异。复跑的证据摘要若完全一致，可再次导入同一份评审。摘要变化时应重新评审。
